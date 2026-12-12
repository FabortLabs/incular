//! Bounded watch hints for packages that may enter or leave a Cargo workspace.

use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

use glob::{MatchOptions, Pattern};

/// The root manifest's workspace member and exclude globs, read to know
/// where a future member package can appear.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorkspaceTopology {
    members: Vec<Pattern>,
    excludes: Vec<Pattern>,
    max_depth: usize,
    pub(crate) watch_roots: BTreeSet<PathBuf>,
}

impl WorkspaceTopology {
    /// Reads the globbed members and excludes of `root/Cargo.toml`. Cargo
    /// metadata still decides actual membership; these globs only tell a
    /// watcher where a future member can appear. Literal members and
    /// paths that leave the workspace are skipped.
    ///
    /// # Errors
    /// Returns an error when the manifest cannot be read or parsed.
    #[cfg(feature = "preview-discovery")]
    pub fn read(root: &Path) -> std::io::Result<Self> {
        use std::{fs, io, path::Component};

        let manifest = fs::read_to_string(root.join("Cargo.toml"))?;
        let manifest = manifest.parse::<toml::Table>().map_err(io::Error::other)?;
        let Some(workspace) = manifest.get("workspace").and_then(toml::Value::as_table) else {
            return Ok(Self::default());
        };
        let mut topology = Self::default();
        for (key, includes) in [("members", true), ("exclude", false)] {
            let Some(paths) = workspace.get(key).and_then(toml::Value::as_array) else {
                continue;
            };
            for path in paths.iter().filter_map(toml::Value::as_str) {
                let path = Path::new(path);
                // Do not extend a workspace watcher to unrelated roots.
                // Already-resolved external members keep their existing watches.
                let Some(components) = path
                    .components()
                    .filter_map(|component| match component {
                        Component::CurDir => None,
                        Component::Normal(part) => Some(part.to_str()),
                        _ => Some(None),
                    })
                    .collect::<Option<Vec<_>>>()
                else {
                    continue;
                };
                let wildcard = components
                    .iter()
                    .position(|component| component.contains(['*', '?', '[']));
                if includes && wildcard.is_none() {
                    // Literal members are already registered by Cargo metadata.
                    continue;
                }
                let Ok(pattern) = Pattern::new(&components.join("/")) else {
                    continue;
                };
                if includes {
                    let prefix = components[..wildcard.expect("globbed workspace member")]
                        .iter()
                        .collect::<PathBuf>();
                    topology.watch_roots.insert(root.join(prefix));
                    let depth = if components.contains(&"**") {
                        usize::MAX
                    } else {
                        components.len()
                    };
                    topology.max_depth = topology.max_depth.max(depth);
                    topology.members.push(pattern);
                } else {
                    topology.excludes.push(pattern);
                }
            }
        }
        Ok(topology)
    }

    /// The fixed prefixes under which globbed members can appear.
    #[must_use]
    pub fn watch_roots(&self) -> &BTreeSet<PathBuf> {
        &self.watch_roots
    }

    /// Whether `candidate` matches a member glob and no exclude glob.
    #[must_use]
    pub fn matches_package(&self, root: &Path, candidate: &Path) -> bool {
        let Ok(relative) = candidate.strip_prefix(root) else {
            return false;
        };
        let options = MatchOptions {
            case_sensitive: true,
            require_literal_separator: true,
            require_literal_leading_dot: false,
        };
        self.members
            .iter()
            .any(|pattern| pattern.matches_path_with(relative, options))
            && !self
                .excludes
                .iter()
                .any(|pattern| pattern.matches_path_with(relative, options))
    }

    /// The deepest member glob, or `None` when a `**` glob has no limit.
    #[must_use]
    pub fn depth_limit(&self) -> Option<usize> {
        (self.max_depth != usize::MAX).then_some(self.max_depth)
    }

    /// Whether a new directory may still lead to a member package.
    #[must_use]
    pub fn could_contain_package(&self, root: &Path, directory: &Path) -> bool {
        directory.strip_prefix(root).is_ok_and(|relative| {
            relative.components().count() <= self.max_depth
                && self
                    .watch_roots
                    .iter()
                    .any(|prefix| directory.starts_with(prefix) || prefix.starts_with(directory))
        })
    }
}
