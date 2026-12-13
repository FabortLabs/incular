//! Preview start validates the project before touching generated output.
use std::{
    fs,
    path::{Path, PathBuf},
};

use incular_devtools::preview_project::{PreviewProject, PreviewProjectError};

fn package(root: &Path, name: &str) {
    fs::create_dir_all(root.join("src")).unwrap();
    fs::write(
        root.join("Cargo.toml"),
        format!("[package]\nname={name:?}\nversion='0.1.0'\n"),
    )
    .unwrap();
    fs::write(root.join("src/lib.rs"), "pub fn example() {}\n").unwrap();
}

#[test]
fn a_missing_directory_reports_the_requested_path_and_creates_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let requested = PathBuf::from("foo");
    assert!(matches!(
        PreviewProject::locate(dir.path(), std::slice::from_ref(&requested)),
        Err(PreviewProjectError::DirectoryNotFound { path }) if path == requested
    ));
    assert!(fs::read_dir(dir.path()).unwrap().next().is_none());
}

#[test]
fn multiple_positionals_fail_before_any_project_is_opened() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("not even a directory");
    assert!(matches!(
        PreviewProject::locate(dir.path(), &[missing.clone(), missing]),
        Err(PreviewProjectError::MultipleDirectories)
    ));
    assert!(fs::read_dir(dir.path()).unwrap().next().is_none());
}

#[test]
fn an_existing_directory_without_cargo_manifest_is_not_a_project() {
    let dir = tempfile::tempdir().unwrap();
    let canonical = fs::canonicalize(dir.path()).unwrap();
    assert!(matches!(
        PreviewProject::locate(dir.path(), &[]),
        Err(PreviewProjectError::MissingManifest { path }) if path == canonical
    ));
    assert!(fs::read_dir(dir.path()).unwrap().next().is_none());
}

#[test]
fn an_invocation_from_a_workspace_member_places_the_scaffold_at_the_root() {
    let dir = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(dir.path()).unwrap();
    let member = root.join("my_app");
    package(&member, "my_app");
    fs::write(
        root.join("Cargo.toml"),
        "[workspace]\nmembers=['my_app']\nresolver='2'\n",
    )
    .unwrap();
    let project = PreviewProject::locate(&member, &[]).unwrap();
    assert_eq!(project.selected_manifest(), member.join("Cargo.toml"));
    assert_eq!(project.root_manifest(), root.join("Cargo.toml"));
    assert_eq!(project.scaffold_path(), root.join(".widget_preview"));
    assert!(!project.scaffold_path().exists());
    assert!(
        !root.join("Cargo.lock").exists(),
        "workspace discovery is read-only"
    );
    project.preview_manifest("pinned").generate().unwrap();
    assert!(project.scaffold_path().is_dir());
    assert!(!member.join(".widget_preview").exists());
}

#[test]
fn an_explicit_relative_project_does_not_follow_an_unrelated_invocation_root() {
    let dir = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(dir.path()).unwrap();
    let app = root.join("project with spaces");
    package(&app, "sample");
    let project = PreviewProject::locate(&root, &[PathBuf::from("project with spaces")]).unwrap();
    assert_eq!(project.selected_manifest(), app.join("Cargo.toml"));
    assert_eq!(project.root_manifest(), app.join("Cargo.toml"));
    assert_eq!(project.scaffold_path(), app.join(".widget_preview"));
    assert!(!project.scaffold_path().exists());
}

