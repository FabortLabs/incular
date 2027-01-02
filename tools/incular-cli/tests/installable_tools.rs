//! Local fixture tools exercise the actual Cargo install/launch boundary
//! without compiling a heavyweight UI or contacting a package registry.

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

fn write(root: &Path, name: &str, contents: &str) {
    let path = root.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, contents).unwrap();
}

fn cargo_lock(root: &Path) {
    let output = Command::new("cargo")
        .args(["generate-lockfile", "--offline"])
        .current_dir(root)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn sdk(root: &Path, version: &str) {
    write(
        root,
        "crates/incular/Cargo.toml",
        &format!("[package]\nname='incular'\nversion='{version}'\nedition='2024'\n[workspace]\n"),
    );
    write(root, "crates/incular/src/lib.rs", "pub fn widget() {}");
    for (path, package, bin) in [
        (
            "tools/incular-devtools",
            "incular-devtools-ui",
            "incular-devtools",
        ),
        (
            "crates/incular-devtools",
            "incular-devtools",
            "incular-preview",
        ),
    ] {
        let tool = root.join(path);
        write(
            &tool,
            "Cargo.toml",
            &format!(
                "[package]\nname='{package}'\nversion='{version}'\nedition='2024'\n[workspace]\n[[bin]]\nname='{bin}'\npath='src/main.rs'\n[features]\npreview-discovery=[]\npreview-watch=[]\n"
            ),
        );
        write(
            &tool,
            "src/main.rs",
            &format!(
                r#"
fn main() {{
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args == ["--version"] {{ println!("{bin} {{}}",env!("CARGO_PKG_VERSION")); return; }}
    println!("LAUNCH {{}} {{}}",env!("CARGO_PKG_VERSION"),std::env::current_dir().unwrap().display());
    for arg in args {{ println!("ARG {{arg}}"); }}
    println!("WATCH {{}}",cfg!(feature="preview-watch"));
}}
"#
            ),
        );
        cargo_lock(&tool);
    }
}

fn app(root: &Path, name: &str, dependencies: &str) {
    write(
        root,
        "Cargo.toml",
        &format!(
            "[package]\nname='{name}'\nversion='0.0.1'\nedition='2024'\n[dependencies]\n{dependencies}\n"
        ),
    );
    // A library with widget preview factories can be selected without a bin.
    write(root, "src/lib.rs", "pub fn gallery() {}");
}

fn fixture() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    sdk(&root.join("sdk-a"), "0.1.6");
    sdk(&root.join("sdk-b"), "0.2.0");
    write(
        root,
        "apps/Cargo.toml",
        "[workspace]\nmembers=['one','two','ambiguous','plain']\nresolver='3'\n",
    );
    let dep = |alias: &str, path: &str| {
        format!("{alias} = {{ package = 'incular', path = '../../{path}/crates/incular' }}")
    };
    app(&root.join("apps/one"), "one", &dep("ui", "sdk-a"));
    app(&root.join("apps/two"), "two", &dep("ui", "sdk-b"));
    app(
        &root.join("apps/ambiguous"),
        "ambiguous",
        &format!("{}\n{}", dep("first", "sdk-a"), dep("second", "sdk-b")),
    );
    app(&root.join("apps/plain"), "plain", "");
    cargo_lock(&root.join("apps"));
    dir
}

fn invoke(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_cargo-incular"))
        .args(args)
        .current_dir(root.join("apps"))
        .env("CARGO_TARGET_DIR", root.join("target"))
        .env_remove("CARGO_BUILD_BUILD_DIR")
        .env("CARGO_BUILD_JOBS", "1")
        .output()
        .unwrap()
}

