//! Command-line parsing and the `cargo incular new` template.

use incular_cli::{
    android,
    cli::{Cli, Command, HotPlatform, InitArgs, NewArgs, Platform, TemplateArgs},
    config::{Abi, AppConfig, Defaults, RawConfig},
    new::{ExistingPackage, NewApp},
    project::Profile,
    test::Pictures,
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
    assert!(args.args.is_empty());
}

#[test]
fn dist_uses_the_workspace_distribution_profile_and_output_directory() {
    let Command::Build(build) = parse(&["build", "--dist"]).unwrap().command else {
        panic!("expected build");
    };
    let Command::Run(run) = parse(&["run", "ios", "--dist"]).unwrap().command else {
        panic!("expected run");
    };
    for profile in [build.app.profile(), run.app.profile()] {
        assert_eq!(profile, Profile::Dist);
        assert_eq!(profile.cargo_args(), ["--profile", "dist"]);
        assert_eq!(profile.dir(), "dist");
    }
    assert!(parse(&["build", "--release", "--dist"]).is_err());
    assert!(parse(&["hot-run", "--dist"]).is_err());
}

#[test]
fn run_passes_arguments_after_dashes_to_the_app() {
    let Command::Run(args) = parse(&["run", "-r", "--locked", "--", "--fps", "60"])
        .unwrap()
        .command
    else {
        panic!("expected run");
    };
    assert_eq!(args.app.profile(), Profile::Release);
    assert_eq!(args.args, ["--fps", "60"]);
    assert_eq!(args.app.selection().cargo_flags, ["--locked"]);
}

#[test]
fn hot_run_and_the_new_commands_parse() {
    let Command::HotRun(args) =
        parse(&["hot-run", "-p", "demo", "--features", "extra", "--", "a b"])
            .unwrap()
            .command
    else {
        panic!("expected hot-run");
    };
    assert_eq!(args.which.package.as_deref(), Some("demo"));
    assert_eq!(args.features.as_deref(), Some(&["extra".to_owned()][..]));
    assert_eq!(args.args, ["a b"]);
    // Hot patching needs a debug build and this computer.
    assert!(parse(&["hot-run", "--release"]).is_err());
    assert!(parse(&["hot-run", "android"]).is_err());
    assert_eq!(args.platform, HotPlatform::Desktop);
    let Command::HotRun(args) = parse(&["hot-run", "web", "--port", "9000"])
        .unwrap()
        .command
    else {
        panic!("expected hot-run");
    };
    assert_eq!(args.platform, HotPlatform::Web);
    assert_eq!(args.serve.port, Some(9000));

    let Command::Init(args) = parse(&["init"]).unwrap().command else {
        panic!("expected init");
    };
    assert_eq!(args.path, PathBuf::from("."));
    let Command::Init(args) = parse(&["init", "app", "--package-name", "demo"])
        .unwrap()
        .command
    else {
        panic!("expected init");
    };
    assert_eq!(args.template.package_name.as_deref(), Some("demo"));

    assert!(matches!(
        parse(&["devices"]).unwrap().command,
        Command::Devices
    ));
    assert!(matches!(
        parse(&["info", "--offline"]).unwrap().command,
        Command::Info(_)
    ));
    let Command::Clean(args) = parse(&["clean", "--all"]).unwrap().command else {
        panic!("expected clean");
    };
    assert!(args.all);
    assert!(parse(&["clean", "--all", "-p", "demo"]).is_err());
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
fn options_of_another_platform_are_refused_before_any_build() {
    for (arguments, message) in [
        (&["run", "--no-logs"][..], "--no-logs"),
        (&["run", "web", "--no-logs"], "--no-logs"),
        (&["run", "web", "--", "x"], "desktop"),
        (&["run", "web", "--device", "x"], "Android"),
        (&["run", "android", "--port", "80"], "run web"),
        (
            &["run", "web", "--no-open", "--screenshot", "a.png"],
            "--no-open",
        ),
        (&["hot-run", "--no-open"], "hot-run web"),
        (&["hot-run", "web", "--", "x"], "desktop"),
        (&["build", "web", "--bundle"], "Android"),
    ] {
        let error = incular_cli::run(parse(arguments).unwrap()).unwrap_err();
        assert!(
            error.to_string().contains(message),
            "{arguments:?}: {error}"
        );
    }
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
        &["run", "--no-watch"],
    ] {
        assert!(parse(arguments).is_err(), "{arguments:?} parsed");
    }
}

