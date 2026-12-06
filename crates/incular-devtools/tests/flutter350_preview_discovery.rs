//! Source fixtures exercise native widget preview discovery and registry updates.
#![cfg(feature = "preview-discovery")]

use std::{fs, path::Path};

use incular_devtools::{
    preview_codegen::{PreviewNamespace, generate_preview_registry},
    preview_discovery::{PreviewDiscoveryError, discover_library_previews},
};

fn put(root: &Path, file: &str, contents: &str) {
    let path = root.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, contents).unwrap();
}

fn scan(
    root: &Path,
) -> Result<Vec<incular_devtools::preview_codegen::DiscoveredPreview>, PreviewDiscoveryError> {
    discover_library_previews(
        "example-package",
        "example_lib",
        root,
        Path::new("src/lib.rs"),
    )
}

#[test]
fn explicit_factories_are_reported_with_public_module_path_and_source_position() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    put(
        root,
        "src/lib.rs",
        r#"
pub mod gallery;
mod private;
#[cfg(test)] pub mod tests;
#[cfg_attr(not(test), path = "unexpanded.rs")] pub mod custom;
pub mod inline { pub mod samples; }
pub fn ordinary() {}
const EXAMPLE: &str = "incular::widget_preview! { pub fn quoted() { todo!() } }";
// incular::widget_preview! { pub fn commented() { todo!() } }
other::widget_preview! { pub fn unrelated() { todo!() } }
#[cfg(test)]
incular::widget_preview! { pub fn test_preview() { todo!() } }
incular::widget_preview! { pub fn root_sample() { todo!() } }
"#,
    );
    put(
        root,
        "src/private.rs",
        "incular::widget_preview! { pub fn hidden() { todo!() } }",
    );
    put(
        root,
        "src/gallery/mod.rs",
        "// correct source\nincular::widget_preview! {\n    \"Text with spaces\";\n    pub fn text() { todo!() }\n}\n",
    );
    put(
        root,
        "src/inline/samples.rs",
        "::incular::widget_preview! { pub fn child() { todo!() } }",
    );

    let previews = scan(root).unwrap();
    assert_eq!(
        previews
            .iter()
            .map(|p| p.function.as_str())
            .collect::<Vec<_>>(),
        ["text", "child", "root_sample"]
    );
    assert_eq!(
        previews[0].library,
        PreviewNamespace::Package("example_lib::gallery".into())
    );
    assert_eq!(
        previews[1].library,
        PreviewNamespace::Package("example_lib::inline::samples".into())
    );
    assert_eq!(previews[0].package.as_deref(), Some("example-package"));
    assert_eq!(previews[0].name.as_deref(), Some("Text with spaces"));
    assert_eq!((previews[0].line, previews[0].column), (4, 12));
    let source = url::Url::parse(&previews[0].source_uri)
        .unwrap()
        .to_file_path()
        .unwrap();
    assert_eq!(
        source,
        root.join("src/gallery/mod.rs").canonicalize().unwrap()
    );
    let registry = generate_preview_registry([], &previews).unwrap();
    assert!(registry.contains("use ::example_lib::gallery as _i1;"));
    assert!(registry.contains("name: Some(\"Text with spaces\"), build: _i1::text"));
    assert!(registry.contains("build: _i2::child"));
    assert!(registry.contains("build: _i3::root_sample"));
}

