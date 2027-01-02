//! The command line.

use crate::{
    config::Abi,
    package::Format,
    project::{BuildOptions, Profile, Selection, Target},
    releases::ReleaseArgs,
};
use clap::{Args, Parser, Subcommand, ValueEnum};
use std::path::PathBuf;

/// Create, build and run Incular apps on desktop, Android, iOS and the web.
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
    /// Create a new app in a new directory: a counter with an Incular.toml.
    New(NewArgs),
    /// Make the current directory (or DIR) an Incular app: adds an
    /// Incular.toml, and a counter app when there is no Cargo.toml yet.
    Init(InitArgs),
    /// Build the app.
    Build(BuildArgs),
    /// Build and start the app, like `cargo run`, on this computer, a device,
    /// an emulator, a simulator or in the browser.
    Run(RunArgs),
    /// Serve app-local desktop automation over MCP stdio.
    Mcp(McpArgs),
    /// Launch the desktop DevTools inspector matching this app's SDK.
    Devtools(DevtoolsArgs),
    /// Preview widget factories in a browser using this project's SDK.
    Preview(PreviewArgs),
    /// Build and start the app and show code edits while it runs: on this
    /// computer they are patched in, under `dx serve --hot-patch`; in the
    /// browser the page reloads.
    HotRun(HotRunArgs),
    /// Run the package's tests with `cargo test`, and list the pictures that
    /// no longer match.
    Test(TestArgs),
    /// Make installers of the app: an MSIX on Windows, a DMG on macOS, an
    /// AppImage or a Flatpak on Linux.
    Package(PackageArgs),
    /// Let installed copies of the app update themselves: make the key for it,
    /// and sign the list of packages that they read.
    Release(ReleaseArgs),
    /// Say what makes the built app big: its sections, crates, functions and
    /// files, and the features that take out large parts.
    Size(SizeArgs),
    /// Resolve local, build-ID-qualified crash frames to function names and source locations.
    Symbolize(SymbolizeArgs),
    /// Copy components from the registry into the app, where they are yours
    /// to change.
    Add(AddArgs),
    /// Print the signatures most screens need, for a coding agent to read
    /// instead of the documentation.
    Api,
    /// List the components in the registry.
    Search(SearchArgs),
    /// List the registry's icon libraries, or the icons in them.
    Icons(IconsArgs),
    /// Print a component's example and source without adding it.
    View(ViewArgs),
    /// Show how the app's components differ from the registry's.
    Diff(DiffArgs),
    /// Bring components you have not changed up to date.
    Update(UpdateArgs),
    /// Show the app `cargo incular` would build here, as Incular.toml and
    /// the package resolve.
    Info(InfoArgs),
    /// List the files and fonts the app ships with, or copy them for a web
    /// page of your own.
    Assets(AssetsArgs),
    /// List the Android devices and emulators, the iOS simulators and the
    /// browser an app can run in.
    Devices,
    /// Delete what this tool made for the app in target/incular: the Android,
    /// iOS and web builds, the desktop app with its files, and finished
    /// installers.
    Clean(CleanArgs),
    /// Check that the tools each platform's builds need are installed.
    Doctor,
}

/// Local UTF-8 crash report, with exact build IDs and image-relative PCs.
/// Supports normalized version/build-id/pc lines, Android tombstones, Apple
/// .ips JSON and browser wasm-function stacks with incular-build.json's ID.
#[derive(Debug, Args)]
pub struct SymbolizeArgs {
    pub file: PathBuf,
    #[command(flatten)]
    pub which: AppSelection,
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
    /// The browser. `build` writes a site for any static web server, and
    /// `run` serves it on this computer.
    Web,
}

/// Where `hot-run` runs the app.
#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum)]
pub enum HotPlatform {
    /// This computer: Windows, macOS or Linux.
    Desktop,
    /// The browser.
    Web,
}

#[derive(Debug, Args)]
pub struct NewArgs {
    /// Directory to create; its name is the package name.
    pub path: PathBuf,
    #[command(flatten)]
    pub template: TemplateArgs,
}