#[test]
fn new_app_files_are_valid() {
    let dir = tempfile::tempdir().unwrap();
    let args = NewArgs {
        path: dir.path().join("weather_app"),
        template: TemplateArgs::default(),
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
    assert_eq!(
        manifest["lints"]["clippy"]["disallowed_methods"].as_str(),
        Some("warn")
    );
    let clippy: toml::Table = toml::from_str(text("clippy.toml")).unwrap();
    let rules = clippy["disallowed-methods"].as_array().unwrap();
    for method in [
        "std::time::Instant::now",
        "std::thread::sleep",
        "std::thread::spawn",
    ] {
        let rule = rules
            .iter()
            .find(|r| r["path"].as_str() == Some(method))
            .unwrap();
        assert!(!rule["reason"].as_str().unwrap().is_empty());
    }
    assert!(
        !rules
            .iter()
            .any(|r| r["path"].as_str() == Some("incular::time::now"))
    );

    let incular = &manifest["dependencies"]["incular"];
    assert_eq!(incular["version"].as_str(), Some(env!("CARGO_PKG_VERSION")));
    assert_eq!(incular["default-features"].as_bool(), Some(false));
    for feature in ["desktop", "mobile", "web", "hot-reload"] {
        assert!(manifest["features"].get(feature).is_some(), "{feature}");
    }
    let dist = &manifest["profile"]["dist"];
    assert_eq!(dist["inherits"].as_str(), Some("release"));
    assert_eq!(dist["opt-level"].as_str(), Some("s"));
    assert_eq!(dist["lto"].as_str(), Some("fat"));
    assert_eq!(dist["strip"].as_str(), Some("symbols"));

    let defaults = Defaults {
        target: "weather_app",
        version: "0.1.0",
        description: None,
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

/// Cargo resolves every feature a manifest names, also those only tests use.
#[test]
fn a_new_app_asks_only_for_features_that_are_published() {
    let app = NewApp::with_package("demo".to_owned(), &TemplateArgs::default()).unwrap();
    let files = app.files().unwrap();
    let (_, manifest) = files
        .iter()
        .find(|(name, _)| *name == "Cargo.toml")
        .unwrap();
    let manifest: toml::Table = toml::from_str(manifest).unwrap();
    let has_testing = env!("CARGO_PKG_VERSION") != "0.1.6";
    assert_eq!(manifest.contains_key("dev-dependencies"), has_testing);
}

#[test]
fn agents_guide_names_real_commands() {
    let app = NewApp::with_package("demo".to_owned(), &TemplateArgs::default()).unwrap();
    let files = app.files().unwrap();
    let (_, guide) = files.iter().find(|(name, _)| *name == "AGENTS.md").unwrap();
    // Agents read it in every session.
    assert!(guide.len() < 4096, "{} bytes", guide.len());
    let commands: Vec<Vec<&str>> = guide
        .lines()
        .filter(|line| line.starts_with("cargo incular "))
        .map(|line| {
            let command = line.split('#').next().unwrap_or_default();
            command.split_whitespace().skip(2).collect()
        })
        .collect();
    assert!(!commands.is_empty());
    for command in commands {
        assert!(parse(&command).is_ok(), "{command:?} does not parse");
    }
}

#[test]
fn a_checkout_is_named_by_a_path_cargo_takes() {
    let checkout = tempfile::tempdir().unwrap();
    let template = TemplateArgs {
        incular_path: Some(checkout.path().to_owned()),
        ..TemplateArgs::default()
    };
    let app = NewApp::with_package("demo".to_owned(), &template).unwrap();
    let (_, manifest) = &app.files().unwrap()[0];
    let manifest: toml::Table = toml::from_str(manifest).unwrap();
    let path = manifest["dependencies"]["incular"]["path"]
        .as_str()
        .unwrap();
    assert!(std::path::Path::new(path).is_absolute(), "{path}");
    // What `canonicalize` puts before every path on Windows.
    assert!(!path.starts_with("//?/"), "{path}");

    let missing = TemplateArgs {
        incular_path: Some(checkout.path().join("missing")),
        ..TemplateArgs::default()
    };
    NewApp::with_package("demo".to_owned(), &missing).unwrap_err();
}

#[test]
fn new_rejects_bad_names_and_ids() {
    let args = |path: &str, id: Option<&str>| NewArgs {
        path: PathBuf::from(path),
        template: TemplateArgs {
            id: id.map(str::to_owned),
            ..TemplateArgs::default()
        },
    };
    assert!(NewApp::from_args(&args("9lives", None)).is_err());
    assert!(NewApp::from_args(&args("my app", None)).is_err());
    assert!(NewApp::from_args(&args("ok", Some("single"))).is_err());
    assert!(NewApp::from_args(&args("ok", Some("com.example.ok"))).is_ok());
    let renamed = NewArgs {
        path: PathBuf::from("my app"),
        template: TemplateArgs {
            package_name: Some("my_app".to_owned()),
            ..TemplateArgs::default()
        },
    };
    assert_eq!(NewApp::from_args(&renamed).unwrap().package, "my_app");
}

fn init(dir: &std::path::Path) -> anyhow::Result<()> {
    incular_cli::new::init(&InitArgs {
        path: dir.to_path_buf(),
        template: TemplateArgs::default(),
    })
}

#[test]
fn init_creates_an_app_around_the_files_there() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("notes");
    std::fs::create_dir_all(app.join("src")).unwrap();
    std::fs::write(app.join("src/main.rs"), "fn main() {}\n").unwrap();
    std::fs::write(app.join(".gitignore"), "*.log").unwrap();
    std::fs::write(app.join("AGENTS.md"), "Ours.\n").unwrap();
    init(&app).unwrap();

    let manifest: toml::Table =
        toml::from_str(&std::fs::read_to_string(app.join("Cargo.toml")).unwrap()).unwrap();
    assert_eq!(manifest["package"]["name"].as_str(), Some("notes"));
    assert!(
        std::fs::read_to_string(app.join("Incular.toml"))
            .unwrap()
            .contains("com.example.notes")
    );
    assert_eq!(
        std::fs::read_to_string(app.join("src/main.rs")).unwrap(),
        "fn main() {}\n"
    );
    assert_eq!(
        std::fs::read_to_string(app.join(".gitignore")).unwrap(),
        "*.log\n/target\n*.key\n"
    );
    assert_eq!(
        std::fs::read_to_string(app.join("AGENTS.md")).unwrap(),
        "Ours.\n"
    );
    assert!(app.join("clippy.toml").is_file());
    // A second init would overwrite the config.
    assert!(init(&app).unwrap_err().to_string().contains("already has"));
}

#[test]
fn init_preserves_both_existing_clippy_config_spellings() {
    for filename in ["clippy.toml", ".clippy.toml"] {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("notes");
        std::fs::create_dir_all(&app).unwrap();
        let existing = "# User-specific lints\ndisallowed-methods = []\n";
        std::fs::write(app.join(filename), existing).unwrap();
        init(&app).unwrap();
        assert_eq!(
            std::fs::read_to_string(app.join(filename)).unwrap(),
            existing
        );
        if filename == ".clippy.toml" {
            assert!(!app.join("clippy.toml").exists());
        }
    }
}

#[test]
fn init_adds_only_the_config_to_an_existing_package() {
    let dir = tempfile::tempdir().unwrap();
    let manifest = "[package]\nname = \"shop\"\nversion = \"0.2.0\"\n";
    std::fs::write(dir.path().join("Cargo.toml"), manifest).unwrap();
    init(dir.path()).unwrap();
    assert!(!dir.path().join("clippy.toml").exists());
    assert_eq!(
        std::fs::read_to_string(dir.path().join("Cargo.toml")).unwrap(),
        manifest
    );
    let config =
        RawConfig::parse(&std::fs::read_to_string(dir.path().join("Incular.toml")).unwrap())
            .unwrap();
    let defaults = Defaults {
        target: "shop",
        version: "0.2.0",
        description: None,
        has_mobile_feature: false,
    };
    let config = AppConfig::resolve(config, defaults, true).unwrap();
    assert_eq!(
        (config.name.as_str(), config.id.as_str()),
        ("Shop", "com.example.shop")
    );

    let workspace = tempfile::tempdir().unwrap();
    std::fs::write(
        workspace.path().join("Cargo.toml"),
        "[workspace]\nmembers = []\n",
    )
    .unwrap();
    assert!(format!("{:#}", init(workspace.path()).unwrap_err()).contains("no [package]"));
}

#[test]
fn init_lists_what_an_existing_manifest_lacks() {
    let bare = ExistingPackage::parse("[package]\nname = \"a\"\n").unwrap();
    let missing = bare.missing().join("\n");
    for line in [
        "[dependencies]",
        "incular = {",
        "mobile = [\"incular/mobile\"]",
        "web = [\"incular/web\"]",
        "hot-reload",
    ] {
        assert!(missing.contains(line), "{line} in {missing}");
    }
    let ready = ExistingPackage::parse(
        "[package]\nname = \"a\"\n[dependencies]\nui = { package = \"incular\", version = \"0.1\" }\n\
         [features]\ndefault = []\ndesktop = []\nmobile = []\nweb = []\nhot-reload = []\n",
    )
    .unwrap();
    assert!(ready.missing().is_empty(), "{:?}", ready.missing());
}

#[test]
fn adb_devices_are_listed_with_their_states() {
    let listing = "List of devices attached\nemulator-5554\tdevice\nR58M\toffline\n\n";
    assert_eq!(
        android::devices(listing),
        [("emulator-5554", "device"), ("R58M", "offline")]
    );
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

#[test]
fn add_needs_a_component_and_update_does_not() {
    assert!(parse(&["add"]).is_err());
    let Command::Add(add) = parse(&["add", "button", "dialog", "-p", "demo"])
        .unwrap()
        .command
    else {
        panic!("expected add");
    };
    assert_eq!(add.items, ["button", "dialog"]);
    assert!(!add.overwrite);
    let Command::Update(update) = parse(&["update", "--registry", "../registry"])
        .unwrap()
        .command
    else {
        panic!("expected update");
    };
    assert!(update.items.is_empty());
    assert_eq!(update.registry.registry.as_deref(), Some("../registry"));
}

#[test]
fn test_takes_a_filter_and_arguments_for_the_tests() {
    let Command::Test(args) = parse(&["test", "card", "-u", "-p", "shop", "--", "--nocapture"])
        .unwrap()
        .command
    else {
        panic!("expected test");
    };
    assert_eq!(args.filter.as_deref(), Some("card"));
    assert!(args.update);
    assert_eq!(args.package.as_deref(), Some("shop"));
    assert_eq!(args.args, ["--nocapture"]);
}

#[test]
fn test_lists_the_pictures_to_look_at() {
    let directory = tempfile::tempdir().unwrap();
    let path = |name: &str| directory.path().join(name).display().to_string();
    for name in ["same.png", "card.png", "new.png", "old.png"] {
        std::fs::write(path(name), []).unwrap();
    }
    let log = format!(
        "matched\t{}\t\nfailed\t{}\t{}\nmatched\t{}\t\nadded\t{}\t\n",
        path("same.png"),
        path("card.png"),
        path("card.diff.png"),
        path("card.png"),
        path("new.png"),
    );
    let mut pictures = Pictures::parse(&log);
    std::fs::create_dir(directory.path().join("gone")).unwrap();
    std::fs::write(directory.path().join("gone/card.png"), []).unwrap();
    pictures.find_unused(directory.path()).unwrap();
    // Paths read as they do on the system.
    assert_eq!(
        pictures.summary(directory.path()).replace('\\', "/"),
        "\nchanged  card.png\n         see card.diff.png\nadded    new.png\nunused   gone/card.png\nunused   old.png\n\
         1 of 3 pictures matched; 1 saved\nAccept the changes with `cargo incular test --update`\n"
    );
    // Also when the last test with a picture is gone.
    let mut none = Pictures::parse("");
    assert_eq!(none.summary(directory.path()), "");
    none.find_unused(&directory.path().join("gone")).unwrap();
    assert!(none.summary(directory.path()).contains("unused   gone"));
}

#[test]
fn mobile_debug_devtools_flags_are_additive_and_conflict_with_screenshot() {
    for platform in ["android", "ios", "web"] {
        let Command::Run(args) = parse(&["run", platform, "--devtools"]).unwrap().command else {
            panic!("expected run");
        };
        assert!(args.devtools);
        assert_eq!(args.app.profile(), Profile::Debug);
        assert!(parse(&["run", platform, "--devtools", "--screenshot", "capture.png"]).is_err());
    }
}
