//! `cargo incular`: create, build, run and test Incular apps on desktop, Android,
//! iOS and the web.
//!
//! ```text
//! cargo incular new my_app          # a counter app with an Incular.toml
//! cargo incular init                # the same in this directory, or an
//!                                   # Incular.toml for the package here
//! cargo incular run                 # desktop, like cargo run
//! cargo incular hot-run             # desktop, patching edits in under dx
//! cargo incular run android         # build, install, launch, show the log
//! cargo incular build ios           # an .app bundle for the simulator
//! cargo incular run web             # serve it here and open the browser
//! cargo incular build web           # a site for any static web server
//! cargo incular test --update        # run the tests, saving changed pictures
//! cargo incular package             # an installer for this system
//! cargo incular size                # what makes the built app big
//! cargo incular info                # the app and config resolved here
//! cargo incular assets              # the files and fonts that ship with it
//! cargo incular devices             # phones, emulators, simulators, browser
//! cargo incular release sign        # the feed that updates installed copies
//! cargo incular add button          # copy components in from the registry
//! cargo incular clean               # delete generated projects and installers
//! cargo incular doctor              # what each platform still needs
//! ```
//!
//! An app is a binary package with an `Incular.toml` beside its
//! `Cargo.toml`. The Gradle project and the iOS bundle are generated under
//! `target/incular/` on every build from that file and the Kotlin shell
//! inside the `incular-android` crate the app depends on, so the native side
//! always matches the Rust side. Unchanged files are not rewritten, which
//! keeps Gradle incremental.
//!
//! This library is the command's implementation, split out so its tests can
//! reach it; it is not an API for other crates. See `system-design/MOBILE.md`
//! §14 and §15 for the design.

pub mod android;
pub mod assets;
pub mod background;
pub mod cli;
pub mod config;
pub mod desktop;
pub mod devices;
pub mod doctor;
pub mod ios;
pub mod links;
pub mod mcp;
mod mobile_devtools;
pub mod new;
pub mod package;
pub mod permissions;
pub mod plist;
pub mod process;
pub mod project;
pub mod registry;
pub mod releases;
pub mod shortcuts;
pub mod size;
pub mod symbols;
pub mod test;
pub mod updates;
pub mod web;

use anyhow::{Result, bail};
use cli::{
    BuildArgs, CleanArgs, Cli, Command, HotPlatform, HotRunArgs, InfoArgs, Platform, RunArgs,
};
use project::Project;
use std::{path::PathBuf, time::Duration};

/// What `run` does once a mobile app has started.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Attach {
    /// Show the app's log until Ctrl-C.
    Logs,
    /// Return at once.
    Detach,
    /// Wait, save a screenshot and the log beside it, then stop the app.
    /// Fails when the app is no longer running.
    Screenshot { path: PathBuf, wait: Duration },
}

impl Attach {
    fn from_args(args: &RunArgs) -> Self {
        match (&args.screenshot, args.no_logs) {
            (Some(path), _) => Self::Screenshot {
                path: path.clone(),
                wait: Duration::from_secs(args.wait),
            },
            (None, true) => Self::Detach,
            (None, false) => Self::Logs,
        }
    }
}

/// Runs a parsed command line.
pub fn run(cli: Cli) -> Result<()> {
    match cli.command {
        Command::New(args) => new::create(&args),
        Command::Init(args) => new::init(&args),
        Command::Build(args) => build(&args),
        Command::Run(args) => run_app(&args),
        Command::Mcp(args) => mcp::serve(&args),
        Command::HotRun(args) => hot_run(&args),
        Command::Test(args) => test::run(&args),
        Command::Package(args) => package::run(&args),
        Command::Release(args) => releases::run(&args),
        Command::Size(args) => size::run(&args),
        Command::Symbolize(args) => symbols::run(&args),
        Command::Add(args) => Ok(registry::add(
            &Project::find(&args.which.selection())?,
            &args,
        )?),
        Command::Api => {
            print!("{}", new::API_MD);
            Ok(())
        }
        Command::Search(args) => Ok(registry::search(&args)?),
        Command::Icons(args) => Ok(registry::icons(&args)?),
        Command::View(args) => Ok(registry::view(&args)?),
        Command::Diff(args) => Ok(registry::diff(
            &Project::find(&args.which.selection())?,
            &args,
        )?),
        Command::Update(args) => Ok(registry::update(
            &Project::find(&args.which.selection())?,
            &args,
        )?),
        Command::Info(args) => info(&args),
        Command::Assets(args) => assets::run(&args),
        Command::Devices => devices::list(),
        Command::Clean(args) => clean(&args),
        Command::Doctor => {
            if doctor::run() {
                Ok(())
            } else {
                bail!("some tools are missing; see the fixes above")
            }
        }
    }
}

