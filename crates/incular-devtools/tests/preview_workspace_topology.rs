//! Watch hints from a workspace manifest's member and exclude globs.
#![cfg(all(feature = "preview-watch", feature = "preview-discovery"))]

use std::{collections::BTreeSet, fs};

use incular_devtools::preview_workspace_topology::WorkspaceTopology;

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
        *topology.watch_roots(),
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
