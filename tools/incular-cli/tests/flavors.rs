//! App overlays, compiler-only variables, and actual flavor output isolation.

use incular_cli::{
    cli::{Cli, Command as CliCommand},
    config::{AppConfig, Defaults, RawConfig},
    ios::{self, Destination},
    package::windows,
    project::{BuildOptions, Project, Selection},
};
use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

const CONFIG: &str = r#"
[app]
name = "Notes"
id = "com.example.notes"
version = "1.2"
build = 7

[android]
min-sdk = 29
abis = ["arm64-v8a","x86_64"]

[web]
base = "/notes/"

[flavors.staging.app]
name = "Notes Staging"
id = "com.example.notes.staging"
version = "2.1"
build = 11

[flavors.staging.android]
abis = ["x86_64"]

[flavors.staging.web]
base = "/staging/"

[flavors.preview.app]
id = "com.example.notes.preview"
"#;
const SECRET: &str = "SYNTHETIC_DO_NOT_SHIP_8f38";
fn resolve(text: &str, flavor: Option<&str>) -> anyhow::Result<AppConfig> {
    AppConfig::resolve(
        RawConfig::parse_flavor(text, flavor)?,
        Defaults {
            target: "demo",
            version: "0.1.0",
            description: None,
            has_mobile_feature: false,
        },
        true,
    )
}

#[test]
fn overlay_preserves_nested_defaults_and_replaces_arrays() {
    let base = resolve(CONFIG, None).unwrap();
    assert_eq!(
        (&*base.id, &*base.version, base.build),
        ("com.example.notes", "1.2", 7)
    );
    let preview = resolve(CONFIG, Some("preview")).unwrap();
    assert_eq!(
        (&*preview.id, &*preview.version, preview.build),
        ("com.example.notes.preview", "1.2", 7)
    );
    let staging = resolve(CONFIG, Some("staging")).unwrap();
    assert_eq!(
        (
            &*staging.id,
            &*staging.name,
            &*staging.version,
            staging.build
        ),
        ("com.example.notes.staging", "Notes Staging", "2.1", 11)
    );
    assert_eq!(staging.android.min_sdk, 29);
    assert_eq!(staging.android.abis.len(), 1);
    assert_eq!(staging.android.abis[0].name(), "x86_64");
    assert_eq!(staging.web.base.as_deref(), Some("/staging/"));
    let names = std::collections::BTreeSet::new();
    let gradle = incular_cli::android::GradleProject {
        config: &staging,
        name: "demo",
        sources: &[],
        packages: &names,
        dependencies: &names,
        permissions: &names,
        services: const { &std::collections::BTreeSet::new() },
        sdk: Path::new("/sdk"),
        verifier: None,
        signing: None,
        manifest: None,
        resources: None,
        keep_rules: None,
    }
    .files();
    let app = &gradle
        .iter()
        .find(|(path, _)| path == Path::new("app/build.gradle.kts"))
        .unwrap()
        .1;
    assert!(app.contains("applicationId = \"com.example.notes.staging\""));
    assert!(app.contains("versionName = \"2.1\""));
    assert!(app.contains("versionCode = 11"));
    assert!(app.contains("minSdk = 29"));
    let plist = ios::info_plist(&staging, "demo", Destination::Device);
    assert!(plist.contains("com.example.notes.staging"));
    assert!(plist.contains("<string>2.1</string>"));
    assert!(plist.contains("<string>11</string>"));
    let manifest = windows::manifest(&staging, "demo.exe", "x86_64").unwrap();
    assert!(manifest.contains("com.example.notes.staging"));
    assert!(manifest.contains("Version=\"2.1.0.10\""), "{manifest}");
}