fn build(args: &BuildArgs) -> Result<()> {
    if !args.abi.is_empty() && args.platform != Platform::Android {
        bail!("--abi is for Android builds");
    }
    if args.bundle && args.platform != Platform::Android {
        bail!("--bundle is for Android builds");
    }
    if args.device && args.platform != Platform::Ios {
        bail!("--device is for iOS builds; on Android, `run --device <serial>` picks a device");
    }
    let project = Project::find(&args.app.selection())?;
    let profile = args.app.profile();
    let features = args.app.features.as_deref();
    let built = match args.platform {
        Platform::Desktop => desktop::build(&project, profile, features)?,
        Platform::Android => {
            let abis = if args.abi.is_empty() {
                &project.config.android.abis
            } else {
                &args.abi
            };
            let sdk = android::Sdk::find()?;
            let package = if args.bundle {
                android::PackageKind::Bundle
            } else {
                android::PackageKind::Apk
            };
            android::build(&project, &sdk, profile, features, abis, package)?
        }
        Platform::Ios => {
            let destination = if args.device {
                ios::Destination::Device
            } else {
                ios::Destination::Simulator
            };
            ios::build(&project, profile, features, destination)?
        }
        Platform::Web => web::build(&project, profile, features, web::Purpose::Publish)?,
    };
    println!("{}", built.display());
    Ok(())
}

fn run_app(args: &RunArgs) -> Result<()> {
    let mobile = [Platform::Android, Platform::Ios].contains(&args.platform);
    if args.no_logs && !mobile {
        bail!("--no-logs is for Android and iOS");
    }
    if args.platform != Platform::Desktop && !args.args.is_empty() {
        bail!("arguments after -- are for desktop runs");
    }
    if args.serve.is_set() && (args.platform != Platform::Web || args.screenshot.is_some()) {
        bail!("--port and --no-open are for `run web` without --screenshot");
    }
    if args.devtools && args.platform == Platform::Desktop {
        bail!("desktop DevTools uses its app arguments after --");
    }
    if args.devtools && args.app.profile() != project::Profile::Debug {
        bail!("--devtools requires a debug build");
    }
    if args.devtools && args.platform == Platform::Android {
        mobile_devtools::require_local_adb()?;
    }
    if args.devtools && args.platform == Platform::Ios && !cfg!(target_os = "macos") {
        bail!(
            "iOS simulator DevTools requires macOS and Xcode; physical iPhone tunnels are unsupported"
        );
    }
    if args.platform != Platform::Android && (args.device.is_some() || args.abi.is_some()) {
        bail!("--device and --abi are for Android");
    }
    if args.platform == Platform::Desktop
        && let Some(path) = &args.screenshot
    {
        return mcp::desktop_screenshot(
            &args.app,
            &args.args,
            path,
            Duration::from_secs(args.wait),
        );
    }
    let project = Project::find(&args.app.selection())?;
    let profile = args.app.profile();
    let features = args.app.features.as_deref();
    let mobile_features;
    let features = if mobile && args.devtools {
        let mut selected = features.unwrap_or(&project.config.mobile_features).to_vec();
        let feature = project.automation_feature()?;
        if !selected.contains(&feature) {
            selected.push(feature);
        }
        mobile_features = selected;
        Some(mobile_features.as_slice())
    } else {
        features
    };
    match args.platform {
        Platform::Desktop => {
            // The app reads its files in place, and reports a mistake in
            // their list. Here one stops the run.
            assets::collect(&project)?;
            desktop::run(&project, profile, features, &args.args)
        }
        Platform::Android => {
            let sdk = android::Sdk::find()?;
            // Find the device first: there is no point building without
            // one, and only its ABI needs building.
            let device = android::Device::find(&sdk, args.device.as_deref())?;
            let abi = args.abi.unwrap_or(device.abi);
            let apk = android::build(
                &project,
                &sdk,
                profile,
                features,
                &[abi],
                android::PackageKind::Apk,
            )?;
            android::run_with_devtools(
                &project,
                &sdk,
                &device,
                &apk,
                &Attach::from_args(args),
                args.devtools,
            )
        }
        Platform::Ios => {
            let app = ios::build(&project, profile, features, ios::Destination::Simulator)?;
            ios::run_with_devtools(&project, &app, &Attach::from_args(args), args.devtools)
        }
        Platform::Web => match Attach::from_args(args) {
            Attach::Screenshot { path, wait } => {
                web::screenshot(&project, profile, features, &path, wait)
            }
            Attach::Logs | Attach::Detach => {
                web::run(&project, profile, features, &args.serve, args.devtools)
            }
        },
    }
}