fn text(out: &Output) -> String {
    format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

fn success(out: Output) -> String {
    assert!(out.status.success(), "{}", text(&out));
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

fn rejected(out: Output) -> String {
    assert!(!out.status.success(), "{}", text(&out));
    let text = text(&out);
    assert!(
        !text.contains("LAUNCH"),
        "invalid tool was actually launched"
    );
    text
}

#[test]
fn installation_is_explicit_local_and_exactly_matched_to_the_selected_dependency() {
    let fixture = fixture();
    let root = fixture.path();
    let lock = fs::read(root.join("apps/Cargo.lock")).unwrap();
    let missing = rejected(invoke(root, &["devtools", "-p", "one", "--offline"]));
    assert!(
        missing.contains("incular-devtools 0.1.6 is not installed"),
        "{missing}"
    );
    assert!(!root.join("target/incular-tools").exists());

    let one = PathBuf::from(success(invoke(
        root,
        &["devtools", "-p", "one", "--install", "--offline"],
    )));
    assert!(one.is_file());
    assert!(one.starts_with(root.join("target/incular-tools/0.1.6")));
    let two = PathBuf::from(success(invoke(
        root,
        &["devtools", "-p", "two", "--install", "--offline"],
    )));
    assert!(two.is_file());
    assert!(two.starts_with(root.join("target/incular-tools/0.2.0")));
    assert_ne!(one, two);
    let result = success(invoke(
        root,
        &["devtools", "-p", "one", "--target-pid", "42", "--offline"],
    ));
    assert!(result.starts_with("LAUNCH 0.1.6"));
    assert!(result.contains("ARG --target-pid\nARG 42"));
    assert!(result.contains("apps/one") || result.contains("apps\\one"));
    let result = success(invoke(root, &["devtools", "--app", "two", "--offline"]));
    assert!(result.starts_with("LAUNCH 0.2.0"));
    // A same-named executable from another installed version cannot start.
    fs::copy(&two, &one).unwrap();
    assert!(
        rejected(invoke(root, &["devtools", "-p", "one", "--offline"]))
            .contains("does not match incular-devtools 0.1.6")
    );
    assert_eq!(fs::read(root.join("apps/Cargo.lock")).unwrap(), lock);
}

#[test]
fn preview_install_and_launch_preserve_controls_and_local_sdk_host_manifest() {
    let fixture = fixture();
    let root = fixture.path();
    let preview = PathBuf::from(success(invoke(
        root,
        &["preview", "-p", "one", "--install", "--offline"],
    )));
    assert!(preview.is_file());
    assert!(preview.starts_with(root.join("target/incular-tools/0.1.6")));
    let result = success(invoke(
        root,
        &[
            "preview",
            "-p",
            "one",
            "--web-server",
            "--machine",
            "--watch",
            "--locked",
            "--offline",
            "--preference-file",
            "prefs.json",
            "--target-dir",
            "preview cache",
        ],
    ));
    assert!(result.starts_with("LAUNCH 0.1.6"));
    for argument in [
        "start",
        "--web-server",
        "--machine",
        "--watch",
        "--locked",
        "--preference-file",
        "--target-dir",
        "--host-manifest",
    ] {
        assert!(
            result.lines().any(|line| line == format!("ARG {argument}")),
            "{result}"
        );
    }
    assert!(result.lines().any(|line| line == "WATCH true"), "{result}");
    assert!(!result.lines().any(|line| line == "ARG --online"));
    // The generated host uses the exact SDK's path and version, not merely
    // the invoking CLI version or an arbitrary registry dependency.
    let manifest = preview
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("preview-host.toml");
    let value: toml::Value = toml::from_str(&fs::read_to_string(manifest).unwrap()).unwrap();
    let incular = &value["dependencies"]["incular"];
    assert_eq!(incular["version"].as_str(), Some("=0.1.6"));
    let path = PathBuf::from(incular["path"].as_str().unwrap());
    assert_eq!(
        path,
        fs::canonicalize(root.join("sdk-a/crates/incular")).unwrap()
    );
    assert_eq!(incular["default-features"].as_bool(), Some(false));
}

#[test]
fn bad_source_or_ambiguous_dependency_fails_instead_of_guessing_a_version() {
    let fixture = fixture();
    let root = fixture.path();
    assert!(
        rejected(invoke(root, &["devtools", "-p", "ambiguous", "--offline"]))
            .contains("more than one incular")
    );
    assert!(
        rejected(invoke(root, &["preview", "-p", "plain", "--offline"]))
            .contains("resolved normal incular dependency")
    );
    let tool = root.join("sdk-a/tools/incular-devtools/Cargo.toml");
    let wrong = fs::read_to_string(&tool).unwrap().replace("0.1.6", "0.9.9");
    fs::write(tool, wrong).unwrap();
    assert!(
        rejected(invoke(
            root,
            &["devtools", "-p", "one", "--install", "--offline"]
        ))
        .contains("does not match incular-devtools-ui 0.1.6")
    );
    assert!(!root.join("target/incular-tools").exists());
}

#[test]
fn command_flags_do_not_accept_inapplicable_app_build_environment() {
    use incular_cli::cli::Cli;
    for bad in [
        vec!["incular", "devtools", "--target-pid", "0"],
        vec!["incular", "devtools", "--install", "--target-pid", "42"],
        vec!["incular", "preview", "--offline", "--online"],
        vec!["incular", "preview", "--watch", "--no-watch"],
        vec!["incular", "preview", "--preference-file", "prefs.json"],
        vec!["incular", "preview", "--install", "--web-server"],
        vec!["incular", "preview", "--env-file", "private.env"],
        vec!["incular", "devtools", "--flavor", "staging"],
    ] {
        assert!(Cli::from_args(bad).is_err());
    }
}

#[cfg(unix)]
#[test]
fn installation_never_redirects_to_an_unrelated_root_and_launch_refuses_links() {
    use std::os::unix::fs::symlink;
    let fixture = fixture();
    let root = fixture.path();
    let outside = root.join("unrelated");
    fs::create_dir(&outside).unwrap();
    fs::create_dir(root.join("target")).unwrap();
    symlink(&outside, root.join("target/incular-tools")).unwrap();
    assert!(
        rejected(invoke(
            root,
            &["devtools", "-p", "one", "--install", "--offline"]
        ))
        .contains("real directories")
    );
    assert_eq!(fs::read_dir(&outside).unwrap().count(), 0);
    fs::remove_file(root.join("target/incular-tools")).unwrap();
    let installed = PathBuf::from(success(invoke(
        root,
        &["devtools", "-p", "one", "--install", "--offline"],
    )));
    let alternate = outside.join("binary");
    fs::rename(&installed, &alternate).unwrap();
    symlink(&alternate, &installed).unwrap();
    assert!(
        rejected(invoke(root, &["devtools", "-p", "one", "--offline"])).contains("regular file")
    );
    assert!(
        rejected(invoke(
            root,
            &["devtools", "-p", "one", "--install", "--offline"]
        ))
        .contains("regular files")
    );
    assert!(alternate.is_file());
    let preview = PathBuf::from(success(invoke(
        root,
        &["preview", "-p", "one", "--install", "--offline"],
    )));
    let manifest = preview
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("preview-host.toml");
    let sentinel = outside.join("untouched.toml");
    fs::write(&sentinel, "keep me").unwrap();
    symlink(&sentinel, &manifest).unwrap();
    assert!(
        rejected(invoke(
            root,
            &["preview", "-p", "one", "--web-server", "--offline"]
        ))
        .contains("regular file")
    );
    assert_eq!(fs::read_to_string(sentinel).unwrap(), "keep me");
}
