//! Bounded watch hints for packages that may enter or leave a Cargo workspace.

use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

use glob::{MatchOptions, Pattern};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct WorkspaceTopology {
    members: Vec<Pattern>,
    excludes: Vec<Pattern>,
    max_depth: usize,
    pub(crate) watch_roots: BTreeSet<PathBuf>,
}

impl WorkspaceTopology {
    // Cargo metadata continues to decide the actual membership. The root
    // manifest's globs only tell the watcher where a future member can appear.
    #[cfg(feature = "preview-discovery")]
    pub(crate) fn read(root: &Path) -> std::io::Result<Self> {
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

    pub(crate) fn matches_package(&self, root: &Path, candidate: &Path) -> bool {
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

    pub(crate) fn depth_limit(&self) -> Option<usize> {
        (self.max_depth != usize::MAX).then_some(self.max_depth)
    }

    pub(crate) fn could_contain_package(&self, root: &Path, directory: &Path) -> bool {
        directory.strip_prefix(root).is_ok_and(|relative| {
            relative.components().count() <= self.max_depth
                && self
                    .watch_roots
                    .iter()
                    .any(|prefix| directory.starts_with(prefix) || prefix.starts_with(directory))
        })
    }
}

#[cfg(all(test, feature = "preview-discovery"))]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn watch_hints_match_components_and_ignore_unrelated_roots() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        fs::write(
            root.join("Cargo.toml"),
            "[workspace]\nmembers=['crates/*','plugins/*/packages/[ab]*','../outside/*']\nexclude=['crates/ignored']\n",
        )
        .unwrap();
        let topology = WorkspaceTopology::read(root).unwrap();
        assert_eq!(
            topology.watch_roots,
            BTreeSet::from([root.join("crates"), root.join("plugins")]),
        );
        assert_eq!(topology.depth_limit(), Some(4));
        for path in ["crates/new", "plugins/alpha/packages/berry"] {
            assert!(topology.matches_package(root, &root.join(path)), "{path}");
        }
        for path in [
            "crates/ignored",
            "crates/new/private",
            "plugins/alpha/packages/cherry",
            "plugins/alpha/lib/berry",
            "outside/new",
        ] {
            assert!(!topology.matches_package(root, &root.join(path)), "{path}");
        }
        assert!(
            !topology.could_contain_package(root, &root.join("plugins/alpha/packages/berry/src"))
        );
    }

    #[test]
    fn a_recursive_glob_has_no_fixed_depth_limit() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        fs::write(
            root.join("Cargo.toml"),
            "[workspace]\nmembers=['groups/**/packages/*']\n",
        )
        .unwrap();
        let topology = WorkspaceTopology::read(root).unwrap();
        assert_eq!(topology.depth_limit(), None);
        assert!(topology.matches_package(root, &root.join("groups/team/subteam/packages/new")));
        assert!(!topology.matches_package(root, &root.join("groups/team/subteam/private/new")));
    }
}