#[test]
fn invalid_or_unknown_flavors_do_not_fall_back() {
    for (text, name) in [
        (CONFIG, Some("missing")),
        (CONFIG, Some("../escape")),
        ("[app]\nname=\"demo\"", Some("staging")),
        ("[flavors.CON.app]\nname=\"bad\"", None),
        ("[flavors.con.app]\nname=\"bad\"", None),
        ("[flavors.staging]\napp = false", None),
        ("[flavors.staging.app]\nunknown = 1", None),
        ("[flavors.staging.flavors.elsewhere]\napp = {}", None),
        ("flavors = 42", None),
    ] {
        assert!(resolve(text, name).is_err(), "{text}, {name:?}");
    }
}

#[test]
fn flags_parse_on_app_commands_and_conflict_with_file_only_modes() {
    for command in ["run", "build", "package", "info", "hot-run", "size"] {
        let cli = Cli::from_args([
            "incular",
            command,
            "--flavor",
            "staging",
            "--build-number",
            "42",
            "--env",
            "DEMO_PUBLIC=override",
            "--env-file",
            "local.env",
        ])
        .unwrap();
        let build = match cli.command {
            CliCommand::Run(args) => args.app.which.build,
            CliCommand::Build(args) => args.app.which.build,
            CliCommand::Package(args) => args.which.build,
            CliCommand::Info(args) => args.which.build,
            CliCommand::HotRun(args) => args.which.build,
            CliCommand::Size(args) => args.which.build,
            _ => panic!("wrong command"),
        };
        assert_eq!(build.flavor.as_deref(), Some("staging"));
        assert_eq!(build.build_number, Some(42));
        assert_eq!(build.env, ["DEMO_PUBLIC=override"]);
        assert!(!format!("{build:?}").contains("override"));
    }
    for command in [
        vec![
            "incular", "size", "--file", "existing", "--flavor", "staging",
        ],
        vec!["incular", "clean", "--all", "--flavor", "staging"],
    ] {
        assert!(Cli::from_args(command).is_err());
    }
}

fn fixture() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| fs::write(dir.path().join(name), text).unwrap();
    fs::create_dir(dir.path().join("src")).unwrap();
    write(
        "Cargo.toml",
        "[package]\nname=\"flavor-demo\"\nversion=\"0.1.0\"\nedition=\"2024\"\n[workspace]\n",
    );
    write("Incular.toml", CONFIG);
    write(
        "build.rs",
        r#"
fn main() {
    println!("cargo:rerun-if-env-changed=DEMO_SECRET");
    println!("cargo:rustc-env=SECRET_PRESENT={}", std::env::var_os("DEMO_SECRET").is_some());
}
"#,
    );
    write(
        "src/main.rs",
        r#"
fn main() {
    println!("{} {} {} {} {}", env!("INCULAR_BUILD_NAME"), env!("INCULAR_BUILD_NUMBER"),
        option_env!("DEMO_PUBLIC").unwrap_or("base"), env!("SECRET_PRESENT"),
        std::env::var_os("DEMO_SECRET").is_some());
}
"#,
    );
    // Private explicit fixture input is not stored under shipped directories.
    write(
        "local.env",
        &format!("# build input\r\nDEMO_PUBLIC=file=value#literal\r\nDEMO_SECRET={SECRET}\r\n"),
    );
    dir
}

fn invoke(dir: &Path, args: &[&str], variables: &[(&str, &str)]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_cargo-incular"))
        .args(args)
        .current_dir(dir)
        .env_remove("INCULAR_BUILD_NAME")
        .env_remove("INCULAR_BUILD_NUMBER")
        .env_remove("DEMO_SECRET")
        .env_remove("DEMO_PUBLIC")
        .env_remove("CARGO_BUILD_BUILD_DIR")
        .env("CARGO_TARGET_DIR", dir.join("target"))
        .envs(variables.iter().copied())
        .output()
        .unwrap()
}