#[derive(Debug, Args)]
pub struct InitArgs {
    /// The app's directory.
    #[arg(default_value = ".")]
    pub path: PathBuf,
    #[command(flatten)]
    pub template: TemplateArgs,
}

/// What `new` and `init` write into the app.
#[derive(Debug, Default, Args)]
pub struct TemplateArgs {
    /// Package name [default: the directory name, or the existing
    /// Cargo.toml's].
    #[arg(long, value_name = "NAME")]
    pub package_name: Option<String>,
    /// Name shown under the app icon [default: from the package name].
    #[arg(long)]
    pub name: Option<String>,
    /// App id [default: com.example. and the package name, like com.example.my_app].
    #[arg(long)]
    pub id: Option<String>,
    /// Depend on a local Incular checkout instead of crates.io.
    #[arg(long, value_name = "DIR")]
    pub incular_path: Option<PathBuf>,
}

/// How Cargo resolves dependencies, passed to every Cargo command.
#[derive(Clone, Copy, Debug, Default, Args)]
pub struct CargoArgs {
    /// Fail when Cargo.lock needs updating.
    #[arg(long)]
    pub locked: bool,
    /// Use no network.
    #[arg(long)]
    pub offline: bool,
    /// --locked and --offline.
    #[arg(long)]
    pub frozen: bool,
}

impl CargoArgs {
    /// The flags for Cargo.
    #[must_use]
    pub fn flags(self) -> Vec<&'static str> {
        [
            (self.locked, "--locked"),
            (self.offline, "--offline"),
            (self.frozen, "--frozen"),
        ]
        .into_iter()
        .filter_map(|(on, flag)| on.then_some(flag))
        .collect()
    }
}

/// Which app.
#[derive(Debug, Args)]
pub struct AppSelection {
    /// The app's directory [default: the nearest with an Incular.toml].
    #[arg(long, value_name = "DIR", conflicts_with = "package")]
    pub app: Option<PathBuf>,
    /// A package of the current workspace, instead of --app.
    #[arg(short, long, value_name = "NAME")]
    pub package: Option<String>,
    /// The binary [default: build.bin, else the package's only one].
    #[arg(long, value_name = "NAME", conflicts_with = "example")]
    pub bin: Option<String>,
    /// An example of the package instead of a binary.
    #[arg(long, value_name = "NAME")]
    pub example: Option<String>,
    #[command(flatten)]
    pub cargo: CargoArgs,
    #[command(flatten)]
    pub build: BuildOptions,
}

impl AppSelection {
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
            cargo_flags: self.cargo.flags(),
            build: self.build.clone(),
        }
    }
}

/// Which app, and how to compile it.
#[derive(Debug, Args)]
pub struct AppArgs {
    #[command(flatten)]
    pub which: AppSelection,
    /// Cargo features. On Android and iOS they replace build.mobile-features,
    /// on the web build.web-features.
    #[arg(long, value_delimiter = ',', value_name = "LIST")]
    pub features: Option<Vec<String>>,
    /// Optimized build.
    #[arg(short, long)]
    pub release: bool,
    /// Smaller distribution build (requires a [profile.dist] in the Cargo workspace; new apps have one).
    #[arg(long, conflicts_with = "release")]
    pub dist: bool,
}

impl AppArgs {
    #[must_use]
    pub fn selection(&self) -> Selection {
        self.which.selection()
    }

