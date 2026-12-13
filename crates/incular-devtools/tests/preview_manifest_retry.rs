//! A manifest retry only watches workspace sources outside generated output.
#![cfg(feature = "preview-discovery")]

use incular_devtools::preview_changes::{PreviewChange, PreviewChangeRouter};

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
