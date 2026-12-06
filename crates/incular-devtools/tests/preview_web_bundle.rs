//! `PreviewWebBundle::prepare`: the locked `wasm-bindgen` version gate and
//! the generated browser entrypoint.

use std::fs;

use incular_devtools::preview_web_bundle::{PreviewWebBundle, PreviewWebBundleError};

fn prepare_with_lock(lock: &str) -> Result<PreviewWebBundle, PreviewWebBundleError> {
    let root = tempfile::tempdir().unwrap();
    let lock_path = root.path().join("Cargo.lock");
    fs::write(&lock_path, lock).unwrap();
    let wasm = root.path().join("compiled.wasm");
    fs::write(&wasm, "mock input").unwrap();
    let missing = root.path().join("missing-wasm-bindgen");
    PreviewWebBundle::prepare(&wasm, &lock_path, None, missing.as_os_str())
}

#[test]
fn version_gate_requires_one_locked_binding_package() {
    let lock = "[[package]]\nname='wasm-bindgen'\nversion='0.2.5'\n";
    // The lock is read before the generator is probed.
    assert!(matches!(
        prepare_with_lock(&format!("{lock}{lock}")),
        Err(PreviewWebBundleError::AmbiguousBindingVersion)
    ));
    assert!(matches!(
        prepare_with_lock("version = 4"),
        Err(PreviewWebBundleError::AmbiguousBindingVersion)
    ));
    assert!(matches!(
        prepare_with_lock(lock),
        Err(PreviewWebBundleError::BindingToolUnavailable { .. })
    ));
}

/// A fake `wasm-bindgen 0.2.5` that logs each probe and generation.
#[cfg(unix)]
fn fake_generator(root: &std::path::Path) -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt;

    let executable = root.join("fake-wasm-bindgen");
    fs::write(
        &executable,
        r#"#!/bin/sh
log="${0%/*}/calls"
if [ "$1" = --version ]; then
    printf 'probe\n' >> "$log"
    printf 'wasm-bindgen 0.2.5\n'
    exit 0
fi
printf 'generate\n' >> "$log"
while [ "$#" -gt 0 ]; do
    if [ "$1" = --out-dir ]; then
        printf 'mock js' > "$2/app.js"
        printf 'mock wasm' > "$2/app_bg.wasm"
        exit 0
    fi
    shift
done
exit 3
"#,
    )
    .unwrap();
    fs::set_permissions(&executable, fs::Permissions::from_mode(0o755)).unwrap();
    executable
}

#[cfg(unix)]
#[test]
fn a_mismatched_lock_stops_before_generation_and_a_match_generates_once() {
    let root = tempfile::tempdir().unwrap();
    let executable = fake_generator(root.path());
    let lock = root.path().join("Cargo.lock");
    let wasm = root.path().join("compiled.wasm");
    fs::write(&wasm, "mock input").unwrap();
    let write_lock = |version| {
        fs::write(
            &lock,
            format!("[[package]]\nname='wasm-bindgen'\nversion='{version}'\n"),
        )
        .unwrap();
    };
    write_lock("0.2.6");
    assert!(matches!(
        PreviewWebBundle::prepare(&wasm, &lock, None, executable.as_os_str()),
        Err(PreviewWebBundleError::BindingVersion { expected, .. }) if expected == "0.2.6"
    ));
    write_lock("0.2.5");
    let bundle = PreviewWebBundle::prepare(&wasm, &lock, None, executable.as_os_str()).unwrap();
    assert_eq!(
        fs::read_to_string(bundle.path().join("app.js")).unwrap(),
        "mock js"
    );
    assert_eq!(
        fs::read_to_string(root.path().join("calls")).unwrap(),
        "probe\nprobe\ngenerate\n"
    );
}

#[cfg(unix)]
#[test]
fn default_entrypoint_is_written_only_when_missing() {
    let root = tempfile::tempdir().unwrap();
    let executable = fake_generator(root.path());
    let lock = root.path().join("Cargo.lock");
    fs::write(&lock, "[[package]]\nname='wasm-bindgen'\nversion='0.2.5'\n").unwrap();
    let wasm = root.path().join("compiled.wasm");
    fs::write(&wasm, "mock input").unwrap();

    let bundle = PreviewWebBundle::prepare(&wasm, &lock, None, executable.as_os_str()).unwrap();
    let html = fs::read_to_string(bundle.path().join("index.html")).unwrap();
    assert!(html.contains("import init from './app.js'"));
    assert!(html.contains("await init()"));

    let custom = root.path().join("web");
    fs::create_dir(&custom).unwrap();
    fs::write(custom.join("index.html"), "custom index").unwrap();
    let bundle =
        PreviewWebBundle::prepare(&wasm, &lock, Some(&custom), executable.as_os_str()).unwrap();
    assert_eq!(
        fs::read_to_string(bundle.path().join("index.html")).unwrap(),
        "custom index"
    );
}