    #[must_use]
    pub const fn profile(&self) -> Profile {
        if self.dist {
            Profile::Dist
        } else if self.release {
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
    /// Android: build an app bundle (.aab), which Google Play takes, instead
    /// of an APK.
    #[arg(long)]
    pub bundle: bool,
    /// iOS: build for an iPhone instead of the simulator.
    #[arg(long)]
    pub device: bool,
}

/// How `run web` and `hot-run web` serve the app.
#[derive(Clone, Copy, Debug, Default, Args)]
pub struct ServeArgs {
    /// Web: the port to serve on [default: 8080, or the next free one].
    #[arg(long)]
    pub port: Option<u16>,
    /// Web: only print the address, without opening the browser.
    #[arg(long)]
    pub no_open: bool,
}

impl ServeArgs {
    /// Whether the command line set any of them.
    #[must_use]
    pub const fn is_set(self) -> bool {
        self.port.is_some() || self.no_open
    }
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
    /// Android and iOS: start the app and return, without showing its log.
    #[arg(long, conflicts_with = "screenshot")]
    pub no_logs: bool,
    /// Save a screenshot, then stop the app. Android, iOS and the web save the
    /// app's log beside it. The web's is taken by a headless Chrome or Edge.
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
    #[command(flatten)]
    pub serve: ServeArgs,
    /// Desktop: arguments for the app, after `--`.
    #[arg(last = true, value_name = "ARGS")]
    pub args: Vec<String>,
}

/// A package, not an app binary or flavor. Both tools use its resolved SDK
/// and do not receive app build-only environment variables.
#[derive(Debug, Args)]
pub struct ToolSelection {
    /// Project directory (a library package is valid too).
    #[arg(long, value_name = "DIR", conflicts_with = "package")]
    pub app: Option<PathBuf>,
    /// Package in the current workspace.
    #[arg(short, long, value_name = "NAME")]
    pub package: Option<String>,
    #[command(flatten)]
    pub cargo: CargoArgs,
}

impl ToolSelection {
    pub(crate) fn selection(&self) -> Selection {
        let mut cargo_flags = self.cargo.flags();
        // Match the app's existing lockfile without reconciling it as a side
        // effect of opening a developer tool.
        if !self.cargo.locked && !self.cargo.frozen {
            cargo_flags.push("--locked");
        }
        Selection {
            app: self.app.clone(),
            package: self.package.clone(),
            cargo_flags,
            ..Selection::default()
        }
    }
}

#[derive(Debug, Args)]
pub struct DevtoolsArgs {
    #[command(flatten)]
    pub which: ToolSelection,
    /// Install (or explicitly refresh) the matching tool in this project's
    /// target directory; do not start it. No automatic installation.
    #[arg(long, conflicts_with = "target_pid")]
    pub install: bool,
    /// Select a running authenticated target instead of the usual chooser.
    #[arg(long, value_parser = clap::value_parser!(u32).range(1..))]
    pub target_pid: Option<u32>,
}

#[derive(Debug, Args)]
pub struct PreviewArgs {
    #[command(flatten)]
    pub which: ToolSelection,
    /// Install (or explicitly refresh) the matching previewer; do not start.
    #[arg(long, conflicts_with_all = ["web_server", "headless", "machine", "watch", "no_watch", "restart_on_stdin", "preference_file", "target_dir", "online"])]
    pub install: bool,
    /// Serve on loopback without opening the browser.
    #[arg(long, conflicts_with = "headless")]
    pub web_server: bool,
    /// Open the browser without a visible window.
    #[arg(long)]
    pub headless: bool,
    /// Emit one correlated JSON event per line on stdout.
    #[arg(long)]
    pub machine: bool,
    /// Rebuild on Rust source saves.
    #[arg(long, conflicts_with = "no_watch")]
    pub watch: bool,
    /// Only build once (unless using restart-on-stdin).
    #[arg(long)]
    pub no_watch: bool,
    /// Accept restart requests over stdin.
    #[arg(long)]
    pub restart_on_stdin: bool,
    /// Machine-mode preview preferences path.
    #[arg(long, requires = "machine", value_name = "FILE")]
    pub preference_file: Option<PathBuf>,
    /// Reuse a specified preview build cache.
    #[arg(long, value_name = "DIR")]
    pub target_dir: Option<PathBuf>,
    /// Allow preview compilation to fetch missing dependencies, instead of
    /// its default offline policy.
    #[arg(long, conflicts_with_all = ["offline", "frozen"])]
    pub online: bool,
}

#[derive(Debug, Args)]
pub struct McpArgs {
    #[arg(value_enum, default_value_t = Platform::Desktop)]
    pub platform: Platform,
    #[command(flatten)]
    pub app: AppArgs,
    /// Attach only to this explicitly selected, DevTools-enabled local PID.
    /// Stop detaches instead of killing an attached process; reload is unavailable.
    #[arg(long)]
    pub attach_pid: Option<u32>,
    /// Fixed arguments for the app, after `--`.
    #[arg(last = true, value_name = "ARGS")]
    pub args: Vec<String>,
}

#[derive(Debug, Args)]
pub struct HotRunArgs {
    #[arg(value_enum, default_value_t = HotPlatform::Desktop)]
    pub platform: HotPlatform,
    #[command(flatten)]
    pub which: AppSelection,
    /// Cargo features, beside the one that turns on Incular's hot reload. On
    /// the web they replace build.web-features.
    #[arg(long, value_delimiter = ',', value_name = "LIST")]
    pub features: Option<Vec<String>>,
    #[command(flatten)]
    pub serve: ServeArgs,
    /// Desktop: arguments for the app, after `--`.
    #[arg(last = true, value_name = "ARGS")]
    pub args: Vec<String>,
}

#[derive(Debug, Args)]
pub struct PackageArgs {
    /// msix, dmg, appimage or flatpak [default: msix on Windows, dmg on
    /// macOS, appimage on Linux]. Each needs its own system.
    #[arg(value_name = "FORMAT")]
    pub formats: Vec<Format>,
    #[command(flatten)]
    pub which: AppSelection,
    /// Cargo features.
    #[arg(long, value_delimiter = ',', value_name = "LIST")]
    pub features: Option<Vec<String>>,
    /// Smaller distribution build in place of a release build (requires a
    /// [profile.dist] in the Cargo workspace; new apps have one).
    #[arg(long)]
    pub dist: bool,
}

#[derive(Debug, Args)]
pub struct SizeArgs {
    /// What to build, with optimizations [default: desktop].
    #[arg(value_enum, conflicts_with = "file")]
    pub platform: Option<Platform>,
    /// Look into this instead of building: a program, an .apk, .aab or .ipa,
    /// or the folder of a web app.
    #[arg(long, value_name = "PATH", conflicts_with_all = ["app", "package", "bin", "example", "features", "dist", "abi", "flavor", "build_number", "env", "env_files"])]
    pub file: Option<PathBuf>,
    /// Write the whole report as JSON.
    #[arg(long, value_name = "FILE")]
    pub json: Option<PathBuf>,
    /// Show what changed since this report, which --json wrote.
    #[arg(long, value_name = "FILE")]
    pub compare: Option<PathBuf>,
    #[command(flatten)]
    pub which: AppSelection,
    /// Cargo features. On Android and iOS they replace build.mobile-features,
    /// on the web build.web-features.
    #[arg(long, value_delimiter = ',', value_name = "LIST")]
    pub features: Option<Vec<String>>,
    /// Smaller distribution build in place of a release build (requires a
    /// [profile.dist] in the Cargo workspace; new apps have one).
    #[arg(long)]
    pub dist: bool,
    /// Android: the ABI to build [default: the first in android.abis].
    #[arg(long)]
    pub abi: Option<Abi>,
}

#[derive(Debug, Args)]
pub struct TestArgs {
    /// Only tests with this in their name.
    #[arg(value_name = "FILTER")]
    pub filter: Option<String>,
    /// Save the pictures that are missing or no longer match, instead of
    /// failing.
    #[arg(short, long)]
    pub update: bool,
    /// The package's directory [default: the nearest with an Incular.toml,
    /// else the current package].
    #[arg(long, value_name = "DIR", conflicts_with = "package")]
    pub app: Option<PathBuf>,
    /// A package of the current workspace, instead of --app.
    #[arg(short, long, value_name = "NAME")]
    pub package: Option<String>,
    /// Cargo features.
    #[arg(long, value_delimiter = ',', value_name = "LIST")]
    pub features: Vec<String>,
    /// Optimized build. Apps in it always follow the platform of this
    /// computer, so pictures of another do not match.
    #[arg(short, long)]
    pub release: bool,
    #[command(flatten)]
    pub cargo: CargoArgs,
    /// More arguments for the tests, after `--`.
    #[arg(last = true, value_name = "ARGS")]
    pub args: Vec<String>,
}

impl TestArgs {
    #[must_use]
    pub fn selection(&self) -> Selection {
        Selection {
            app: self.app.clone(),
            package: self.package.clone(),
            target: None,
            cargo_flags: self.cargo.flags(),
            build: BuildOptions::default(),
        }
    }
}

/// Which registry.
#[derive(Debug, Args)]
pub struct RegistryArgs {
    /// An https:// URL or a directory [default: registry.url in
    /// Incular.toml, else Incular's own].
    #[arg(long, value_name = "URL|DIR", env = "INCULAR_REGISTRY")]
    pub registry: Option<String>,
}

#[derive(Debug, Args)]
pub struct AddArgs {
    /// Components, like `button dialog`, and icons, like
    /// `icons/lucide/house`; see `cargo incular search` and `icons`.
    #[arg(required = true, value_name = "NAME")]
    pub items: Vec<String>,
    /// Replace files that you changed or wrote yourself.
    #[arg(long)]
    pub overwrite: bool,
    #[command(flatten)]
    pub registry: RegistryArgs,
    #[command(flatten)]
    pub which: AppSelection,
}

#[derive(Debug, Args)]
pub struct SearchArgs {
    /// Words the name or description must have.
    #[arg(value_name = "WORD")]
    pub words: Vec<String>,
    /// Include the shared code that components bring in.
    #[arg(long)]
    pub all: bool,
    #[command(flatten)]
    pub registry: RegistryArgs,
}

#[derive(Debug, Args)]
pub struct IconsArgs {
    /// Words an icon's name must have.
    #[arg(value_name = "WORD")]
    pub words: Vec<String>,
    /// Only this library, like `lucide`, and all of its icons.
    #[arg(long, value_name = "LIBRARY")]
    pub from: Option<String>,
    #[command(flatten)]
    pub registry: RegistryArgs,
}

#[derive(Debug, Args)]
pub struct ViewArgs {
    #[arg(value_name = "NAME")]
    pub item: String,
    #[command(flatten)]
    pub registry: RegistryArgs,
}

#[derive(Debug, Args)]
pub struct DiffArgs {
    /// Components [default: all that are installed].
    #[arg(value_name = "NAME")]
    pub items: Vec<String>,
    #[command(flatten)]
    pub registry: RegistryArgs,
    #[command(flatten)]
    pub which: AppSelection,
}

#[derive(Debug, Args)]
pub struct UpdateArgs {
    /// Components [default: all that are installed].
    #[arg(value_name = "NAME")]
    pub items: Vec<String>,
    /// Replace files that you changed too.
    #[arg(long)]
    pub overwrite: bool,
    #[command(flatten)]
    pub registry: RegistryArgs,
    #[command(flatten)]
    pub which: AppSelection,
}

#[derive(Debug, Args)]
pub struct InfoArgs {
    #[command(flatten)]
    pub which: AppSelection,
}

#[derive(Debug, Args)]
pub struct AssetsArgs {
    /// Copy them to DIR/incular_assets, which a web page names in
    /// `<meta name="incular-assets" content="incular_assets/">`.
    #[arg(long, value_name = "DIR")]
    pub out: Option<PathBuf>,
    #[command(flatten)]
    pub which: AppSelection,
}

#[derive(Debug, Args)]
pub struct CleanArgs {
    #[command(flatten)]
    pub which: AppSelection,
    /// Delete all base projects and installers (target/incular), not flavor build caches.
    #[arg(long, conflicts_with_all = ["app", "package", "bin", "example", "flavor", "build_number", "env", "env_files"])]
    pub all: bool,
}
