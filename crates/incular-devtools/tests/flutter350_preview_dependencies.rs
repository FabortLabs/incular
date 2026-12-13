use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use incular_devtools::preview_manifest::PreviewManifest;

const TEMPLATE: &str = r#"
[package]
name = "preview-host"
version = "0.1.0"
edition = "2024"

[package.metadata.incular-preview]
host = "retained"

[workspace]
"#;

fn package(directory: &Path, name: &str, dependencies: &str) -> PathBuf {
    fs::create_dir_all(directory.join("src")).unwrap();
    fs::write(directory.join("src/lib.rs"), "").unwrap();
    let manifest = directory.join("Cargo.toml");
    fs::write(
        &manifest,
        format!(
            "[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n{dependencies}"
        ),
    )
    .unwrap();
    manifest
}

#[test]
fn preview_host_links_workspace_packages_and_resolves_version_based_peer_references() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("Cargo.toml");
    fs::write(
        &root,
        "[workspace]\nmembers = [\"abcd\", \"example\"]\nresolver = \"3\"\n",
    )
    .unwrap();
    let library = package(&temp.path().join("abcd"), "abcd", "");
    let example = package(
        &temp.path().join("example"),
        "example",
        "[dependencies]\nabcd = \"0.1\"\n",
    );
    let scaffold = temp.path().join("scaffold");
    let manifest = PreviewManifest::new(&scaffold, "sdk", &root)
        .workspace_members([library.clone(), example.clone()]);
    manifest.write_scaffold_dependencies(TEMPLATE).unwrap();
    let generated = scaffold.join("Cargo.toml");
    let contents: toml::Table = fs::read_to_string(&generated).unwrap().parse().unwrap();
    for (name, member) in [("abcd", &library), ("example", &example)] {
        let path = member.parent().unwrap();
        let as_text = path.to_str().unwrap();
        let expected = if cfg!(windows) {
            as_text.replace('\\', "/")
        } else {
            as_text.to_owned()
        };
        assert_eq!(
            contents["dependencies"][name]["path"].as_str(),
            Some(expected.as_str())
        );
        assert_eq!(
            contents["patch"]["crates-io"][name]["path"].as_str(),
            Some(expected.as_str())
        );
    }

    fs::create_dir_all(scaffold.join("src")).unwrap();
    fs::write(scaffold.join("src/lib.rs"), "").unwrap();
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let result = Command::new(cargo)
        .args([
            "metadata",
            "--offline",
            "--format-version",
            "1",
            "--manifest-path",
        ])
        .arg(&generated)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let metadata: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    let packages = metadata["packages"].as_array().unwrap();
    let abcd = packages
        .iter()
        .find(|package| package["name"] == "abcd")
        .unwrap();
    let example = packages
        .iter()
        .find(|package| package["name"] == "example")
        .unwrap();
    assert!(abcd["source"].is_null());
    let peer = metadata["resolve"]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["id"] == example["id"])
        .unwrap();
    assert!(
        peer["deps"]
            .as_array()
            .unwrap()
            .iter()
            .any(|dep| dep["pkg"] == abcd["id"])
    );

    PreviewManifest::new(&scaffold, "sdk", root)
        .workspace_members([library])
        .write_scaffold_dependencies(TEMPLATE)
        .unwrap();
    let refreshed: toml::Table = fs::read_to_string(generated).unwrap().parse().unwrap();
    assert!(refreshed["dependencies"].get("example").is_none());
    assert!(refreshed["patch"]["crates-io"].get("example").is_none());
    assert_eq!(
        refreshed["package"]["metadata"]["incular-preview"]["host"].as_str(),
        Some("retained")
    );
}

#[test]
fn duplicate_local_names_do_not_overwrite_an_existing_scaffold() {
    let temp = tempfile::tempdir().unwrap();
    let root = package(&temp.path().join("root"), "same", "");
    let member = package(&temp.path().join("member"), "same", "");
    let scaffold = temp.path().join("scaffold");
    fs::create_dir_all(&scaffold).unwrap();
    let generated = scaffold.join("Cargo.toml");
    fs::write(&generated, TEMPLATE).unwrap();
    let result = PreviewManifest::new(scaffold, "sdk", root)
        .workspace_members([member])
        .write_scaffold_dependencies(TEMPLATE);
    assert!(matches!(
        result,
        Err(incular_devtools::preview_dependencies::PreviewDependenciesError::DuplicatePackage(name))
            if name == "same"
    ));
    assert_eq!(fs::read_to_string(generated).unwrap(), TEMPLATE);
}

