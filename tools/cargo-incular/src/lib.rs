//! `cargo incular`: create, build and run Incular apps on desktop, Android
//! and iOS.
//!
//! ```text
//! cargo incular new my_app          # a counter app with an Incular.toml
//! cargo incular run                 # desktop; debug builds hot reload under dx
//! cargo incular run android         # build, install, launch, show the log
//! cargo incular build ios           # an .app bundle for the simulator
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
pub mod cli;
pub mod config;
pub mod desktop;
pub mod doctor;
pub mod ios;
pub mod new;
pub mod process;
pub mod project;

use anyhow::{Result, bail};
use cli::{BuildArgs, Cli, Command, Platform, RunArgs};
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
        Command::Build(args) => build(&args),
        Command::Run(args) => run_app(&args),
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
            android::build(&project, &sdk, profile, features, abis)?
        }
        Platform::Ios => {
            let destination = if args.device {
                ios::Destination::Device
            } else {
                ios::Destination::Simulator
            };
            ios::build(&project, profile, features, destination)?
        }
    };
    println!("{}", built.display());
    Ok(())
}

fn run_app(args: &RunArgs) -> Result<()> {
    let mobile = args.platform != Platform::Desktop;
    if !mobile && (args.screenshot.is_some() || args.no_logs) {
        bail!("--screenshot and --no-logs are for Android and iOS");
    }
    if mobile && args.no_watch {
        bail!("--no-watch is for desktop; Android and iOS builds don't hot reload yet");
    }
    if args.platform != Platform::Android && (args.device.is_some() || args.abi.is_some()) {
        bail!("--device and --abi are for Android");
    }
    let project = Project::find(&args.app.selection())?;
    let profile = args.app.profile();
    let features = args.app.features.as_deref();
    match args.platform {
        Platform::Desktop => {
            let watch = if args.no_watch || profile == project::Profile::Release {
                desktop::Watch::No
            } else {
                desktop::Watch::IfAvailable
            };
            desktop::run(&project, profile, features, watch)
        }
        Platform::Android => {
            let sdk = android::Sdk::find()?;
            // Find the device first: there is no point building without
            // one, and only its ABI needs building.
            let device = android::Device::find(&sdk, args.device.as_deref())?;
            let abi = args.abi.unwrap_or(device.abi);
            let apk = android::build(&project, &sdk, profile, features, &[abi])?;
            android::run(&project, &sdk, &device, &apk, &Attach::from_args(args))
        }
        Platform::Ios => {
            let app = ios::build(&project, profile, features, ios::Destination::Simulator)?;
            ios::run(&project, &app, &Attach::from_args(args))
        }
    }
}