fn text(output: &Output) -> String {
    format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

fn success(output: &Output) -> String {
    assert!(output.status.success(), "{}", text(output));
    assert!(!text(output).contains(SECRET), "build secret leaked");
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

#[test]
fn real_builds_isolate_outputs_and_do_not_inject_build_secrets_at_runtime() {
    let dir = fixture();
    let dir = dir.path();
    fs::write(dir.join("base.txt"), "production asset").unwrap();
    fs::write(dir.join("staging.txt"), "staging asset").unwrap();
    fs::write(dir.join("Incular.toml"),format!("{CONFIG}\n[assets]\ninclude=[\"base.txt\"]\n[flavors.staging.assets]\ninclude=[\"staging.txt\"]\n")).unwrap();
    let base = success(&invoke(dir, &["build", "desktop", "--offline"], &[]));
    let base = Path::new(&base);
    assert!(base.is_file());
    assert!(!base.to_string_lossy().contains("incular-flavors"));
    let args = [
        "build",
        "desktop",
        "--offline",
        "--flavor",
        "staging",
        "--env-file",
        "local.env",
        "--env",
        "DEMO_PUBLIC=override",
        "--build-number",
        "42",
    ];
    let built = success(&invoke(dir, &args, &[("INCULAR_BUILD_NUMBER", "31")]));
    let built = Path::new(&built);
    assert!(built.is_file());
    assert!(built.to_string_lossy().contains("incular-flavors"));
    assert_ne!(base, built);
    for (executable, included, excluded) in [
        (base, "base.txt", "staging.txt"),
        (built, "staging.txt", "base.txt"),
    ] {
        let assets = executable.parent().unwrap().join("incular_assets");
        assert!(assets.join(included).is_file());
        assert!(!assets.join(excluded).exists());
        assert!(!assets.join("local.env").exists());
    }
    assert!(
        !fs::read(built)
            .unwrap()
            .windows(SECRET.len())
            .any(|bytes| bytes == SECRET.as_bytes())
    );
    let run = |path: &Path| {
        String::from_utf8_lossy(
            &Command::new(path)
                .env_remove("DEMO_SECRET")
                .output()
                .unwrap()
                .stdout,
        )
        .trim()
        .to_owned()
    };
    assert_eq!(run(base), "1.2 7 base false false");
    assert_eq!(run(built), "2.1 42 override true false");
    let result = success(&invoke(
        dir,
        &[
            "run",
            "desktop",
            "--offline",
            "--flavor",
            "staging",
            "--env-file",
            "local.env",
        ],
        &[
            ("INCULAR_BUILD_NAME", "3.0"),
            ("INCULAR_BUILD_NUMBER", "31"),
        ],
    ));
    assert_eq!(result, "3.0 31 file=value#literal true false");
    let info = success(&invoke(
        dir,
        &[
            "info",
            "--offline",
            "--flavor",
            "staging",
            "--build-number",
            "42",
        ],
        &[("INCULAR_BUILD_NUMBER", "31")],
    ));
    assert!(info.contains("com.example.notes.staging"));
    assert!(info.contains("2.1 build 42"));
    // The build and run of staging do not modify the base binary.
    assert_eq!(run(base), "1.2 7 base false false");
}

#[test]
fn rejects_bad_inputs_and_shipping_env_files_without_revealing_values() {
    let dir = fixture();
    let dir = dir.path();
    let bad = |args: &[&str]| {
        let result = invoke(dir, args, &[]);
        assert!(!result.status.success(), "unexpected success");
        let output = text(&result);
        assert!(!output.contains(SECRET), "secret leaked");
        output
    };
    assert!(bad(&["info", "--offline", "--flavor", "missing"]).contains("unknown flavor"));
    assert!(bad(&["info", "--offline", "--env", SECRET]).contains("KEY=VALUE"));
    let value = format!("DEMO_SECRET={SECRET}");
    assert!(
        bad(&[
            "info",
            "--offline",
            "--env",
            &value,
            "--env",
            "demo_secret=second"
        ])
        .contains("duplicate")
    );
    let reserved = format!("CARGO_TARGET_DIR={SECRET}");
    assert!(
        bad(&["info", "--offline", "--env", &reserved]).contains("reserved build-tool variable")
    );
    fs::write(dir.join("malformed.env"), SECRET).unwrap();
    assert!(bad(&["info", "--offline", "--env-file", "malformed.env"]).contains("KEY=VALUE"));
    fs::write(
        dir.join("duplicate.env"),
        format!("DEMO_SECRET={SECRET}\nDEMO_SECRET=other"),
    )
    .unwrap();
    assert!(bad(&["info", "--offline", "--env-file", "duplicate.env"]).contains("duplicate"));
    fs::create_dir(dir.join("assets")).unwrap();
    fs::copy(dir.join("local.env"), dir.join("assets/local.env")).unwrap();
    assert!(
        bad(&["info", "--offline", "--env-file", "assets/local.env"])
            .contains("outside app assets")
    );
    // Even if the explicitly supplied file is outside assets, an exact
    // duplicate would put the same private contents in the package.
    assert!(bad(&["info", "--offline", "--env-file", "local.env"]).contains("would be shipped"));
    fs::remove_file(dir.join("assets/local.env")).unwrap();
    let too_large = fs::File::create(dir.join("large.env")).unwrap();
    too_large.set_len(1024 * 1024 + 1).unwrap();
    assert!(bad(&["info", "--offline", "--env-file", "large.env"]).contains("at most 1 MiB"));
    fs::write(
        dir.join("Incular.toml"),
        format!("{CONFIG}\n[assets]\ninclude=[\"local.env\"]\n"),
    )
    .unwrap();
    assert!(bad(&["info", "--offline", "--env-file", "local.env"]).contains("would be shipped"));
}

#[cfg(unix)]
#[test]
fn aliases_to_env_file_cannot_be_packaged() {
    use std::os::unix::fs::symlink;
    let dir = fixture();
    let root = dir.path();
    fs::create_dir_all(root.join("platform/web")).unwrap();
    symlink(root.join("local.env"), root.join("platform/web/leak.txt")).unwrap();
    let result = invoke(root, &["info", "--offline", "--env-file", "local.env"], &[]);
    assert!(!result.status.success());
    assert!(text(&result).contains("would be shipped"));
    assert!(!text(&result).contains(SECRET));
    fs::remove_file(root.join("platform/web/leak.txt")).unwrap();
    fs::create_dir(root.join("assets")).unwrap();
    fs::hard_link(root.join("local.env"), root.join("assets/leak.txt")).unwrap();
    let result = invoke(root, &["info", "--offline", "--env-file", "local.env"], &[]);
    assert!(!result.status.success());
    assert!(text(&result).contains("would be shipped"));
    assert!(!text(&result).contains(SECRET));
}

#[test]
fn build_env_debug_is_redacted_and_child_command_has_explicit_variables() {
    let dir = fixture();
    // Exercise the same options through Project::find, not global environment
    // mutation (test workers can resolve different flavors concurrently).
    let selected = Selection {
        app: Some(dir.path().to_owned()),
        build: BuildOptions {
            flavor: Some("staging".into()),
            env: vec![
                format!("DEMO_SECRET={SECRET}"),
                "DEMO_PUBLIC=visible".into(),
            ],
            ..BuildOptions::default()
        },
        cargo_flags: vec!["--offline"],
        ..Selection::default()
    };
    let project = Project::find(&selected).unwrap();
    assert!(!format!("{project:?}").contains(SECRET));
    let command = project.cargo("build");
    assert!(
        command
            .get_envs()
            .any(|(key, value)| key == "DEMO_SECRET" && value.is_some_and(|value| value == SECRET))
    );
    assert!(
        command
            .get_envs()
            .any(|(key, value)| key == "CARGO_TARGET_DIR"
                && value.is_some_and(|value| value == project.target_dir.as_os_str()))
    );
}