#[test]
fn a_local_sdk_keeps_the_hosts_requested_features_and_builds_web_only() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("Cargo.toml");
    fs::write(
        &root,
        "[workspace]\nmembers=['sdk','example']\nresolver='3'\n",
    )
    .unwrap();
    let sdk = package(
        &temp.path().join("sdk"),
        "incular",
        "[features]\ndefault=['desktop']\ndesktop=[]\nweb=[]\n",
    );
    fs::write(
        sdk.parent().unwrap().join("src/lib.rs"),
        "#[cfg(all(feature = \"web\", not(feature = \"desktop\")))]\n\
         pub fn browser_marker() -> &'static str { \"web-only\" }\n",
    )
    .unwrap();
    let example = package(&temp.path().join("example"), "example", "");
    fs::write(
        example.parent().unwrap().join("src/lib.rs"),
        "pub fn marker() -> &'static str { \"example\" }",
    )
    .unwrap();
    let scaffold = temp.path().join("scaffold");
    let template = format!(
        "{TEMPLATE}\n[dependencies]\n\
         incular={{git='https://example.invalid/sdk', rev='old', version='0.1', default-features=false, features=['web']}}\n\
         example='0.1'\n"
    );
    PreviewManifest::new(&scaffold, "sdk", &root)
        .workspace_members([sdk, example])
        .write_scaffold_dependencies(&template)
        .unwrap();

    let generated: toml::Table = fs::read_to_string(scaffold.join("Cargo.toml"))
        .unwrap()
        .parse()
        .unwrap();
    let dependency = &generated["dependencies"]["incular"];
    assert_eq!(
        dependency
            .get("default-features")
            .and_then(toml::Value::as_bool),
        Some(false)
    );
    let features = dependency["features"].as_array().unwrap();
    assert_eq!(features.len(), 1);
    assert_eq!(features[0].as_str(), Some("web"));
    assert_eq!(dependency["version"].as_str(), Some("0.1"));
    assert!(dependency.get("git").is_none());
    assert!(dependency.get("rev").is_none());
    assert!(
        dependency["path"]
            .as_str()
            .is_some_and(|path| path.ends_with("/sdk"))
    );
    assert_eq!(
        generated["dependencies"]["example"]["version"].as_str(),
        Some("0.1")
    );

    fs::create_dir_all(scaffold.join("src")).unwrap();
    fs::write(
        scaffold.join("src/main.rs"),
        "fn main() { assert_eq!(incular::browser_marker(), \"web-only\"); \
         assert_eq!(example::marker(), \"example\"); }",
    )
    .unwrap();
    let executable = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let result = Command::new(executable)
        .current_dir(scaffold)
        .env("CARGO_TARGET_DIR", temp.path().join("target"))
        .args(["run", "--offline", "--quiet", "-j1"])
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

#[test]
fn a_same_named_local_package_cannot_replace_an_unrelated_dependency_alias() {
    use incular_devtools::preview_dependencies::PreviewDependenciesError;

    let temp = tempfile::tempdir().unwrap();
    let root = package(&temp.path().join("local"), "incular", "");
    let scaffold = temp.path().join("scaffold");
    fs::create_dir_all(&scaffold).unwrap();
    let generated = scaffold.join("Cargo.toml");
    fs::write(&generated, TEMPLATE).unwrap();
    let collision =
        format!("{TEMPLATE}\n[dependencies]\nincular={{package='different-sdk', version='0.1'}}\n");
    let result =
        PreviewManifest::new(scaffold, "sdk", root).write_scaffold_dependencies(&collision);
    assert!(matches!(
        result,
        Err(PreviewDependenciesError::ConflictingDependencyAlias { name, package })
            if name == "incular" && package == "different-sdk"
    ));
    assert_eq!(fs::read_to_string(generated).unwrap(), TEMPLATE);
}
