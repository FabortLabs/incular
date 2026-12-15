//! Command-line parsing and the `cargo incular new` template.

use cargo_incular::{
    android,
    cli::{Cli, Command, NewArgs, Platform},
    config::{Abi, AppConfig, Defaults, RawConfig},
    new::NewApp,
    project::Profile,
};
use std::path::PathBuf;

fn parse(arguments: &[&str]) -> Result<Cli, clap::Error> {
    Cli::from_args(std::iter::once("cargo-incular").chain(arguments.iter().copied()))
}

#[test]
fn cargo_subcommand_name_is_skipped() {
    let direct = parse(&["build", "android", "--abi", "x86_64"]).unwrap();
    let through_cargo = parse(&["incular", "build", "android", "--abi", "x86_64"]).unwrap();
    for cli in [direct, through_cargo] {
        let Command::Build(args) = cli.command else {
            panic!("expected build");
        };
        assert_eq!(args.platform, Platform::Android);
        assert_eq!(args.abi, [Abi::X86_64]);
    }
}

#[test]
fn run_defaults_to_desktop_debug() {
    let Command::Run(args) = parse(&["run"]).unwrap().command else {
        panic!("expected run");
    };
    assert_eq!(args.platform, Platform::Desktop);
    assert_eq!(args.app.profile(), Profile::Debug);
    assert!(!args.no_watch);
}

#[test]
fn run_options_parse() {
    let Command::Run(args) = parse(&[
        "run",
        "ios",
        "-p",
        "incular",
        "--example",
        "counter",
        "--features",
        "mobile,controls",
        "--release",
        "--screenshot",
        "shot.png",
        "--wait",
        "3",
    ])
    .unwrap()
    .command
    else {
        panic!("expected run");
    };
    assert_eq!(args.platform, Platform::Ios);
    assert_eq!(args.app.profile(), Profile::Release);
    assert_eq!(
        args.app.features.as_deref(),
        Some(&["mobile".to_owned(), "controls".to_owned()][..])
    );
    assert_eq!(args.screenshot, Some(PathBuf::from("shot.png")));
    assert_eq!(args.wait, 3);
}

#[test]
fn conflicting_options_are_rejected() {
    for arguments in [
        &["run", "--bin", "a", "--example", "b"][..],
        &["run", "--app", "x", "-p", "y"],
        &["run", "android", "--no-logs", "--screenshot", "a.png"],
        &["run", "--wait", "3"],
        &["build", "--abi", "mips"],
        &["run", "windows"],
    ] {
        assert!(parse(arguments).is_err(), "{arguments:?} parsed");
    }
}

#[test]
fn new_app_files_are_valid() {
    let dir = tempfile::tempdir().unwrap();
    let args = NewArgs {
        path: dir.path().join("weather_app"),
        name: None,
        id: None,
        incular_path: None,
    };
    let app = NewApp::from_args(&args).unwrap();
    assert_eq!(app.name, "Weather App");
    assert_eq!(app.id, "com.example.weather_app");
    let files = app.files().unwrap();
    let text = |path: &str| {
        files
            .iter()
            .find(|(name, _)| *name == path)
            .unwrap_or_else(|| panic!("no {path}"))
            .1
            .as_str()
    };

    let manifest: toml::Table = toml::from_str(text("Cargo.toml")).unwrap();
    assert_eq!(manifest["package"]["name"].as_str(), Some("weather_app"));
    let incular = &manifest["dependencies"]["incular"];
    assert_eq!(incular["version"].as_str(), Some(env!("CARGO_PKG_VERSION")));
    assert_eq!(incular["default-features"].as_bool(), Some(false));
    for feature in ["desktop", "mobile", "hot-reload"] {
        assert!(manifest["features"].get(feature).is_some(), "{feature}");
    }

    let defaults = Defaults {
        target: "weather_app",
        version: "0.1.0",
        has_mobile_feature: true,
    };
    let config = AppConfig::resolve(
        RawConfig::parse(text("Incular.toml")).unwrap(),
        defaults,
        true,
    )
    .unwrap();
    assert_eq!(config.name, "Weather App");
    assert_eq!(config.id, "com.example.weather_app");
    assert!(text("src/main.rs").contains("incular::run"));
}

#[test]
fn new_rejects_bad_names_and_ids() {
    let args = |path: &str, id: Option<&str>| NewArgs {
        path: PathBuf::from(path),
        name: None,
        id: id.map(str::to_owned),
        incular_path: None,
    };
    assert!(NewApp::from_args(&args("9lives", None)).is_err());
    assert!(NewApp::from_args(&args("my app", None)).is_err());
    assert!(NewApp::from_args(&args("ok", Some("single"))).is_err());
    assert!(NewApp::from_args(&args("ok", Some("com.example.ok"))).is_ok());
}

#[test]
fn device_is_picked_from_adb_devices() {
    let listing = "* daemon started successfully\nList of devices attached\n\
                   emulator-5554\tdevice\nR58M\tunauthorized\n\n";
    assert_eq!(
        android::pick_device(listing, Some("emulator-5554")).unwrap(),
        "emulator-5554"
    );
    let unauthorized = android::pick_device(listing, Some("R58M")).unwrap_err();
    assert!(unauthorized.to_string().contains("unauthorized"));
    assert!(android::pick_device(listing, Some("nope")).is_err());
    let several = android::pick_device(listing, None).unwrap_err();
    assert!(several.to_string().contains("--device"));
    assert!(
        android::pick_device("List of devices attached\n\n", None)
            .unwrap_err()
            .to_string()
            .contains("no Android device")
    );
    assert_eq!(
        android::pick_device("List of devices attached\nabc\tdevice\n", None).unwrap(),
        "abc"
    );
}