#[test]
fn a_fresh_project_prepares_and_reuses_its_cargo_scaffold_then_repairs_missing_output() {
    use incular_devtools::preview_manifest::{PreviewRegeneration, PreviewScaffoldInvalidation};
    use std::{
        fs::FileTimes,
        time::{Duration, SystemTime},
    };

    const TEMPLATE: &str = "[package]\nname='preview-host'\nversion='0.1.0'\n";
    const UPDATED: &str =
        "[package]\nname='preview-host'\nversion='0.2.0'\n[features]\npreview=[]\n";
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("fresh project");
    package(&root, "widget_demo");
    let project = PreviewProject::locate(&root, &[]).unwrap();
    let scaffold = project.scaffold_path();
    let manifest = project.preview_manifest("sdk1");
    assert!(!root.join("target").exists());
    assert!(!scaffold.exists());
    assert_eq!(
        manifest.prepare_cargo_scaffold(TEMPLATE).unwrap(),
        PreviewRegeneration::Scaffold(PreviewScaffoldInvalidation::MissingScaffold)
    );
    let host = scaffold.join("Cargo.toml");
    let generated = fs::read_to_string(&host).unwrap();
    let parsed: toml::Table = generated.parse().unwrap();
    assert_eq!(parsed["package"]["name"].as_str(), Some("preview-host"));
    let canonical = root.canonicalize().unwrap();
    let path = canonical.to_str().unwrap();
    let expected = if cfg!(windows) {
        path.replace('\\', "/")
    } else {
        path.to_owned()
    };
    assert_eq!(
        parsed["dependencies"]["widget_demo"]["path"].as_str(),
        Some(expected.as_str())
    );
    let marker_path = manifest.path();
    let marker = fs::read(&marker_path).unwrap();
    let files = [&host, &marker_path];
    let anchor = SystemTime::UNIX_EPOCH + Duration::from_secs(946_684_800);
    let stored_times = files.map(|path| {
        fs::OpenOptions::new()
            .write(true)
            .open(path)
            .unwrap()
            .set_times(FileTimes::new().set_modified(anchor))
            .unwrap();
        fs::metadata(path).unwrap().modified().unwrap()
    });
    assert_eq!(
        manifest.prepare_cargo_scaffold(TEMPLATE).unwrap(),
        PreviewRegeneration::None
    );
    assert_eq!(fs::read(manifest.path()).unwrap(), marker);
    assert_eq!(fs::read_to_string(&host).unwrap(), generated);
    assert_eq!(
        files.map(|path| fs::metadata(path).unwrap().modified().unwrap()),
        stored_times,
        "a repeat startup must not rewrite even byte-identical scaffold files",
    );

    let damaged = generated.replace("preview-host", "preview-lost");
    assert_ne!(damaged, generated);
    assert_eq!(damaged.len(), generated.len());
    fs::write(&host, damaged).unwrap();
    assert_eq!(
        manifest.prepare_cargo_scaffold(TEMPLATE).unwrap(),
        PreviewRegeneration::Scaffold(PreviewScaffoldInvalidation::HostManifestChanged)
    );
    assert_eq!(fs::read_to_string(&host).unwrap(), generated);
    assert_eq!(fs::read(manifest.path()).unwrap(), marker);

    let mut legacy: serde_json::Value = serde_json::from_slice(&marker).unwrap();
    assert!(
        legacy
            .as_object_mut()
            .unwrap()
            .remove("cargo-host-manifest-hash")
            .is_some()
    );
    fs::write(manifest.path(), serde_json::to_vec(&legacy).unwrap()).unwrap();
    assert_eq!(
        manifest.prepare_cargo_scaffold(TEMPLATE).unwrap(),
        PreviewRegeneration::Scaffold(PreviewScaffoldInvalidation::HostManifestChanged)
    );
    assert_eq!(fs::read(manifest.path()).unwrap(), marker);
    assert_eq!(
        manifest.prepare_cargo_scaffold(TEMPLATE).unwrap(),
        PreviewRegeneration::None
    );

    assert!(
        manifest
            .prepare_cargo_scaffold("this will not parse")
            .is_err()
    );
    assert_eq!(fs::read_to_string(&host).unwrap(), generated);
    assert_eq!(fs::read(manifest.path()).unwrap(), marker);
    assert_eq!(
        manifest.prepare_cargo_scaffold(UPDATED).unwrap(),
        PreviewRegeneration::Scaffold(PreviewScaffoldInvalidation::HostTemplateChanged)
    );
    let parsed: toml::Table = fs::read_to_string(&host).unwrap().parse().unwrap();
    assert_eq!(parsed["package"]["version"].as_str(), Some("0.2.0"));
    assert!(
        parsed["features"]
            .as_table()
            .unwrap()
            .contains_key("preview")
    );
    fs::remove_file(&host).unwrap();
    assert_eq!(
        manifest.prepare_cargo_scaffold(UPDATED).unwrap(),
        PreviewRegeneration::Scaffold(PreviewScaffoldInvalidation::MissingHostManifest)
    );
    assert!(host.is_file());
}

