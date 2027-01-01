//! The version in `Incular.toml` reaches the packages and the app's own code.

use incular_cli::config::{AppConfig, Defaults, RawConfig};
use std::{fs, path::Path, process::Command};

const FILE: &str = "[app]\nid = \"com.example.demo\"\nversion = \"1.2\"\nbuild = 7\n";

fn resolve(text: &str, name: Option<&str>, number: Option<&str>) -> anyhow::Result<AppConfig> {
    let raw = RawConfig::parse(text)?.with_build_variables(|variable| {
        let value = match variable {
            "INCULAR_BUILD_NAME" => name,
            "INCULAR_BUILD_NUMBER" => number,
            other => panic!("unexpected variable {other}"),
        };
        value.map(str::to_owned)
    })?;
    let defaults = Defaults {
        target: "demo",
        description: None,
        version: "0.3.0",
        has_mobile_feature: false,
    };
    AppConfig::resolve(raw, defaults, true)
}

#[track_caller]
fn assert_version(config: &AppConfig, version: &str, build: u32) {
    assert_eq!((config.version.as_str(), config.build), (version, build));
    assert_eq!(
        config.build_variables(),
        [
            ("INCULAR_BUILD_NAME", version.to_owned()),
            ("INCULAR_BUILD_NUMBER", build.to_string()),
        ]
    );
}

#[test]
fn the_code_is_told_the_version_the_packages_get() {
    assert_version(&resolve(FILE, None, None).unwrap(), "1.2", 7);
    let gaps = "[app]\nid = \"com.example.demo\"\n";
    assert_version(&resolve(gaps, None, None).unwrap(), "0.3.0", 1);
}

#[test]
fn variables_that_are_set_already_reach_the_packages_too() {
    assert_version(&resolve(FILE, Some("2.0.1"), None).unwrap(), "2.0.1", 7);
    assert_version(&resolve(FILE, None, Some("41")).unwrap(), "1.2", 41);
    // CI sets a variable that has no value to "".
    assert_version(&resolve(FILE, Some(""), Some("")).unwrap(), "1.2", 7);
}

#[test]
fn a_variable_no_package_accepts_is_named() {
    for (name, number, expected) in [
        (Some("2.0-beta"), None, "INCULAR_BUILD_NAME"),
        (None, Some("7a"), "INCULAR_BUILD_NUMBER"),
        (None, Some("0"), "app.build is 0"),
    ] {
        let error = resolve(FILE, name, number).expect_err("the variable should be rejected");
        assert!(format!("{error:#}").contains(expected), "{error:#}");
    }
}

/// What a desktop app that prints its version says under `cargo incular run`.
fn run(app: &Path, variables: &[(&str, &str)]) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_cargo-incular"))
        .arg("run")
        .current_dir(app)
        .env_remove("INCULAR_BUILD_NAME")
        .env_remove("INCULAR_BUILD_NUMBER")
        .envs(variables.iter().copied())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

#[test]
fn a_running_app_reports_the_configured_version() {
    let app = tempfile::tempdir().unwrap();
    let write = |path: &str, text: &str| fs::write(app.path().join(path), text).unwrap();
    fs::create_dir(app.path().join("src")).unwrap();
    write(
        "Cargo.toml",
        "[package]\nname = \"version-demo\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[workspace]\n",
    );
    write("Incular.toml", FILE);
    // What `app_build_version!` expands to, without the framework.
    write(
        "src/main.rs",
        "fn main() {\n    println!(\"{:?} {:?}\", option_env!(\"INCULAR_BUILD_NAME\"), \
         option_env!(\"INCULAR_BUILD_NUMBER\"));\n}\n",
    );

    assert_eq!(run(app.path(), &[]), "Some(\"1.2\") Some(\"7\")");
    // The same target directory: a new number compiles the app again.
    assert_eq!(
        run(app.path(), &[("INCULAR_BUILD_NUMBER", "8")]),
        "Some(\"1.2\") Some(\"8\")"
    );
}
