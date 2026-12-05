//! Routes native watcher events to preview source or dependency invalidation.

use std::{
    collections::BTreeSet,
    env, io,
    path::{Component, Path, PathBuf},
    sync::Arc,
};

use tokio::sync::watch;

#[cfg(feature = "preview-watch")]
use crate::preview_workspace_topology::WorkspaceTopology;

/// One preview invalidation delivered by a host file watcher.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PreviewChange {
    /// Invalidate the registered Rust source context at this file.
    Source(PathBuf),
    /// Refresh dependency metadata from this workspace manifest.
    Manifest(PathBuf),
}

/// Scope of files that may affect a preview. This handles both new paths and
/// deletions without reading the changed file. A host supplies actual watch
/// events; constructing a router does not start a watcher. Clones can follow
/// a shared host's refreshed metadata. Explicit configuration on a clone
/// creates an independent scope.
#[derive(Clone, Debug)]
pub struct PreviewChangeRouter {
    scope: watch::Sender<Arc<PreviewChangeScope>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PreviewChangeScope {
    root: PathBuf,
    manifests: BTreeSet<PathBuf>,
    sources: BTreeSet<PathBuf>,
    discovered_sources: BTreeSet<PathBuf>,
    manifest_source_retry: Option<ManifestSourceRetry>,
    source_dirs: BTreeSet<PathBuf>,
    excluded: BTreeSet<PathBuf>,
    #[cfg(feature = "preview-watch")]
    workspace_topology: WorkspaceTopology,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ManifestSourceRetry {
    manifest: PathBuf,
    sources: BTreeSet<PathBuf>,
}

impl PreviewChangeRouter {
    pub(crate) fn for_workspace(
        scaffold: &Path,
        root_manifest: &Path,
        members: &[PathBuf],
    ) -> io::Result<Self> {
        Ok(Self::from_scope(PreviewChangeScope::for_workspace(
            scaffold,
            root_manifest,
            members,
        )?))
    }

    fn from_scope(scope: PreviewChangeScope) -> Self {
        Self {
            scope: watch::channel(Arc::new(scope)).0,
        }
    }

    // Explicit caller configuration remains value-like: configuring a clone
    // should not silently change other consumers' allowlists.
    fn configure(
        &mut self,
        update: impl FnOnce(&mut PreviewChangeScope) -> io::Result<()>,
    ) -> io::Result<()> {
        let mut scope = self.scope.borrow().as_ref().clone();
        update(&mut scope)?;
        *self = Self::from_scope(scope);
        Ok(())
    }

    // A successful metadata refresh replaces the shared session snapshot,
    // including removals. A failed refresh never reaches publication.
    #[cfg(feature = "preview-discovery")]
    pub(crate) fn publish_scope(&self, router: Self) {
        let next = router.scope.borrow().clone();
        self.scope.send_if_modified(|current| {
            if **current == *next {
                return false;
            }
            *current = next;
            true
        });
    }

    // Keep the last good scope, but watch the sources that blocked
    // scanning the replacement manifest. Repairing it must retry metadata
    // and restart, rather than just reloading the old registry.
    #[cfg(feature = "preview-discovery")]
    pub(crate) fn publish_manifest_retry<'a>(
        &self,
        manifest: &Path,
        sources: impl IntoIterator<Item = &'a Path>,
    ) {
        self.scope.send_if_modified(|scope| {
            let sources = sources
                .into_iter()
                .filter_map(|source| PreviewChangeScope::absolute(&scope.root, source).ok())
                .filter(|source| {
                    source.starts_with(&scope.root)
                        && !scope.excluded.iter().any(|dir| source.starts_with(dir))
                })
                .collect::<BTreeSet<_>>();
            let next = PreviewChangeScope::absolute(&scope.root, manifest)
                .ok()
                .filter(|manifest| scope.manifests.contains(manifest) && !sources.is_empty())
                .map(|manifest| ManifestSourceRetry { manifest, sources });
            if scope.manifest_source_retry == next {
                return false;
            }
            Arc::make_mut(scope).manifest_source_retry = next;
            true
        });
    }

    /// Publish exactly the extra files referenced by the latest source scan.
    #[cfg(feature = "preview-discovery")]
    pub(crate) fn publish_discovered_sources(&self, paths: impl IntoIterator<Item = PathBuf>) {
        self.scope.send_if_modified(|current| {
            let next = paths
                .into_iter()
                .filter(|path| {
                    !current.excluded.iter().any(|dir| path.starts_with(dir))
                        && !current.is_regular_source(path)
                })
                .collect::<BTreeSet<_>>();
            if current.discovered_sources == next {
                return false;
            }
            Arc::make_mut(current).discovered_sources = next;
            true
        });
    }

    #[cfg(feature = "preview-watch")]
    pub(crate) fn subscribe(&self) -> watch::Receiver<Arc<PreviewChangeScope>> {
        self.scope.subscribe()
    }

    #[cfg(all(feature = "preview-watch", feature = "preview-discovery"))]
    pub(crate) fn track_workspace_members(&mut self) -> io::Result<()> {
        self.configure(|scope| {
            scope.workspace_topology = WorkspaceTopology::read(&scope.root)?;
            Ok(())
        })
    }

    /// Registers a source context for a custom Cargo target directory.
    pub fn include_source_directory(&mut self, path: impl AsRef<Path>) -> io::Result<()> {
        self.include_source_directories(std::iter::once(path))
    }

    pub(crate) fn include_source_directories(
        &mut self,
        paths: impl IntoIterator<Item = impl AsRef<Path>>,
    ) -> io::Result<()> {
        self.configure(|scope| {
            for path in paths {
                let path = PreviewChangeScope::absolute(&scope.root, path.as_ref())?;
                scope.source_dirs.insert(path);
            }
            Ok(())
        })
    }

    /// Registers an individual source (for example a custom build script).
    pub fn include_source_file(&mut self, path: impl AsRef<Path>) -> io::Result<()> {
        self.configure(|scope| {
            scope
                .sources
                .insert(PreviewChangeScope::absolute(&scope.root, path.as_ref())?);
            Ok(())
        })
    }

    /// Excludes another generated directory, such as a custom target dir.
    /// Exclusions take priority even within a registered source context.
    pub fn exclude_directory(&mut self, path: impl AsRef<Path>) -> io::Result<()> {
        self.configure(|scope| {
            scope
                .excluded
                .insert(PreviewChangeScope::absolute(&scope.root, path.as_ref())?);
            Ok(())
        })
    }

    /// Maps an event into the corresponding invalidation. Relative paths are
    /// interpreted from the workspace root. The router and watcher use the
    /// same lexical path namespace without canonicalizing ordinary source
    /// events. A new workspace candidate is checked for linked paths.
    #[must_use]
    pub fn route(&self, path: impl AsRef<Path>) -> Option<PreviewChange> {
        self.scope.borrow().route(path)
    }

    /// Delivers only an applicable source or manifest event.
    pub fn dispatch(&self, path: impl AsRef<Path>, on_change: impl FnOnce(PreviewChange)) -> bool {
        let Some(event) = self.route(path) else {
            return false;
        };
        on_change(event);
        true
    }
}

impl PreviewChangeScope {
    fn for_workspace(
        scaffold: &Path,
        root_manifest: &Path,
        members: &[PathBuf],
    ) -> io::Result<Self> {
        let cwd = env::current_dir()?;
        let root_manifest = Self::absolute(&cwd, root_manifest)?;
        let root = root_manifest
            .parent()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "manifest has no parent"))?
            .to_owned();
        let mut router = Self {
            root,
            manifests: BTreeSet::new(),
            sources: BTreeSet::new(),
            discovered_sources: BTreeSet::new(),
            manifest_source_retry: None,
            source_dirs: BTreeSet::new(),
            excluded: BTreeSet::from([Self::absolute(&cwd, scaffold)?]),
            #[cfg(feature = "preview-watch")]
            workspace_topology: WorkspaceTopology::default(),
        };
        for manifest in std::iter::once(Ok(root_manifest))
            .chain(members.iter().map(|path| Self::absolute(&cwd, path)))
        {
            router.add_package(manifest?)?;
        }
        Ok(router)
    }

    fn add_package(&mut self, manifest: PathBuf) -> io::Result<()> {
        let root = manifest
            .parent()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "manifest has no parent"))?;
        self.source_dirs.extend(
            ["src", "examples", "tests", "benches"]
                .into_iter()
                .map(|dir| root.join(dir)),
        );
        self.sources.insert(root.join("build.rs"));
        self.excluded
            .extend([root.join("target"), root.join(".git")]);
        self.manifests.insert(manifest);
        Ok(())
    }

    pub(crate) fn route(&self, path: impl AsRef<Path>) -> Option<PreviewChange> {
        let path = Self::absolute(&self.root, path.as_ref()).ok()?;
        if self.excluded.iter().any(|dir| path.starts_with(dir)) {
            return None;
        }
        if self.manifests.contains(&path) {
            return Some(PreviewChange::Manifest(path));
        }
        if let Some(retry) = self.retry_manifest_for_source(&path) {
            return Some(retry);
        }
        if self.discovered_sources.contains(&path) || self.is_regular_source(&path) {
            return Some(PreviewChange::Source(path));
        }
        #[cfg(feature = "preview-watch")]
        if self.is_workspace_candidate_event(&path) {
            return Some(PreviewChange::Manifest(self.root.join("Cargo.toml")));
        }
        None
    }

    fn retry_manifest_for_source(&self, path: &Path) -> Option<PreviewChange> {
        let retry = self.manifest_source_retry.as_ref()?;
        retry
            .sources
            .contains(path)
            .then(|| PreviewChange::Manifest(retry.manifest.clone()))
    }

    #[cfg(feature = "preview-watch")]
    pub(crate) fn route_retry_metadata(&self, path: &Path) -> Option<PreviewChange> {
        let path = Self::absolute(&self.root, path).ok()?;
        self.retry_manifest_for_source(&path)
    }

    fn is_regular_source(&self, path: &Path) -> bool {
        self.sources.contains(path)
            || path.extension().is_some_and(|extension| extension == "rs")
                && self.source_dirs.iter().any(|dir| path.starts_with(dir))
    }

    #[cfg(feature = "preview-watch")]
    fn is_workspace_candidate_event(&self, path: &Path) -> bool {
        let Some(parent) = path
            .parent()
            .filter(|parent| parent.starts_with(&self.root))
        else {
            return false;
        };
        if path.file_name().is_some_and(|name| name == "Cargo.toml") {
            return self.workspace_topology.matches_package(&self.root, parent)
                && !self.has_link_in_workspace_path(path);
        }

        // Some generators write a manifest before a library exists. The
        // first Cargo lookup can legitimately fail; a later source create
        // in that unregistered candidate is also a metadata retry signal.
        path.extension().is_some_and(|extension| extension == "rs")
            && self.inside_pending_package(parent)
            && !self.has_link_in_workspace_path(path)
    }

    #[cfg(feature = "preview-watch")]
    fn inside_pending_package(&self, path: &Path) -> bool {
        path.ancestors()
            .take_while(|directory| *directory != self.root)
            .any(|directory| {
                let manifest = directory.join("Cargo.toml");
                self.workspace_topology
                    .matches_package(&self.root, directory)
                    && !self.manifests.contains(&manifest)
                    && std::fs::symlink_metadata(&manifest).is_ok_and(|metadata| metadata.is_file())
            })
    }

    #[cfg(feature = "preview-watch")]
    pub(crate) fn is_source_directory(&self, path: &Path) -> bool {
        self.source_dirs.iter().any(|dir| path.starts_with(dir))
            && !self.excluded.iter().any(|dir| path.starts_with(dir))
    }

    #[cfg(feature = "preview-watch")]
    fn has_link_in_workspace_path(&self, path: &Path) -> bool {
        path.ancestors()
            .take_while(|ancestor| *ancestor != self.root)
            .any(|ancestor| {
                std::fs::symlink_metadata(ancestor).is_ok_and(|metadata| metadata.is_symlink())
            })
    }

    #[cfg(feature = "preview-watch")]
    pub(crate) fn source_roots(&self) -> impl Iterator<Item = PathBuf> + '_ {
        self.source_dirs
            .iter()
            .filter(|path| self.is_source_directory(path))
            .cloned()
    }

    /// A moved directory may have arrived with a complete package and no
    /// individual create events for its children. Look only in that subtree.
    #[cfg(feature = "preview-watch")]
    pub(crate) fn moved_workspace_package(&self, path: &Path) -> io::Result<Option<PreviewChange>> {
        use std::fs;

        let excluded = |path: &Path| self.excluded.iter().any(|dir| path.starts_with(dir));
        if !path.starts_with(&self.root) || excluded(path) {
            return Ok(None);
        }
        let changed = || PreviewChange::Manifest(self.root.join("Cargo.toml"));
        if path
            .parent()
            .is_some_and(|parent| self.inside_pending_package(parent))
            && fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_dir())
            && !self.has_link_in_workspace_path(path)
        {
            // A newly created source directory may already contain its
            // library, before a recursive backend can watch individual files.
            return Ok(Some(changed()));
        }
        if !self
            .workspace_topology
            .could_contain_package(&self.root, path)
            || self.has_link_in_workspace_path(path)
        {
            return Ok(None);
        }
        if !path.exists() {
            // A removed/moved-out tree has no manifest left to read.
            return Ok(self
                .manifests
                .iter()
                .any(|manifest| {
                    manifest.starts_with(path)
                        && manifest.parent().is_some_and(|parent| {
                            self.workspace_topology.matches_package(&self.root, parent)
                        })
                })
                .then(changed));
        }

        let mut dirs = vec![path.to_owned()];
        while let Some(directory) = dirs.pop() {
            if excluded(&directory)
                || !self
                    .workspace_topology
                    .could_contain_package(&self.root, &directory)
            {
                continue;
            }
            let entries = match fs::symlink_metadata(&directory) {
                Ok(metadata) if metadata.is_dir() => fs::read_dir(&directory),
                Ok(_) => continue,
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(error) => return Err(error),
            };
            let manifest = directory.join("Cargo.toml");
            if !self.manifests.contains(&manifest)
                && self
                    .workspace_topology
                    .matches_package(&self.root, &directory)
                && fs::symlink_metadata(&manifest).is_ok_and(|metadata| metadata.is_file())
            {
                return Ok(Some(changed()));
            }
            match entries {
                Ok(entries) => {
                    for entry in entries {
                        let entry = entry?;
                        if entry.file_type()?.is_dir() {
                            dirs.push(entry.path());
                        }
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
        }
        Ok(None)
    }

    #[cfg(feature = "preview-watch")]
    pub(crate) fn watch_plan(&self) -> io::Result<std::collections::BTreeMap<PathBuf, bool>> {
        use std::{collections::BTreeMap, fs};

        fn register_parent(plan: &mut BTreeMap<PathBuf, bool>, path: &Path) {
            if let Some(parent) = path
                .ancestors()
                .skip(1)
                .find(|candidate| candidate.is_dir())
            {
                plan.entry(parent.to_owned()).or_insert(false);
            }
        }

        let mut plan = BTreeMap::new();
        let discovered = self
            .discovered_sources
            .iter()
            .chain(
                self.manifest_source_retry
                    .iter()
                    .flat_map(|retry| &retry.sources),
            )
            .filter(|path| !self.has_link_in_workspace_path(path));
        for file in self.manifests.iter().chain(&self.sources).chain(discovered) {
            if !self
                .excluded
                .iter()
                .any(|excluded| file.starts_with(excluded))
            {
                // Watch the containing directory to survive atomic replacement.
                register_parent(&mut plan, file);
            }
        }
        let source_roots = self.source_dirs.iter().map(|path| (path, None));
        let topology_roots = self
            .workspace_topology
            .watch_roots
            .iter()
            .filter(|path| !self.has_link_in_workspace_path(path))
            .map(|path| (path, self.workspace_topology.depth_limit()));
        for (root, limit) in source_roots.chain(topology_roots) {
            let mut directories = vec![(root.clone(), limit)];
            while let Some((path, limit)) = directories.pop() {
                if self
                    .excluded
                    .iter()
                    .any(|excluded| path.starts_with(excluded))
                {
                    continue;
                }
                let remaining = if let Some(limit) = limit {
                    let relative = path
                        .strip_prefix(&self.root)
                        .expect("topology is inside the workspace");
                    let depth = relative.components().count();
                    let package = self.workspace_topology.matches_package(&self.root, &path);
                    if depth > limit || (depth == limit && !package) {
                        continue;
                    }
                    // A new candidate can receive a manifest and source in
                    // either order. Temporarily watch it recursively. Once
                    // Cargo registers it, the ordinary source scopes take over.
                    if package && !self.manifests.contains(&path.join("Cargo.toml")) {
                        None
                    } else {
                        Some(limit - depth)
                    }
                } else {
                    None
                };
                match fs::symlink_metadata(&path) {
                    Ok(metadata) if !metadata.is_dir() => continue,
                    Ok(_) => {}
                    Err(error) if error.kind() == io::ErrorKind::NotFound => {
                        register_parent(&mut plan, &path);
                        continue;
                    }
                    Err(error) => return Err(error),
                }
                // Constrain fixed-depth glob hints to their candidate depths.
                // A truly recursive watch still has to branch around excluded
                // output, packages' target directories, and git internals.
                let branch = remaining.is_some()
                    || self
                        .excluded
                        .iter()
                        .any(|excluded| excluded.starts_with(&path));
                if !branch {
                    plan.insert(path, true);
                    continue;
                }
                plan.entry(path.clone()).or_insert(false);
                if remaining == Some(0) {
                    continue;
                }
                for entry in fs::read_dir(&path)? {
                    let entry = entry?;
                    if entry.file_type()?.is_dir() {
                        let child_limit = remaining.and(limit);
                        directories.push((entry.path(), child_limit));
                    }
                }
            }
        }
        let recursive: Vec<_> = plan
            .iter()
            .filter_map(|(path, recursive)| recursive.then_some(path.clone()))
            .collect();
        plan.retain(|path, _| {
            !recursive
                .iter()
                .any(|parent| parent != path && path.starts_with(parent))
        });
        Ok(plan)
    }

    fn absolute(base: &Path, raw: &Path) -> io::Result<PathBuf> {
        let requested = base.join(raw);
        let mut normalized = PathBuf::new();
        for component in requested.components() {
            match component {
                Component::CurDir => {}
                Component::ParentDir => {
                    if normalized.file_name().is_none() || !normalized.pop() {
                        return Err(io::Error::new(
                            io::ErrorKind::InvalidInput,
                            "preview path escapes its filesystem root",
                        ));
                    }
                }
                component => normalized.push(component.as_os_str()),
            }
        }
        if normalized.is_absolute() {
            Ok(normalized)
        } else {
            Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "preview path is not absolute",
            ))
        }
    }
}

#[cfg(all(test, feature = "preview-discovery"))]
mod manifest_retry_tests {
    use super::*;

    #[test]
    fn manifest_retry_only_admits_workspace_sources_outside_generated_output() {
        let sandbox = tempfile::tempdir().unwrap();
        let root = sandbox.path().join("workspace");
        let scaffold = root.join(".widget_preview");
        let manifest = root.join("Cargo.toml");
        let router = PreviewChangeRouter::for_workspace(&scaffold, &manifest, &[]).unwrap();

        let outside = sandbox.path().join("other/missing.rs");
        router.publish_manifest_retry(&manifest, Some(outside.as_path()));
        assert_eq!(router.route(&outside), None);

        let generated = scaffold.join("src/missing.rs");
        router.publish_manifest_retry(&manifest, Some(generated.as_path()));
        assert_eq!(router.route(&generated), None);

        let project = root.join("declared/missing.rs");
        router.publish_manifest_retry(&manifest, Some(project.as_path()));
        assert_eq!(
            router.route(&project),
            Some(PreviewChange::Manifest(manifest))
        );
    }
}
