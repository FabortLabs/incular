//! Prepares a workspace's native preview Cargo inputs and generated registry.

use std::{
    collections::{BTreeSet, HashSet},
    io,
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
};

use serde_json::Value;

use crate::{
    preview_changes::PreviewChangeRouter,
    preview_codegen::{PreviewCodegenError, generate_preview_registry},
    preview_discovery::{PreviewDiscoveryError, discover_library_previews_tracking},
    preview_manifest::{
        PreviewManifest, PreviewManifestError, PreviewRegeneration, PreviewScaffoldPreparationError,
    },
    preview_project::{PreviewProject, PreviewProjectError},
    preview_reload::PreviewReloadHost,
};

/// How an invocation changed the generated preview project.
#[derive(Debug, Eq, PartialEq)]
pub struct PreviewSourcePreparation {
    /// Cargo scaffold and dependency metadata outcome.
    pub cargo: PreviewRegeneration,
    /// Whether the generated Rust registry was created or replaced.
    pub registry_changed: bool,
    /// Number of factories in the prepared registry.
    pub preview_count: usize,
    /// Location of the registry module in the scaffold.
    pub registry_path: PathBuf,
}

/// A selected project could not generate a native registry.
#[derive(Debug, thiserror::Error)]
pub enum PreviewSourceScaffoldError {
    /// Cargo could not describe the available library targets.
    #[error(transparent)]
    Project(#[from] PreviewProjectError),
    /// Cargo's response did not describe the selected workspace.
    #[error("Cargo returned incomplete native preview workspace metadata")]
    InvalidMetadata,
    /// Source discovery failed; the previous registry was not replaced.
    #[error(transparent)]
    Discovery(#[from] PreviewDiscoveryError),
    /// A discovered factory could not be represented in the registry.
    #[error(transparent)]
    Codegen(#[from] PreviewCodegenError),
    /// The Cargo scaffold could not be prepared.
    #[error(transparent)]
    Scaffold(#[from] PreviewScaffoldPreparationError),
    /// The generated registry file could not be updated.
    #[error(transparent)]
    Registry(#[from] PreviewManifestError),
    /// The generated host could not refresh its custom web assets.
    #[error("could not refresh preview web assets: {0}")]
    WebAssets(#[source] PreviewManifestError),
    /// The declared library directories could not be registered for watching.
    #[error("could not read native preview watch scope: {0}")]
    WatchScope(#[source] io::Error),
    /// A background analysis task terminated without returning a snapshot.
    #[error("native preview analysis task failed: {0}")]
    AnalysisTask(#[from] tokio::task::JoinError),
}

impl PreviewProject {
    /// Scans importable Cargo libraries in the selected workspace and prepares
    /// their Cargo scaffold and Rust registry. Unchanged files are not
    /// rewritten; malformed project source cannot replace the last registry.
    /// Cargo runs metadata discovery offline and never builds app code here.
    /// The caller owns compiling and launching the assembled preview host.
    pub fn prepare_source_scaffold(
        &self,
        sdk_version: impl Into<String>,
        host_cargo_template: &str,
    ) -> Result<PreviewSourcePreparation, PreviewSourceScaffoldError> {
        let inputs = self.source_inputs(sdk_version)?;
        let registry = inputs.registry()?;
        inputs.prepare(host_cargo_template, &registry, false)
    }

    /// Prepares the selected project's source-based preview for a web host.
    /// Copies the current custom web files before publishing the registry.
    /// Native preparation does not perform that copy; if the project has no
    /// custom web directory, the host's generated defaults remain intact.
    pub fn prepare_web_source_scaffold(
        &self,
        sdk_version: impl Into<String>,
        host_cargo_template: &str,
    ) -> Result<PreviewSourcePreparation, PreviewSourceScaffoldError> {
        let inputs = self.source_inputs(sdk_version)?;
        let registry = inputs.registry()?;
        inputs.prepare(host_cargo_template, &registry, true)
    }

    fn source_inputs(
        &self,
        sdk_version: impl Into<String>,
    ) -> Result<SourceInputs, PreviewSourceScaffoldError> {
        let metadata = self.source_metadata()?;
        let mut manifests = Vec::new();
        let mut libraries = Vec::new();
        for package in metadata.packages()? {
            let name = string(package, "name")?;
            let manifest = PathBuf::from(string(package, "manifest_path")?);
            let directory = manifest
                .parent()
                .filter(|path| path.is_absolute())
                .ok_or(PreviewSourceScaffoldError::InvalidMetadata)?;
            for target in array(package, "targets")? {
                let kinds = array(target, "kind")?;
                if !kinds
                    .iter()
                    .any(|kind| matches!(kind.as_str(), Some("lib" | "rlib" | "dylib")))
                {
                    continue;
                }
                let library = string(target, "name")?;
                let source = Path::new(string(target, "src_path")?);
                if !source.is_absolute() {
                    return Err(PreviewSourceScaffoldError::InvalidMetadata);
                }
                libraries.push(LibraryInput {
                    package: name.to_owned(),
                    library: library.to_owned(),
                    directory: directory.to_path_buf(),
                    source: source.to_path_buf(),
                });
            }
            if manifest != self.root_manifest() {
                manifests.push(manifest);
            }
        }
        Ok(SourceInputs {
            libraries: libraries.into(),
            manifest: self
                .preview_manifest(sdk_version)
                .workspace_members(manifests),
            registry_path: self.scaffold_path().join("src/generated_previews.rs"),
        })
    }

    fn source_metadata(&self) -> Result<Metadata, PreviewSourceScaffoldError> {
        let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
        let manifest = self.selected_manifest();
        let directory = manifest
            .parent()
            .ok_or(PreviewSourceScaffoldError::InvalidMetadata)?;
        let response = Command::new(cargo)
            .current_dir(directory)
            .args([
                "metadata",
                "--no-deps",
                "--frozen",
                "--format-version",
                "1",
                "--manifest-path",
            ])
            .arg(manifest)
            .output()
            .map_err(PreviewProjectError::CargoUnavailable)?;
        if !response.status.success() {
            return Err(PreviewProjectError::CargoRejected(
                String::from_utf8_lossy(&response.stderr).trim().to_owned(),
            )
            .into());
        }
        let output: Value = serde_json::from_slice(&response.stdout)
            .map_err(|_| PreviewSourceScaffoldError::InvalidMetadata)?;
        let workspace_root = Path::new(string(&output, "workspace_root")?);
        if workspace_root.canonicalize().ok().as_deref() != self.root_manifest().parent() {
            return Err(PreviewSourceScaffoldError::InvalidMetadata);
        }
        Ok(Metadata(output))
    }
}

/// A complete source scan. Nothing is published until every library parsed
/// and the registry generator accepted every detected factory.
#[derive(Debug, Default, Eq, PartialEq)]
pub struct PreviewRegistrySnapshot {
    source: String,
    count: usize,
    sources: BTreeSet<PathBuf>,
}

impl PreviewRegistrySnapshot {
    /// The number of factories the new registry will expose.
    #[must_use]
    pub const fn preview_count(&self) -> usize {
        self.count
    }

    /// Generated Rust registry module for this snapshot.
    #[must_use]
    pub fn source(&self) -> &str {
        &self.source
    }
}

/// Feeds native source snapshots into the existing preview reload coordinator.
///
/// Startup prepares the Cargo scaffold and first registry. A later source
/// edit scans the watched library tree on a background worker and publishes
/// the registry before the coordinator requests a reload. Cargo metadata is
/// refreshed only for manifest events, never for each save of a source file.
pub struct PreviewSourceReloadHost {
    project: PreviewProject,
    sdk_version: String,
    host_cargo_template: String,
    inputs: SourceInputs,
    router: PreviewChangeRouter,
    published_sources: BTreeSet<PathBuf>,
    extra_exclusion: Option<PathBuf>,
}

impl PreviewSourceReloadHost {
    /// Binds the project and writes its initial scaffold and preview registry.
    /// Does not start building project code or launch a preview process.
    pub fn prepare(
        project: PreviewProject,
        sdk_version: impl Into<String>,
        host_cargo_template: impl Into<String>,
    ) -> Result<(Self, PreviewSourcePreparation), PreviewSourceScaffoldError> {
        Self::prepare_with_options(
            project,
            sdk_version.into(),
            host_cargo_template.into(),
            None,
        )
    }

    #[cfg(feature = "preview-watch")]
    pub(crate) fn prepare_watched_web(
        project: PreviewProject,
        sdk_version: &str,
        host_cargo_template: &str,
        target_dir: &Path,
    ) -> Result<(Self, PreviewSourcePreparation), PreviewSourceScaffoldError> {
        Self::prepare_with_options(
            project,
            sdk_version.to_owned(),
            host_cargo_template.to_owned(),
            Some(target_dir.to_owned()),
        )
    }

    fn prepare_with_options(
        project: PreviewProject,
        sdk_version: String,
        host_cargo_template: String,
        extra_exclusion: Option<PathBuf>,
    ) -> Result<(Self, PreviewSourcePreparation), PreviewSourceScaffoldError> {
        let inputs = project.source_inputs(&sdk_version)?;
        let router = inputs.change_router(extra_exclusion.as_deref())?;
        let registry = inputs.registry()?;
        let prepared =
            inputs.prepare(&host_cargo_template, &registry, extra_exclusion.is_some())?;
        router.publish_discovered_sources(registry.sources.iter().cloned());
        Ok((
            Self {
                project,
                sdk_version,
                host_cargo_template,
                inputs,
                router,
                published_sources: registry.sources,
                extra_exclusion,
            },
            prepared,
        ))
    }

    #[cfg(feature = "preview-watch")]
    pub(crate) fn refresh_watched_web(
        &mut self,
        manifest_changed: bool,
    ) -> Result<PreviewSourcePreparation, PreviewSourceScaffoldError> {
        if manifest_changed {
            let mut attempted = BTreeSet::new();
            let candidate = Self::scan_manifest_candidate(
                &self.project,
                &self.sdk_version,
                self.extra_exclusion.as_deref(),
                &mut attempted,
            );
            let (inputs, router, registry) = self.keep_failed_manifest_scan(
                self.project.root_manifest(),
                candidate,
                &attempted,
            )?;
            let prepared = inputs.prepare(&self.host_cargo_template, &registry, true)?;
            self.inputs = inputs;
            self.published_sources = registry.sources;
            router.publish_discovered_sources(self.published_sources.iter().cloned());
            self.router.publish_scope(router);
            Ok(prepared)
        } else {
            let mut attempted = BTreeSet::new();
            let registry =
                self.keep_failed_scan(self.inputs.registry_tracking(&mut attempted), attempted)?;
            let prepared = self
                .inputs
                .prepare(&self.host_cargo_template, &registry, true)?;
            self.commit_source_paths(&registry);
            Ok(prepared)
        }
    }

    fn keep_failed_scan(
        &self,
        result: Result<PreviewRegistrySnapshot, PreviewSourceScaffoldError>,
        attempted: BTreeSet<PathBuf>,
    ) -> Result<PreviewRegistrySnapshot, PreviewSourceScaffoldError> {
        if result.is_err() {
            // Retain the previous registry's watched files while waiting
            // for a newly declared file to arrive or become parseable.
            self.router.publish_discovered_sources(
                self.published_sources.iter().cloned().chain(attempted),
            );
        }
        result
    }

    fn scan_manifest_candidate(
        project: &PreviewProject,
        sdk_version: &str,
        extra_exclusion: Option<&Path>,
        attempted: &mut BTreeSet<PathBuf>,
    ) -> Result<
        (SourceInputs, PreviewChangeRouter, PreviewRegistrySnapshot),
        PreviewSourceScaffoldError,
    > {
        let inputs = project.source_inputs(sdk_version)?;
        let router = inputs.change_router(extra_exclusion)?;
        let registry = inputs.registry_tracking(attempted)?;
        Ok((inputs, router, registry))
    }

    fn keep_failed_manifest_scan<T>(
        &self,
        manifest: &Path,
        candidate: Result<T, PreviewSourceScaffoldError>,
        attempted: &BTreeSet<PathBuf>,
    ) -> Result<T, PreviewSourceScaffoldError> {
        if let Err(error) = &candidate {
            let nested;
            let sources = match error {
                PreviewSourceScaffoldError::Discovery(PreviewDiscoveryError::Read {
                    path,
                    source,
                }) => {
                    nested = path.with_extension("").join("mod.rs");
                    // Only a conventional search records both missing
                    // candidates. Explicit paths must not watch guesses.
                    let alternative = (source.kind() == io::ErrorKind::NotFound
                        && attempted.contains(&nested))
                    .then_some(nested.as_path());
                    [Some(path.as_path()), alternative]
                }
                PreviewSourceScaffoldError::Discovery(PreviewDiscoveryError::Syntax {
                    path,
                    ..
                }) => [Some(path.as_path()), None],
                PreviewSourceScaffoldError::Discovery(PreviewDiscoveryError::AmbiguousModule(
                    flat,
                )) => {
                    // Discovery found both name.rs and name/mod.rs. Removing
                    // either one can make this manifest transaction valid.
                    nested = flat.with_extension("").join("mod.rs");
                    [Some(flat.as_path()), Some(nested.as_path())]
                }
                _ => [None, None],
            };
            self.router
                .publish_manifest_retry(manifest, sources.into_iter().flatten());
        }
        candidate
    }

    fn commit_source_paths(&mut self, registry: &PreviewRegistrySnapshot) {
        self.published_sources.clone_from(&registry.sources);
        self.router
            .publish_discovered_sources(self.published_sources.iter().cloned());
    }

    /// Source and manifest locations for a coordinator or a native watcher.
    /// Copies follow successful manifest refreshes for this source host,
    /// including moves of custom Cargo library directories.
    pub fn change_router(&self) -> Result<PreviewChangeRouter, PreviewSourceScaffoldError> {
        Ok(self.router.clone())
    }
}

impl PreviewReloadHost for PreviewSourceReloadHost {
    type Previews = PreviewRegistrySnapshot;
    type Error = PreviewSourceScaffoldError;

    async fn wait_for_analysis(&mut self) -> Result<(), Self::Error> {
        // Static discovery has no independent language-server barrier.
        Ok(())
    }

    async fn load_previews(&mut self, _source: &Path) -> Result<Self::Previews, Self::Error> {
        let inputs = self.inputs.clone();
        let (result, attempted_sources) = tokio::task::spawn_blocking(move || {
            let mut sources = BTreeSet::new();
            let result = inputs.registry_tracking(&mut sources);
            (result, sources)
        })
        .await?;
        self.keep_failed_scan(result, attempted_sources)
    }

    async fn publish_previews(
        &mut self,
        _source: &Path,
        previews: &Self::Previews,
    ) -> Result<(), Self::Error> {
        self.inputs
            .manifest
            .write_preview_registry(previews.source())?;
        self.commit_source_paths(previews);
        Ok(())
    }

    async fn refresh_manifest(&mut self, manifest: &Path) -> Result<(), Self::Error> {
        let project = self.project.clone();
        let sdk_version = self.sdk_version.clone();
        let extra_exclusion = self.extra_exclusion.clone();
        let (candidate, attempted) = tokio::task::spawn_blocking(move || {
            let mut attempted = BTreeSet::new();
            let candidate = Self::scan_manifest_candidate(
                &project,
                &sdk_version,
                extra_exclusion.as_deref(),
                &mut attempted,
            );
            (candidate, attempted)
        })
        .await?;
        let (inputs, router, registry) =
            self.keep_failed_manifest_scan(manifest, candidate, &attempted)?;
        inputs.prepare(&self.host_cargo_template, &registry, false)?;
        self.inputs = inputs;
        self.published_sources = registry.sources;
        router.publish_discovered_sources(self.published_sources.iter().cloned());
        self.router.publish_scope(router);
        Ok(())
    }
}

struct LibraryInput {
    package: String,
    library: String,
    directory: PathBuf,
    source: PathBuf,
}

#[derive(Clone)]
struct SourceInputs {
    libraries: Arc<[LibraryInput]>,
    manifest: PreviewManifest,
    registry_path: PathBuf,
}

impl SourceInputs {
    fn change_router(
        &self,
        extra_exclusion: Option<&Path>,
    ) -> Result<PreviewChangeRouter, PreviewSourceScaffoldError> {
        let mut router = self
            .manifest
            .change_router()
            .map_err(PreviewSourceScaffoldError::WatchScope)?;
        let directories = self
            .libraries
            .iter()
            .map(|library| {
                library
                    .source
                    .parent()
                    .ok_or(PreviewSourceScaffoldError::InvalidMetadata)
            })
            .collect::<Result<Vec<_>, _>>()?;
        router
            .include_source_directories(directories)
            .map_err(PreviewSourceScaffoldError::WatchScope)?;
        if let Some(target_dir) = extra_exclusion {
            router
                .exclude_directory(target_dir)
                .map_err(PreviewSourceScaffoldError::WatchScope)?;
        }
        #[cfg(feature = "preview-watch")]
        router
            .track_workspace_members()
            .map_err(PreviewSourceScaffoldError::WatchScope)?;
        Ok(router)
    }

    fn registry(&self) -> Result<PreviewRegistrySnapshot, PreviewSourceScaffoldError> {
        self.registry_tracking(&mut BTreeSet::new())
    }

    fn registry_tracking(
        &self,
        sources: &mut BTreeSet<PathBuf>,
    ) -> Result<PreviewRegistrySnapshot, PreviewSourceScaffoldError> {
        let mut previews = Vec::new();
        for library in self.libraries.iter() {
            previews.extend(discover_library_previews_tracking(
                &library.package,
                &library.library,
                &library.directory,
                &library.source,
                sources,
            )?);
        }
        Ok(PreviewRegistrySnapshot {
            source: generate_preview_registry([], &previews)?,
            count: previews.len(),
            sources: std::mem::take(sources),
        })
    }

    fn prepare(
        &self,
        host_cargo_template: &str,
        registry: &PreviewRegistrySnapshot,
        refresh_web_assets: bool,
    ) -> Result<PreviewSourcePreparation, PreviewSourceScaffoldError> {
        let cargo = self.manifest.prepare_cargo_scaffold(host_cargo_template)?;
        if refresh_web_assets {
            self.manifest
                .sync_host_web_assets()
                .map_err(PreviewSourceScaffoldError::WebAssets)?;
        }
        let registry_changed = self.manifest.write_preview_registry(registry.source())?;
        Ok(PreviewSourcePreparation {
            cargo,
            registry_changed,
            preview_count: registry.preview_count(),
            registry_path: self.registry_path.clone(),
        })
    }
}

struct Metadata(Value);

impl Metadata {
    fn packages(&self) -> Result<Vec<&Value>, PreviewSourceScaffoldError> {
        let members = array(&self.0, "workspace_members")?
            .iter()
            .map(|member| {
                member
                    .as_str()
                    .ok_or(PreviewSourceScaffoldError::InvalidMetadata)
            })
            .collect::<Result<HashSet<_>, _>>()?;
        let mut packages = Vec::with_capacity(members.len());
        for package in array(&self.0, "packages")? {
            if members.contains(string(package, "id")?) {
                packages.push((string(package, "manifest_path")?, package));
            }
        }
        if members.len() != packages.len() {
            return Err(PreviewSourceScaffoldError::InvalidMetadata);
        }
        packages.sort_unstable_by_key(|(path, _)| *path);
        Ok(packages.into_iter().map(|(_, package)| package).collect())
    }
}

fn string<'a>(object: &'a Value, key: &str) -> Result<&'a str, PreviewSourceScaffoldError> {
    object
        .get(key)
        .and_then(Value::as_str)
        .ok_or(PreviewSourceScaffoldError::InvalidMetadata)
}

fn array<'a>(object: &'a Value, key: &str) -> Result<&'a [Value], PreviewSourceScaffoldError> {
    object
        .get(key)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .ok_or(PreviewSourceScaffoldError::InvalidMetadata)
}