#[cfg(unix)]
#[test]
fn scaffold_preparation_refuses_to_write_through_an_existing_symlink() {
    let fixture = tempfile::tempdir().unwrap();
    let project = fixture.path().join("project");
    let unrelated = fixture.path().join("unrelated");
    package(&project, "project");
    package(&unrelated, "unrelated");
    let selection = PreviewProject::locate(&project, &[]).unwrap();
    std::os::unix::fs::symlink(&unrelated, selection.scaffold_path()).unwrap();
    let marker = unrelated.join(incular_devtools::preview_manifest::PreviewManifest::FILE_NAME);
    let existing = fs::read(unrelated.join("Cargo.toml")).unwrap();
    let scaffold = selection.preview_manifest("sdk1");
    let result = scaffold.prepare_cargo_scaffold("[package]\nname='new_host'\nversion='0.1.0'\n");
    assert!(result.is_err());
    assert!(!marker.exists());
    assert_eq!(fs::read(unrelated.join("Cargo.toml")).unwrap(), existing);
}

#[test]
fn the_cargo_scaffold_seeds_only_a_missing_lock_from_the_workspace() {
    use incular_devtools::preview_manifest::PreviewRegeneration;

    const TEMPLATE: &str = "[package]\nname='preview-host'\nversion='0.1.0'\n";
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let member = root.join("gallery");
    package(&member, "gallery");
    fs::write(
        root.join("Cargo.toml"),
        "[workspace]\nmembers=['gallery']\nresolver='2'\n",
    )
    .unwrap();
    let root_lock = root.join("Cargo.lock");
    let root_v1 = b"# Workspace dependency versions\nversion = 4\n";
    fs::write(&root_lock, root_v1).unwrap();
    let project = PreviewProject::locate(&member, &[]).unwrap();
    let manifest = project.preview_manifest("pinned");
    manifest.prepare_cargo_scaffold(TEMPLATE).unwrap();
    let host_lock = project.scaffold_path().join("Cargo.lock");
    assert_eq!(fs::read(&host_lock).unwrap(), root_v1);
    assert!(!member.join("Cargo.lock").exists());

    let host_bytes = b"# The host has locked its own local dependency graph\nversion = 4\n";
    fs::write(&host_lock, host_bytes).unwrap();
    let root_v2 = b"# The application rebuilt with different dependencies\nversion = 4\n";
    fs::write(&root_lock, root_v2).unwrap();
    assert_eq!(
        manifest.prepare_cargo_scaffold(TEMPLATE).unwrap(),
        PreviewRegeneration::None
    );
    assert_eq!(fs::read(&host_lock).unwrap(), host_bytes);
    assert_eq!(fs::read(&root_lock).unwrap(), root_v2);

    fs::remove_file(&host_lock).unwrap();
    assert_eq!(
        manifest.prepare_cargo_scaffold(TEMPLATE).unwrap(),
        PreviewRegeneration::None
    );
    assert_eq!(fs::read(&host_lock).unwrap(), root_v2);
}

#[cfg(unix)]
#[test]
fn preview_lock_preparation_never_follows_links() {
    use std::os::unix::fs::symlink;

    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("source");
    package(&root, "gallery");
    let borrowed = temp.path().join("outside");
    fs::write(&borrowed, b"unrelated\n").unwrap();
    symlink(&borrowed, root.join("Cargo.lock")).unwrap();
    let project = PreviewProject::locate(&root, &[]).unwrap();
    let manifest = project.preview_manifest("pinned");
    let template = "[package]\nname='preview-host'\nversion='0.1.0'\n";
    manifest.prepare_cargo_scaffold(template).unwrap();
    let host_lock = project.scaffold_path().join("Cargo.lock");
    assert!(!host_lock.exists(), "a linked source lock is not a seed");

    symlink(&borrowed, &host_lock).unwrap();
    assert!(manifest.prepare_cargo_scaffold(template).is_err());
    assert_eq!(fs::read(&borrowed).unwrap(), b"unrelated\n");
}
