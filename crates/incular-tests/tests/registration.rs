//! A test file compiles only when a `mod.rs` lists it, so a forgotten line
//! would silently drop its tests. These checks catch that.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

const WORKSPACE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

fn rust_files(directory: &Path) -> BTreeSet<String> {
    fs::read_dir(directory)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "rs"))
        .map(|path| path.file_name().unwrap().to_str().unwrap().to_owned())
        .filter(|name| name != "mod.rs")
        .collect()
}

/// The files a crate builds as test targets of their own (`[[test]]` in its
/// `Cargo.toml`), such as tests of a feature turned off, which the suite
/// does not mount.
fn own_test_targets(manifest: &Path) -> BTreeSet<String> {
    let mut targets = BTreeSet::new();
    let mut in_test = false;
    for line in fs::read_to_string(manifest).unwrap().lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_test = line == "[[test]]";
        } else if in_test
            && let Some(path) = line
                .strip_prefix("path = \"tests/")
                .and_then(|rest| rest.strip_suffix('"'))
        {
            targets.insert(path.to_owned());
        }
    }
    targets
}

fn listed_paths(module: &Path) -> BTreeSet<String> {
    fs::read_to_string(module)
        .unwrap()
        .lines()
        .filter_map(|line| line.strip_prefix("#[path = \"")?.strip_suffix("\"]"))
        .map(str::to_owned)
        .collect()
}

#[test]
fn every_crate_test_file_is_listed_in_its_mod_rs() {
    let crates = Path::new(WORKSPACE).join("crates");
    let suite = listed_paths(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/main.rs"));
    for entry in fs::read_dir(&crates).unwrap() {
        let tests = entry.unwrap().path().join("tests");
        // This crate's own `tests/` holds the binary's root, not a crate's tests.
        if tests.parent().unwrap().ends_with("incular-tests") {
            continue;
        }
        let files = if tests.is_dir() {
            let own = own_test_targets(&tests.parent().unwrap().join("Cargo.toml"));
            rust_files(&tests).difference(&own).cloned().collect()
        } else {
            BTreeSet::new()
        };
        if files.is_empty() {
            continue;
        }
        let module = tests.join("mod.rs");
        let crate_name = tests
            .parent()
            .unwrap()
            .file_name()
            .unwrap()
            .to_str()
            .unwrap();
        assert!(
            suite.contains(&format!("../../{crate_name}/tests/mod.rs")),
            "tests/main.rs does not mount {crate_name}'s tests"
        );
        let listed = listed_paths(&module);
        let missing: Vec<_> = files.difference(&listed).collect();
        assert!(
            missing.is_empty(),
            "{} does not list {missing:?}",
            module.display()
        );
    }
}

#[test]
fn every_example_test_is_listed() {
    let listed = listed_paths(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/examples.rs"));
    for entry in fs::read_dir(Path::new(WORKSPACE).join("examples")).unwrap() {
        let example = entry.unwrap().path();
        // `hot_reload` is its own package with its own test target.
        if example.file_name().unwrap() == "hot_reload"
            || !example.join("tests/example_tests.rs").is_file()
        {
            continue;
        }
        let name = example.file_name().unwrap().to_str().unwrap();
        let path = format!("../../../examples/{name}/tests/example_tests.rs");
        assert!(
            listed.contains(&path),
            "tests/examples.rs does not list {path}"
        );
    }
}
