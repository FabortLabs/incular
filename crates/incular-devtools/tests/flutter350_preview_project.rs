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
