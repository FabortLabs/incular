//! Mirrors the host web assets into generated preview output, not vice versa.
use std::{fs, io, path::Path};

use incular_devtools::preview_manifest::{PreviewManifest, PreviewManifestError};

fn setup(root: &Path) -> PreviewManifest {
    let manifest = root.join("Cargo.toml");
    fs::write(&manifest, "[package]\nname='preview'\nversion='0.1.0'\n").unwrap();
    let preview = PreviewManifest::new(root.join(".widget_preview"), "pinned", manifest);
    preview.generate().unwrap();
    preview
}

#[test]
fn each_start_copies_the_custom_index_and_removes_deleted_assets() {
    let dirs = tempfile::tempdir().unwrap();
    let root = dirs.path();
    let preview = setup(root);
    let host = root.join("web");
    let output = root.join(".widget_preview/web");
    fs::create_dir(&host).unwrap();
    fs::write(host.join("index.html"), "<html>custom index</html>").unwrap();
    fs::write(host.join("stale.js"), "console.log(\"stale\");").unwrap();

    assert!(preview.sync_host_web_assets().unwrap());
    assert_eq!(
        fs::read_to_string(output.join("index.html")).unwrap(),
        "<html>custom index</html>"
    );
    assert_eq!(
        fs::read_to_string(output.join("stale.js")).unwrap(),
        "console.log(\"stale\");"
    );

    fs::remove_file(host.join("stale.js")).unwrap();
    fs::write(host.join("new.js"), "console.log(\"new\");").unwrap();
    assert!(preview.sync_host_web_assets().unwrap());
    assert!(!output.join("stale.js").exists());
    assert_eq!(
        fs::read_to_string(output.join("new.js")).unwrap(),
        "console.log(\"new\");"
    );
    assert_eq!(
        fs::read_to_string(output.join("index.html")).unwrap(),
        "<html>custom index</html>"
    );
    assert!(
        preview.path().is_file(),
        "other generated files survive both copies"
    );
    assert_eq!(
        fs::read_to_string(host.join("new.js")).unwrap(),
        "console.log(\"new\");"
    );
}

#[test]
fn a_project_without_a_web_directory_keeps_the_scaffold_default() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let preview = setup(root);
    let output = root.join(".widget_preview/web");
    fs::create_dir(&output).unwrap();
    fs::write(output.join("index.html"), "<html>default</html>").unwrap();
    assert!(!preview.sync_host_web_assets().unwrap());
    assert_eq!(
        fs::read_to_string(output.join("index.html")).unwrap(),
        "<html>default</html>"
    );
}

#[test]
fn nested_assets_replace_stale_subdirectories_without_touching_source() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let preview = setup(root);
    let host = root.join("web");
    let output = root.join(".widget_preview/web");
    fs::create_dir_all(host.join("assets/deep")).unwrap();
    fs::create_dir_all(output.join("old/tree")).unwrap();
    fs::write(host.join("assets/deep/icon.bin"), [0_u8, 0x80, 0xff]).unwrap();
    fs::write(
        output.join("old/tree/keep.txt"),
        "stale in the generated copy",
    )
    .unwrap();
    assert!(preview.sync_host_web_assets().unwrap());
    assert_eq!(
        fs::read(output.join("assets/deep/icon.bin")).unwrap(),
        [0, 0x80, 0xff]
    );
    assert!(!output.join("old").exists());
    assert!(host.join("assets/deep/icon.bin").is_file());
}

#[test]
fn a_scaffold_path_cannot_overwrite_the_project_web_directory() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let preview = PreviewManifest::new(root, "pinned", root.join("Cargo.toml"));
    fs::create_dir(root.join("web")).unwrap();
    fs::write(root.join("web/index.html"), "project source").unwrap();
    assert!(matches!(
        preview.sync_host_web_assets(),
        Err(PreviewManifestError::Io { source, .. }) if source.kind() == io::ErrorKind::InvalidInput
    ));
    assert_eq!(
        fs::read_to_string(root.join("web/index.html")).unwrap(),
        "project source"
    );
}

#[cfg(unix)]
#[test]
fn a_link_in_the_project_or_scaffold_leaves_the_previous_output_untouched() {
    use std::os::unix::fs::symlink;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let preview = setup(root);
    let host = root.join("web");
    let dest = root.join(".widget_preview/web");
    let unrelated = root.join("outside");
    fs::create_dir(&host).unwrap();
    fs::create_dir(&dest).unwrap();
    fs::create_dir(&unrelated).unwrap();
    fs::write(dest.join("index.html"), "previous").unwrap();
    fs::write(unrelated.join("index.html"), "private").unwrap();
    symlink(&unrelated, host.join("link")).unwrap();
    assert!(preview.sync_host_web_assets().is_err());
    assert_eq!(
        fs::read_to_string(dest.join("index.html")).unwrap(),
        "previous"
    );
    assert!(
        fs::read_dir(root.join(".widget_preview"))
            .unwrap()
            .all(|entry| {
                !entry
                    .unwrap()
                    .file_name()
                    .to_string_lossy()
                    .starts_with(".preview-web-")
            })
    );

    fs::remove_file(host.join("link")).unwrap();
    fs::write(host.join("index.html"), "next").unwrap();
    fs::rename(&dest, root.join(".widget_preview/saved")).unwrap();
    symlink(&unrelated, &dest).unwrap();
    assert!(preview.sync_host_web_assets().is_err());
    assert_eq!(
        fs::read_to_string(unrelated.join("index.html")).unwrap(),
        "private"
    );
    assert_eq!(
        fs::read_to_string(root.join(".widget_preview/saved/index.html")).unwrap(),
        "previous"
    );
}

#[test]
fn an_unmarked_directory_is_not_treated_as_generated_preview_output() {
    let dir = tempfile::tempdir().unwrap();
    let host = dir.path().join("web");
    let other = dir.path().join("other");
    fs::create_dir(&host).unwrap();
    fs::create_dir_all(other.join("web")).unwrap();
    fs::write(host.join("index.html"), "project").unwrap();
    fs::write(other.join("web/index.html"), "unrelated").unwrap();
    let preview = PreviewManifest::new(&other, "pinned", dir.path().join("Cargo.toml"));
    assert!(preview.sync_host_web_assets().is_err());
    assert_eq!(
        fs::read_to_string(other.join("web/index.html")).unwrap(),
        "unrelated"
    );
}