fn hot_run(args: &HotRunArgs) -> Result<()> {
    let selection = args.which.selection();
    let features = args.features.as_deref();
    match args.platform {
        HotPlatform::Desktop => {
            if args.serve.is_set() {
                bail!("--port and --no-open are for `hot-run web`");
            }
            let project = Project::find(&selection)?;
            assets::collect(&project)?;
            desktop::hot_run(&project, features, &args.args)
        }
        HotPlatform::Web => {
            if !args.args.is_empty() {
                bail!("arguments after -- are for desktop runs");
            }
            web::hot_run(&selection, features, &args.serve)
        }
    }
}

fn info(args: &InfoArgs) -> Result<()> {
    let project = Project::find(&args.which.selection())?;
    let config = &project.config;
    let source = project.config_file.as_ref().map_or_else(
        || "none; defaults (`cargo incular init` adds one)".to_owned(),
        |file| file.display().to_string(),
    );
    let (kind, target) = match &project.target {
        project::Target::Bin(name) => ("binary", name),
        project::Target::Example(name) => ("example", name),
    };
    let hot_reload = match &project.hot_reload {
        project::HotReload::Always => "always on".to_owned(),
        project::HotReload::Feature(feature) => format!("the `{feature}` feature"),
        project::HotReload::Unavailable => {
            "unavailable (no feature enables incular/hot-reload)".to_owned()
        }
    };
    let abis: Vec<&str> = config.android.abis.iter().map(|abi| abi.name()).collect();
    let schemes = config.links.schemes.iter();
    let links: Vec<String> = schemes
        .map(|scheme| format!("{scheme}:"))
        .chain(config.links.domains.iter().cloned())
        .collect();
    let shortcuts = config.shortcuts.iter();
    let shortcuts: Vec<_> = shortcuts.map(|shortcut| shortcut.title.as_str()).collect();
    let rows = [
        (
            "Package",
            format!("{} ({})", project.package, project.manifest.display()),
        ),
        ("Target", format!("{kind} {target}")),
        ("Incular.toml", source),
        ("Name", config.name.clone()),
        (
            "Id",
            format!("{} (iOS: {})", config.id, config.ios_bundle_id()),
        ),
        (
            "Version",
            format!("{} build {}", config.version, config.build),
        ),
        ("Mobile features", config.mobile_features.join(", ")),
        ("Files", assets::summary(&assets::collect(&project)?)),
        ("Hot reload", hot_reload),
        ("Permissions", list_or_none(&config.permissions.names())),
        ("Links", list_or_none(&links)),
        ("Shortcuts", list_or_none(&shortcuts)),
        ("Background", list_or_none(&config.background.names())),
        (
            "Android",
            format!(
                "min SDK {}, ABIs {}",
                config.android.min_sdk,
                abis.join(", ")
            ),
        ),
        (
            "iOS",
            format!("deployment target {}", config.ios.deployment_target),
        ),
        (
            "Web",
            format!(
                "features {}, base {}",
                project.web_features().join(", "),
                config.web.base.as_deref().unwrap_or("any folder")
            ),
        ),
        (
            "Updates",
            config
                .updates
                .as_ref()
                .map_or_else(|| "none".to_owned(), |updates| updates.url.clone()),
        ),
        ("Generated", project.generated_dir("").display().to_string()),
    ];
    for (label, value) in rows {
        println!("{label:>15}  {value}");
    }
    Ok(())
}

/// `items` with commas, or `none`.
fn list_or_none<T: std::borrow::Borrow<str>>(items: &[T]) -> String {
    if items.is_empty() {
        "none".to_owned()
    } else {
        items.join(", ")
    }
}

fn clean(args: &CleanArgs) -> Result<()> {
    let dir = if args.all {
        let cwd = std::env::current_dir()?;
        project::target_directory(&cwd, &args.which.cargo.flags())?.join("incular")
    } else {
        let project = Project::find(&args.which.selection())?;
        project
            .generated_root()
            .join(process::identifier(project.target.name()))
    };
    if !dir.exists() {
        println!("Nothing to clean: {} doesn't exist", dir.display());
        return Ok(());
    }
    std::fs::remove_dir_all(&dir)
        .map_err(|error| anyhow::anyhow!("cannot delete {}: {error}", dir.display()))?;
    println!("Deleted {}", dir.display());
    Ok(())
}
