//! The command line.

use crate::{
    config::Abi,
    project::{Profile, Selection, Target},
};
use clap::{Args, Parser, Subcommand, ValueEnum};
use std::path::PathBuf;

/// Create, build and run Incular apps on desktop, Android and iOS.
#[derive(Debug, Parser)]
#[command(name = "cargo incular", bin_name = "cargo incular", version)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

impl Cli {
    /// Parses the process's arguments, exiting with clap's message when they
    /// don't parse.
    #[must_use]
    pub fn from_env() -> Self {
        Self::from_args(std::env::args_os()).unwrap_or_else(|error| error.exit())
    }

    /// Parses `arguments`, program name first. Cargo runs
    /// `cargo incular <args>` as `cargo-incular incular <args>`; running the
    /// binary directly works too.
    pub fn from_args<I, T>(arguments: I) -> Result<Self, clap::Error>
    where
        I: IntoIterator<Item = T>,
        T: Into<std::ffi::OsString>,
    {
        let mut arguments: Vec<std::ffi::OsString> =
            arguments.into_iter().map(Into::into).collect();
        if arguments
            .get(1)
            .is_some_and(|argument| argument == "incular")
        {
            arguments.remove(1);
        }
        Self::try_parse_from(arguments)
    }
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Create a new app: a counter with an Incular.toml.
    New(NewArgs),
    /// Build the app.
    Build(BuildArgs),
    /// Build and start the app on this computer, a device, an emulator or a
    /// simulator.
    Run(RunArgs),
    /// Check that the tools each platform's builds need are installed.
    Doctor,
}

/// Where the app runs.
#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum)]
pub enum Platform {
    /// This computer: Windows, macOS or Linux.
    Desktop,
    /// A phone or emulator, through Gradle and `adb`.
    Android,
    /// The iOS simulator (macOS with Xcode only).
    Ios,
}

#[derive(Debug, Args)]
pub struct NewArgs {
    /// Directory to create; its name is the package name.
    pub path: PathBuf,
    /// Name shown under the app icon [default: from the directory name].
    #[arg(long)]
    pub name: Option<String>,
    /// App id [default: com.example. and the package name, like com.example.my_app].
    #[arg(long)]
    pub id: Option<String>,
    /// Depend on a local Incular checkout instead of crates.io.
    #[arg(long, value_name = "DIR")]
    pub incular_path: Option<PathBuf>,
}

/// Which app, and how to compile it.
#[derive(Debug, Args)]
pub struct AppArgs {
    /// The app's directory [default: the nearest with an Incular.toml].
    #[arg(long, value_name = "DIR", conflicts_with = "package")]
    pub app: Option<PathBuf>,
    /// A package of the current workspace, instead of --app.
    #[arg(short, long, value_name = "NAME")]
    pub package: Option<String>,
    /// The binary to build [default: build.bin, else the package's only one].
    #[arg(long, value_name = "NAME", conflicts_with = "example")]
    pub bin: Option<String>,
    /// Build an example of the package instead of a binary.
    #[arg(long, value_name = "NAME")]
    pub example: Option<String>,
    /// Cargo features. On Android and iOS they replace build.mobile-features.
    #[arg(long, value_delimiter = ',', value_name = "LIST")]
    pub features: Option<Vec<String>>,
    /// Optimized build.
    #[arg(long)]
    pub release: bool,
}

impl AppArgs {
    #[must_use]
    pub fn selection(&self) -> Selection {
        Selection {
            app: self.app.clone(),
            package: self.package.clone(),
            target: self
                .bin
                .clone()
                .map(Target::Bin)
                .or_else(|| self.example.clone().map(Target::Example)),
        }
    }

    #[must_use]
    pub const fn profile(&self) -> Profile {
        if self.release {
            Profile::Release
        } else {
            Profile::Debug
        }
    }
}

#[derive(Debug, Args)]
pub struct BuildArgs {
    #[arg(value_enum, default_value_t = Platform::Desktop)]
    pub platform: Platform,
    #[command(flatten)]
    pub app: AppArgs,
    /// Android ABIs to package [default: android.abis, else arm64-v8a,x86_64].
    #[arg(long, value_delimiter = ',', value_name = "LIST")]
    pub abi: Vec<Abi>,
    /// iOS: build for an iPhone instead of the simulator.
    #[arg(long)]
    pub device: bool,
}

#[derive(Debug, Args)]
pub struct RunArgs {
    #[arg(value_enum, default_value_t = Platform::Desktop)]
    pub platform: Platform,
    #[command(flatten)]
    pub app: AppArgs,
    /// Android: the device's serial (see `adb devices`) [default: the only
    /// one connected].
    #[arg(long, value_name = "SERIAL")]
    pub device: Option<String>,
    /// Android: the ABI to build [default: the device's].
    #[arg(long)]
    pub abi: Option<Abi>,
    /// Desktop: start with `cargo run`, without hot reload (debug builds
    /// hot reload under `dx serve --hot-patch` by default).
    #[arg(long)]
    pub no_watch: bool,
    /// Android and iOS: start the app and return, without showing its log.
    #[arg(long, conflicts_with = "screenshot")]
    pub no_logs: bool,
    /// Android and iOS: save a screenshot, and the app's log beside it, then
    /// stop the app.
    #[arg(long, value_name = "PNG")]
    pub screenshot: Option<PathBuf>,
    /// Seconds to wait before --screenshot.
    #[arg(
        long,
        value_name = "SECONDS",
        default_value_t = 8,
        requires = "screenshot"
    )]
    pub wait: u64,
}