#[test]
fn explicit_paths_use_rust_module_resolution_and_physical_source_locations() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    put(
        root,
        "src/lib.rs",
        r#"
#[path = "custom/renamed.rs"]
pub mod alias;
pub mod regular;
#[path = "shifted"]
pub mod inline { #[path = "renamed.rs"] pub mod alias; }
#[cfg(any())]
#[path = "missing.rs"]
pub mod inactive;
"#,
    );
    put(
        root,
        "src/custom/renamed.rs",
        r#"
pub mod ordinary;
#[path = "parallel.rs"]
pub mod sibling;
pub mod inner { #[path = "nested.rs"] pub mod child; }
"#,
    );
    put(
        root,
        "src/regular.rs",
        r#"
#[path = "parallel.rs"] pub mod selected;
pub mod inline { #[path = "nested.rs"] pub mod child; }
#[path = "shifted_again"] pub mod other { pub mod conventional; }
"#,
    );
    let expected = [
        ("alias::ordinary", "src/custom/ordinary.rs", "first"),
        ("alias::sibling", "src/custom/parallel.rs", "second"),
        ("alias::inner::child", "src/custom/inner/nested.rs", "third"),
        ("regular::selected", "src/parallel.rs", "fourth"),
        (
            "regular::inline::child",
            "src/regular/inline/nested.rs",
            "fifth",
        ),
        (
            "regular::other::conventional",
            "src/shifted_again/conventional.rs",
            "sixth",
        ),
        ("inline::alias", "src/shifted/renamed.rs", "seventh"),
    ];
    for (_, path, function) in expected {
        put(
            root,
            path,
            &format!(
                "// source location\nincular::widget_preview! {{\n    pub fn {function}() {{ \"{function}\" }}\n}}"
            ),
        );
    }

    let previews = scan(root).unwrap();
    assert_eq!(previews.len(), expected.len());
    for (preview, (namespace, path, function)) in previews.iter().zip(expected) {
        assert_eq!(
            preview.library,
            PreviewNamespace::Package(format!("example_lib::{namespace}"))
        );
        assert_eq!(preview.function, function);
        assert_eq!((preview.line, preview.column), (3, 12));
        assert_eq!(
            url::Url::parse(&preview.source_uri)
                .unwrap()
                .to_file_path()
                .unwrap(),
            root.join(path).canonicalize().unwrap()
        );
    }

    // Invoke the compiler in the integration run so the scanner cannot agree
    // with a hand-written expectation that is not actually reachable in Rust.
    if let Some(rustc) = std::env::var_os("INCULAR_PREVIEW_RUSTC_SMOKE") {
        let header = r#"
extern crate self as incular;
extern crate self as example_lib;
pub mod widgets { pub type Widget = &'static str; }
pub mod widget_previews {
    #[derive(Default)]
    pub struct PreviewBuilder {
        pub name: Option<String>,
        pub source_location: Option<PreviewSourceLocation>,
    }
    impl PreviewBuilder {
        pub fn new() -> Self { Self::default() }
        pub fn build(self) -> Self { self }
    }
    pub struct PreviewSourceLocation { pub uri: String, pub line: Option<u32>, pub column: Option<u32> }
    pub struct PreviewGalleryEntry(pub PreviewBuilder, pub crate::widgets::Widget);
    impl PreviewGalleryEntry {
        pub fn new(preview: PreviewBuilder, widget: crate::widgets::Widget) -> Self {
            Self(preview, widget)
        }
    }
}
#[macro_export]
macro_rules! widget_preview {
    (pub fn $function:ident() $body:block) => { pub fn $function() -> crate::widgets::Widget $body };
}
"#;
        let library = root.join("src/lib.rs");
        let declarations = fs::read_to_string(&library).unwrap();
        let registry = generate_preview_registry([], &previews).unwrap();
        let mut program = format!("{header}{declarations}\n{registry}\nfn main() {{\n");
        program.push_str(&format!(
            "assert_eq!(PREVIEWS.len(), {});\n",
            expected.len()
        ));
        for (index, (_, _, function)) in expected.iter().enumerate() {
            program.push_str(&format!(
                "assert_eq!(PREVIEWS[{index}].gallery_entry().1, {function:?});\n"
            ));
        }
        program.push_str("}\n");
        fs::write(&library, program).unwrap();
        let binary = root.join(if cfg!(windows) { "smoke.exe" } else { "smoke" });
        let compile = std::process::Command::new(rustc)
            .args(["--edition=2024", "--crate-name", "example_lib"])
            .arg(&library)
            .arg("-o")
            .arg(&binary)
            .output()
            .unwrap();
        assert!(
            compile.status.success(),
            "{}",
            String::from_utf8_lossy(&compile.stderr)
        );
        let run = std::process::Command::new(binary).output().unwrap();
        assert!(
            run.status.success(),
            "{}",
            String::from_utf8_lossy(&run.stderr)
        );
    }
}

#[test]
fn incomplete_invalid_or_cyclic_explicit_paths_fail_the_snapshot() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    put(
        root,
        "src/lib.rs",
        r#"#[path = "missing.rs"] pub mod child;"#,
    );
    assert!(matches!(
        scan(root),
        Err(PreviewDiscoveryError::Read { .. })
    ));
    put(root, "src/lib.rs", r#"#[path = "lib.rs"] pub mod child;"#);
    assert!(matches!(
        scan(root),
        Err(PreviewDiscoveryError::InvalidSource(_))
    ));
    put(root, "src/lib.rs", r#"#[path = 12] pub mod child;"#);
    assert!(matches!(
        scan(root),
        Err(PreviewDiscoveryError::Syntax { .. })
    ));
}

#[test]
fn an_incomplete_or_ambiguous_public_module_is_not_a_successful_snapshot() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    put(root, "src/lib.rs", "pub mod external;");
    assert!(matches!(
        scan(root),
        Err(PreviewDiscoveryError::Read { .. })
    ));
    put(
        root,
        "src/external.rs",
        "incular::widget_preview! { pub fn unsupported(a: u8) { todo!() } }",
    );
    assert!(matches!(
        scan(root),
        Err(PreviewDiscoveryError::Syntax { .. })
    ));
    put(root, "src/external/mod.rs", "");
    assert!(matches!(
        scan(root),
        Err(PreviewDiscoveryError::AmbiguousModule(_))
    ));
}

#[cfg(unix)]
#[test]
fn discovery_does_not_read_a_module_symlink_that_leaves_its_package() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    put(
        root,
        "outside.rs",
        "incular::widget_preview! { pub fn outside() { todo!() } }",
    );
    let package = root.join("package");
    put(&package, "src/lib.rs", "pub mod linked;");
    std::os::unix::fs::symlink(root.join("outside.rs"), package.join("src/linked.rs")).unwrap();
    for declaration in [
        "pub mod linked;",
        r#"#[path = "linked.rs"] pub mod alias;"#,
        r#"#[path = "../../outside.rs"] pub mod escape;"#,
    ] {
        put(&package, "src/lib.rs", declaration);
        assert!(matches!(
            scan(&package),
            Err(PreviewDiscoveryError::InvalidSource(_))
        ));
    }
}

#[cfg(feature = "preview-watch")]
#[tokio::test]
async fn native_events_discover_added_changed_and_removed_previews_at_explicit_paths() {
    use incular_devtools::{
        preview_changes::PreviewChange,
        preview_manifest::PreviewManifest,
        preview_watcher::{PreviewWatchUpdate, PreviewWatcher},
    };
    use std::time::Duration;

    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    put(
        &root,
        "Cargo.toml",
        "[package]\nname='example-package'\nversion='0.1.0'\n[lib]\nname='example_lib'",
    );
    put(
        &root,
        "src/lib.rs",
        r#"#[path = "panels/samples.rs"] pub mod samples;"#,
    );
    put(&root, "src/panels/samples.rs", "pub fn ordinary() {}");
    let manifest = PreviewManifest::new(
        root.join(".widget_preview"),
        "pinned",
        root.join("Cargo.toml"),
    );
    let mut watcher = PreviewWatcher::start(manifest.change_router().unwrap()).unwrap();
    let source = root.join("src/panels/samples.rs");
    assert!(scan(&root).unwrap().is_empty());
    for (content, expected) in [
        (
            "incular::widget_preview! { pub fn new_sample() { todo!() } }",
            Some("build: _i1::new_sample"),
        ),
        (
            "incular::widget_preview! { \"Edited\"; pub fn edited() { todo!() } }",
            Some("name: Some(\"Edited\"), build: _i1::edited"),
        ),
        ("pub fn ordinary() {}", None),
    ] {
        // Save by atomic replacement, as many editors do.
        put(&root, "src/panels/samples.tmp", content);
        fs::rename(root.join("src/panels/samples.tmp"), &source).unwrap();
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                if watcher.next_update().await.unwrap().unwrap()
                    == PreviewWatchUpdate::Change(PreviewChange::Source(source.clone()))
                {
                    break;
                }
            }
        })
        .await
        .expect("edited module did not invalidate the registry");
        let previews = scan(&root).unwrap();
        assert_eq!(previews.len(), usize::from(expected.is_some()));
        let registry = generate_preview_registry([], &previews).unwrap();
        if let Some(expected) = expected {
            assert!(registry.contains(expected), "{registry}");
        }
        if !content.contains("new_sample") {
            assert!(
                !registry.contains("new_sample"),
                "previous preview survived"
            );
        }
    }
}
