//! The app being built: its package (from `cargo metadata`), the binary or
//! example holding `main`, and its resolved `Incular.toml`.

use crate::config::{AppConfig, Defaults, FILE_NAME, RawConfig};
mod build_env;
use anyhow::{Context, Result, bail};
use build_env::BuildEnvironment;
pub use build_env::BuildOptions;
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    process::Command,
};

/// How the command line picks the app.
#[derive(Clone, Debug, Default)]
pub struct Selection {
    /// `--app <dir>`: the directory holding the app's `Cargo.toml`.
    pub app: Option<PathBuf>,
    /// `-p <package>`: a package of the current workspace.
    pub package: Option<String>,
    /// `--bin` or `--example`.
    pub target: Option<Target>,
    /// `--locked`, `--offline` and `--frozen`, for every Cargo command.
    pub cargo_flags: Vec<&'static str>,
    /// Explicit configuration overlay and build-only variable inputs.
    pub build: BuildOptions,
}

/// The Cargo target that holds the app's `main`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Target {
    Bin(String),
    Example(String),
}

impl Target {
    #[must_use]
    pub fn name(&self) -> &str {
        match self {
            Self::Bin(name) | Self::Example(name) => name,
        }
    }

    /// `--bin <name>` or `--example <name>`, for Cargo and `dx`.
    #[must_use]
    pub fn cargo_args(&self) -> [&str; 2] {
        match self {
            Self::Bin(name) => ["--bin", name],
            Self::Example(name) => ["--example", name],
        }
    }

    /// Where Cargo writes the executable, relative to the profile directory.
    /// `exe_suffix` is the build target's (`.exe` on Windows, else empty).
    #[must_use]
    pub fn output_path(&self, exe_suffix: &str) -> PathBuf {
        let file = format!("{}{exe_suffix}", self.name());
        match self {
            Self::Bin(_) => PathBuf::from(file),
            Self::Example(_) => Path::new("examples").join(file),
        }
    }
}

/// How the app turns on Incular's hot reload.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum HotReload {
    /// Its `incular` dependency always enables `hot-reload`.
    Always,
    /// Its own feature of this name enables `incular/hot-reload`.
    Feature(String),
    /// Nothing enables it.
    Unavailable,
}

/// The cargo build profile.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Profile {
    Debug,
    Release,
    Dist,
}

impl Profile {
    /// The profile's directory under the target directory.
    #[must_use]
    pub const fn dir(self) -> &'static str {
        match self {
            Self::Debug => "debug",
            Self::Release => "release",
            Self::Dist => "dist",
        }
    }

    /// Cargo arguments selecting this profile.
    #[must_use]
    pub const fn cargo_args(self) -> &'static [&'static str] {
        match self {
            Self::Debug => &[],
            Self::Release => &["--release"],
            Self::Dist => &["--profile", "dist"],
        }
    }
}

/// A resolved app.
#[derive(Debug)]
pub struct Project {
    /// The package's directory, beside `Cargo.toml` and `Incular.toml`.
    pub dir: PathBuf,
    pub manifest: PathBuf,
    pub package: String,
    pub target: Target,
    pub config: AppConfig,
    /// The selected flavor, absent for ordinary builds.
    pub flavor: Option<String>,
    build_env: BuildEnvironment,
    /// Cargo's target directory; generated projects go under `incular/`.
    pub target_dir: PathBuf,
    pub hot_reload: HotReload,
    main_source: PathBuf,
    dependencies: Vec<String>,
    /// What the package calls its `incular` dependency, when it has one.
    incular_name: Option<String>,
    /// The `Incular.toml` the config came from, when there is one.
    pub config_file: Option<PathBuf>,
    cargo_flags: Vec<&'static str>,
    metadata: Metadata,
}

#[derive(Debug, Deserialize)]
struct Metadata {
    packages: Vec<Package>,
    workspace_members: Vec<String>,
    target_directory: PathBuf,
    /// Where Cargo keeps what it makes on the way, when that is elsewhere.
    build_directory: Option<PathBuf>,
    workspace_root: PathBuf,
}

// Read this extra graph only for tool commands, not ordinary app builds.
#[derive(Debug, Deserialize)]
struct ToolGraph {
    resolve: Option<ResolvedGraph>,
    packages: Vec<SourcePackage>,
}

#[derive(Debug, Deserialize)]
struct SourcePackage {
    id: String,
    source: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ResolvedGraph {
    nodes: Vec<ResolvedNode>,
}

#[derive(Debug, Deserialize)]
struct ResolvedNode {
    id: String,
    deps: Vec<ResolvedEdge>,
}

#[derive(Debug, Deserialize)]
struct ResolvedEdge {
    pkg: String,
    dep_kinds: Vec<ResolvedKind>,
}

#[derive(Debug, Deserialize)]
struct ResolvedKind {
    kind: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Package {
    id: String,
    name: String,
    version: String,
    description: Option<String>,
    manifest_path: PathBuf,
    targets: Vec<CargoTarget>,
    #[serde(default)]
    features: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    dependencies: Vec<Dependency>,
    #[serde(default)]
    metadata: Option<PackageMetadata>,
}

/// `[package.metadata]`, as far as `cargo incular` reads it.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct PackageMetadata {
    incular: IncularMetadata,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct IncularMetadata {
    plugin: PluginMetadata,
}

/// `[package.metadata.incular.plugin]`: what a crate needs in the native
/// projects of the apps that use it.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct PluginMetadata {
    android: AndroidPlugin,
}

/// `[package.metadata.incular.plugin.android]`. Unknown keys are for newer
/// versions of this tool: they come from crates the app's author doesn't edit.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq)]
#[serde(default, rename_all = "kebab-case")]
pub struct AndroidPlugin {
    /// What every app with the crate gets.
    #[serde(flatten)]
    pub always: AndroidPluginPart,
    /// What builds that use a Cargo feature of the crate get as well.
    pub features: BTreeMap<String, AndroidPluginPart>,
}

/// The keys of `[package.metadata.incular.plugin.android]` and of its
/// `features.<name>`.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq)]
#[serde(default, rename_all = "kebab-case")]
pub struct AndroidPluginPart {
    /// Directories of Kotlin and Java, relative to the crate.
    pub sources: Vec<PathBuf>,
    /// Maven artifacts those sources use, as `group:name:version`.
    pub dependencies: Vec<String>,
    /// The permissions they need that nobody asks the user for, by full name.
    pub permissions: Vec<String>,
    /// The Android services among them.
    pub services: Vec<AndroidService>,
}

/// A `<service>` of the manifest. Other apps cannot use it.
#[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd)]
#[serde(rename_all = "kebab-case")]
pub struct AndroidService {
    /// The class, by full name.
    pub name: String,
    /// What it does while it shows a notification, such as `mediaProjection`.
    pub foreground_service_type: Option<String>,
}

/// What all the crates in a build add to an Android project.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct AndroidPlugins {
    /// Directories of Kotlin and Java.
    pub sources: Vec<PathBuf>,
    pub dependencies: BTreeSet<String>,
    pub permissions: BTreeSet<String>,
    pub services: BTreeSet<AndroidService>,
}

impl AndroidPlugin {
    /// The parts of a build with `enabled` Cargo features.
    pub fn parts<'a>(
        &'a self,
        enabled: &'a BTreeSet<&str>,
    ) -> impl Iterator<Item = &'a AndroidPluginPart> {
        let features = self
            .features
            .iter()
            .filter(|(name, _)| enabled.contains(name.as_str()))
            .map(|(_, part)| part);
        std::iter::once(&self.always).chain(features)
    }
}

#[derive(Debug, Deserialize)]
struct CargoTarget {
    name: String,
    kind: Vec<String>,
    src_path: PathBuf,
}

#[derive(Debug, Deserialize)]
struct Dependency {
    name: String,
    rename: Option<String>,
    #[serde(default)]
    features: Vec<String>,
    kind: Option<String>,
    /// The directory of a local crate.
    path: Option<PathBuf>,
}

impl Dependency {
    /// The name the package's features and code use.
    fn local_name(&self) -> &str {
        self.rename.as_deref().unwrap_or(&self.name)
    }
}

impl Project {
    /// Finds the app the command line selects. Without `--app` or `-p`, that
    /// is the package in the nearest directory with an `Incular.toml`, else
    /// the package Cargo would pick here, else the workspace's only package.
    pub fn find(selection: &Selection) -> Result<Self> {
        let (metadata, manifest) = Metadata::find(selection)?;
        let package = metadata.select(selection.package.as_deref(), &manifest)?;
        let dir = package
            .manifest_path
            .parent()
            .context("package manifest has no directory")?
            .to_path_buf();
        let raw = RawConfig::load_flavor(&dir, selection.build.flavor.as_deref())?;
        let target = match &selection.target {
            Some(target) => {
                package.check_target(target)?;
                target.clone()
            }
            None => package.default_target(raw.as_ref().and_then(RawConfig::bin))?,
        };
        let explicit = raw.is_some();
        let config_file = explicit.then(|| dir.join(FILE_NAME));
        let config = AppConfig::resolve(
            raw.unwrap_or_default().with_build_variables(|name| {
                if name == "INCULAR_BUILD_NUMBER"
                    && let Some(number) = selection.build.build_number
                {
                    return Some(number.to_string());
                }
                std::env::var(name).ok()
            })?,
            Defaults {
                target: target.name(),
                version: &package.version,
                description: package
                    .description
                    .as_deref()
                    .filter(|text| !text.trim().is_empty()),
                has_mobile_feature: package.features.contains_key("mobile"),
            },
            explicit,
        )
        .with_context(|| format!("in {}", dir.join(FILE_NAME).display()))?;
        let hot_reload = package.hot_reload();
        let incular_name = package
            .incular_dependency()
            .map(|dependency| dependency.local_name().to_owned());
        let main_source = package.source_of(&target)?.to_path_buf();
        let dependencies = package
            .dependencies
            .iter()
            .filter(|dependency| dependency.kind.is_none())
            .map(|dependency| dependency.name.clone())
            .collect();
        let flavor = selection.build.flavor.clone();
        let target_dir = flavor.as_ref().map_or_else(
            || metadata.target_directory.clone(),
            |name| metadata.target_directory.join("incular-flavors").join(name),
        );
        let build_env = BuildEnvironment::load(&selection.build, &dir)?;
        let project = Self {
            manifest: package.manifest_path.clone(),
            package: package.name.clone(),
            target_dir,
            dir,
            target,
            config,
            flavor,
            build_env,
            hot_reload,
            main_source,
            dependencies,
            incular_name,
            config_file,
            cargo_flags: selection.cargo_flags.clone(),
            metadata,
        };
        // Before any Cargo compilation, reject an env file named by assets
        // or fonts (including aliases that resolve to the same file).
        if !project.build_env.files().is_empty() {
            crate::assets::collect(&project)?;
            project
                .build_env
                .reject_overlay(&project.dir.join("platform/web"))?;
            project
                .build_env
                .reject_overlay(&project.dir.join("platform/android/res"))?;
        }
        Ok(project)
    }

    /// Explicit build-only variables are present.
    pub(crate) fn has_build_environment(&self) -> bool {
        !self.build_env.is_empty()
    }

    /// Env files are watched by web hot-run, not included in its site.
    pub(crate) fn build_environment_files(&self) -> &[PathBuf] {
        self.build_env.files()
    }

    /// Deny packaging of an explicitly supplied env file.
    pub(crate) fn check_asset(&self, path: &Path) -> Result<()> {
        self.build_env.reject_asset(path)
    }

    /// Environment for a compiler invocation; never pass explicit variables
    /// to the app's normal runtime process. Flavor paths isolate outputs and
    /// Cargo's build-script artifacts, even with a custom build-dir.
    pub(crate) fn configure_build(&self, command: &mut Command) {
        self.build_env.apply(command);
        command.envs(self.config.build_variables());
        if self.flavor.is_some() {
            command
                .env("CARGO_TARGET_DIR", &self.target_dir)
                .env("CARGO_BUILD_BUILD_DIR", &self.target_dir);
        }
    }

    /// Enable the app-local DevTools target, including aliased dependencies.
    pub(crate) fn automation_feature(&self) -> Result<String> {
        let name = self
            .incular_name
            .as_deref()
            .context("the selected app has no Incular dependency")?;
        Ok(format!("{name}/devtools"))
    }

    /// The Cargo features of `incular` that hold Apple's code for the declared
    /// permissions, such as `incular/permission-camera`. Apple refuses apps
    /// with that code but no reason in `Info.plist`, so only `[permissions]`
    /// turns them on. A name that this version of `incular` has no feature for
    /// is left out.
    #[must_use]
    pub fn permission_features(&self) -> Vec<String> {
        let known = |feature: &str| {
            self.metadata
                .packages
                .iter()
                .any(|package| package.name == "incular" && package.features.contains_key(feature))
        };
        let Some(incular) = &self.incular_name else {
            return Vec::new();
        };
        self.config
            .permissions
            .names()
            .into_iter()
            .map(|name| format!("permission-{name}"))
            .filter(|feature| known(feature))
            .map(|feature| format!("{incular}/{feature}"))
            .collect()
    }

    /// Where `cargo incular` generates every app's native projects:
    /// `<target dir>/incular`.
    #[must_use]
    pub fn generated_root(&self) -> PathBuf {
        self.target_dir.join("incular")
    }

    /// Where `cargo incular` generates native projects for this app:
    /// `<target dir>/incular/<binary>/<platform>`.
    #[must_use]
    pub fn generated_dir(&self, platform: &str) -> PathBuf {
        self.generated_root()
            .join(crate::process::identifier(self.target.name()))
            .join(platform)
    }

    /// The packages a build for `triple` with `features`, and no default
    /// ones, compiles into the app.
    pub fn build_graph(&self, triple: &str, features: &[String]) -> Result<BuildGraph<'_>> {
        let mut command = Command::new(cargo_program());
        command
            .args(["tree", "--manifest-path"])
            .arg(&self.manifest)
            .args(["--edges", "normal", "--prefix", "none"])
            .args(["--format", "{p}\t{f}", "--target", triple])
            .arg("--no-default-features")
            .args(&self.cargo_flags)
            .current_dir(&self.dir);
        if !features.is_empty() {
            command.arg("--features").arg(features.join(","));
        }
        let tree = crate::process::output(&mut command)?;
        let tree = String::from_utf8_lossy(&tree.stdout);
        let mut used = BTreeMap::<_, BTreeSet<String>>::new();
        for (name, version, features) in tree.lines().filter_map(tree_package) {
            used.entry((name, version))
                .or_default()
                .extend(features.map(str::to_owned));
        }
        let packages = self
            .metadata
            .packages
            .iter()
            .filter_map(|package| {
                let features = used.remove(&(package.name.as_str(), package.version.as_str()))?;
                Some((package, features))
            })
            .collect();
        Ok(BuildGraph { packages })
    }

    /// The directories of the app and of the local crates it depends on,
    /// directly or through another one.
    #[must_use]
    pub fn local_crates(&self) -> BTreeSet<PathBuf> {
        let mut found = BTreeSet::new();
        let mut next = vec![self.dir.clone()];
        while let Some(directory) = next.pop() {
            let package = self
                .metadata
                .packages
                .iter()
                .find(|package| package.manifest_path.parent() == Some(&directory));
            if found.insert(directory)
                && let Some(package) = package
            {
                next.extend(
                    package
                        .dependencies
                        .iter()
                        .filter(|dependency| dependency.kind.as_deref() != Some("dev"))
                        .filter_map(|dependency| dependency.path.clone()),
                );
            }
        }
        found
    }

    /// The Cargo features of web builds; see [`AppConfig::web_features`].
    #[must_use]
    pub fn web_features(&self) -> Vec<String> {
        self.config
            .web_features(self.metadata.packages.iter().any(|package| {
                package.manifest_path == self.manifest && package.features.contains_key("web")
            }))
    }

    /// The resolved version of a package in the dependency graph.
    #[must_use]
    pub fn dependency_version(&self, name: &str) -> Option<&str> {
        self.metadata
            .packages
            .iter()
            .find(|package| package.name == name)
            .map(|package| package.version.as_str())
    }

    /// The source file holding the app's `main`.
    #[must_use]
    pub fn main_source(&self) -> &Path {
        &self.main_source
    }

    /// Whether the app itself depends on `name`, other than for its tests
    /// and build script.
    #[must_use]
    pub fn depends_on(&self, name: &str) -> bool {
        self.dependencies
            .iter()
            .any(|dependency| dependency == name)
    }

    /// Whether `--offline` or `--frozen` rules out the network.
    #[must_use]
    pub fn is_offline(&self) -> bool {
        self.cargo_flags
            .iter()
            .any(|flag| ["--offline", "--frozen"].contains(flag))
    }

    /// The common Cargo target root, including other flavor directories.
    pub(crate) fn all_target_dir(&self) -> &Path {
        &self.metadata.target_directory
    }

    /// The directory of the workspace's `Cargo.toml` and `Cargo.lock`.
    #[must_use]
    pub fn workspace_root(&self) -> &Path {
        &self.metadata.workspace_root
    }

    /// Where Cargo keeps the libraries it links into `program`, a file it made
    /// under the target directory.
    #[must_use]
    pub fn libraries_of(&self, program: &Path) -> Option<PathBuf> {
        let mut dir = program.parent()?;
        if dir.file_name().is_some_and(|name| name == "examples") {
            dir = dir.parent()?;
        }
        let dir = dir.strip_prefix(&self.target_dir).ok()?;
        let root = if self.flavor.is_some() {
            &self.target_dir
        } else {
            self.metadata
                .build_directory
                .as_ref()
                .unwrap_or(&self.target_dir)
        };
        Some(root.join(dir))
    }

    /// `cargo add` for this app's package; the crates come after it.
    #[must_use]
    pub fn cargo_add(&self) -> Command {
        let mut command = Command::new(cargo_program());
        command
            .arg("add")
            .arg("--manifest-path")
            .arg(&self.manifest)
            .args(&self.cargo_flags)
            .current_dir(&self.dir);
        command
    }

    /// A `cargo` command for this app's package and target, run from the
    /// app's directory.
    #[must_use]
    pub fn cargo(&self, subcommand: &str) -> Command {
        let mut command = Command::new(cargo_program());
        command
            .arg(subcommand)
            .arg("--manifest-path")
            .arg(&self.manifest)
            .args(self.target.cargo_args())
            .args(&self.cargo_flags)
            .current_dir(&self.dir);
        self.configure_build(&mut command);
        command
    }
}

/// The packages one build uses.
#[derive(Debug)]
pub struct BuildGraph<'a> {
    /// With the Cargo features they are built with.
    packages: Vec<(&'a Package, BTreeSet<String>)>,
}

impl BuildGraph<'_> {
    /// The version of a package, when the build uses it.
    #[must_use]
    pub fn version(&self, name: &str) -> Option<&str> {
        self.packages
            .iter()
            .find(|(package, _)| package.name == name)
            .map(|(package, _)| package.version.as_str())
    }

    /// What the crates in the build add to an Android project.
    #[must_use]
    pub fn android_plugins(&self) -> AndroidPlugins {
        let mut plugins = AndroidPlugins::default();
        for (package, features) in &self.packages {
            let (Some(metadata), Some(dir)) = (&package.metadata, package.manifest_path.parent())
            else {
                continue;
            };
            let enabled = features.iter().map(String::as_str).collect();
            for part in metadata.incular.plugin.android.parts(&enabled) {
                let sources = part.sources.iter().map(|source| dir.join(source));
                plugins.sources.extend(sources);
                plugins.dependencies.extend(part.dependencies.clone());
                plugins.permissions.extend(part.permissions.clone());
                plugins.services.extend(part.services.clone());
            }
        }
        plugins
    }
}

/// The name, version and features in a line of
/// `cargo tree --format "{p}\t{f}"`, such as
/// `incular v0.1.6 (/path)\tmobile,video (*)`.
pub fn tree_package(line: &str) -> Option<(&str, &str, impl Iterator<Item = &str>)> {
    let (package, features) = line.split_once('\t')?;
    let mut words = package.split(' ');
    let name = words.next().filter(|name| !name.is_empty())?;
    let version = words.next()?.strip_prefix('v')?;
    let features = features.trim_end_matches(" (*)").split(',');
    Some((name, version, features.filter(|name| !name.is_empty())))
}

/// Cargo's target directory for the workspace around `dir`.
pub fn target_directory(dir: &Path, cargo_flags: &[&str]) -> Result<PathBuf> {
    Ok(Metadata::load(dir, cargo_flags)?.target_directory)
}

/// The `cargo` that started us, so `cargo +nightly incular` stays on
/// nightly.
pub(crate) fn cargo_program() -> std::ffi::OsString {
    std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into())
}

/// Which `Cargo.toml` names the app, when `-p` doesn't.
#[derive(Debug)]
enum Manifest {
    None,
    /// Must be a workspace package.
    Required(PathBuf),
    /// The nearest `Cargo.toml`, which may be a virtual workspace manifest.
    Preferred(PathBuf),
}

/// The actual SDK dependency of a selected project (including libraries
/// that have preview factories but no runnable app target).
pub(crate) struct ToolProject {
    pub dir: PathBuf,
    pub target_dir: PathBuf,
    pub sdk_version: semver::Version,
    pub sdk_manifest: PathBuf,
    pub source: Option<String>,
}

impl ToolProject {
    pub(crate) fn find(selection: &Selection) -> Result<Self> {
        // Do not select an arbitrary version from the workspace-wide package
        // list: two packages can resolve different incular crate versions.
        let (start, manifest) = Metadata::locate(selection)?;
        let output = Metadata::read(&start, &selection.cargo_flags)?;
        let metadata: Metadata =
            serde_json::from_slice(&output.stdout).context("cannot read Cargo metadata")?;
        let graph: ToolGraph =
            serde_json::from_slice(&output.stdout).context("cannot read SDK dependency graph")?;
        let app = metadata.select(selection.package.as_deref(), &manifest)?;
        let node = graph
            .resolve
            .as_ref()
            .and_then(|graph| graph.nodes.iter().find(|node| node.id == app.id))
            .context("Cargo metadata did not resolve the selected package's dependencies")?;
        let candidates: BTreeSet<_> = node
            .deps
            .iter()
            .filter(|edge| edge.dep_kinds.iter().any(|kind| kind.kind.is_none()))
            .filter_map(|edge| {
                metadata
                    .packages
                    .iter()
                    .find(|package| package.id == edge.pkg && package.name == "incular")
                    .map(|package| package.id.as_str())
            })
            .collect();
        let mut candidates = candidates.into_iter();
        let id = candidates
            .next()
            .context("the selected package needs a resolved normal incular dependency")?;
        if candidates.next().is_some() {
            bail!(
                "the selected package resolves more than one incular version/source; choose an unambiguous dependency before launching tools"
            );
        }
        let sdk = metadata
            .packages
            .iter()
            .find(|package| package.id == id)
            .context("the resolved incular package is missing")?;
        Ok(Self {
            dir: app
                .manifest_path
                .parent()
                .context("package manifest has no directory")?
                .to_path_buf(),
            target_dir: metadata.target_directory,
            sdk_version: semver::Version::parse(&sdk.version)
                .context("invalid SDK version in Cargo metadata")?,
            sdk_manifest: sdk.manifest_path.clone(),
            source: graph
                .packages
                .into_iter()
                .find(|package| package.id == id)
                .context("SDK source is missing from Cargo metadata")?
                .source,
        })
    }

    /// Validate a known local companion package before compiling it. No
    /// dependencies are fetched during this check.
    pub(crate) fn verify_local_tool(
        manifest: &Path,
        package: &str,
        binary: &str,
        version: &semver::Version,
    ) -> Result<()> {
        let output = crate::process::output(
            Command::new(cargo_program())
                .args([
                    "metadata",
                    "--format-version",
                    "1",
                    "--no-deps",
                    "--offline",
                    "--manifest-path",
                ])
                .arg(manifest),
        )?;
        let metadata: Metadata = serde_json::from_slice(&output.stdout)
            .context("cannot inspect local companion tool")?;
        let canonical = std::fs::canonicalize(manifest)?;
        let found = metadata
            .packages
            .iter()
            .find(|candidate| {
                std::fs::canonicalize(&candidate.manifest_path).is_ok_and(|path| path == canonical)
            })
            .context("local companion tool manifest does not name a package")?;
        if found.name != package
            || semver::Version::parse(&found.version).ok().as_ref() != Some(version)
            || !found
                .targets
                .iter()
                .any(|target| target.name == binary && target.kind.iter().any(|kind| kind == "bin"))
        {
            bail!("local companion tool does not match {package} {version} ({binary})");
        }
        Ok(())
    }
}

/// A package with tests, which need not be an app: it may have no binary and
/// no `Incular.toml`.
#[derive(Debug)]
pub struct TestPackage {
    pub name: String,
    /// The package's directory.
    pub dir: PathBuf,
    pub target_dir: PathBuf,
    manifest: PathBuf,
    cargo_flags: Vec<&'static str>,
}

impl TestPackage {
    /// Finds the package the way [`Project::find`] finds an app.
    pub fn find(selection: &Selection) -> Result<Self> {
        let (metadata, manifest) = Metadata::find(selection)?;
        let package = metadata.select(selection.package.as_deref(), &manifest)?;
        Ok(Self {
            name: package.name.clone(),
            dir: package
                .manifest_path
                .parent()
                .context("package manifest has no directory")?
                .to_path_buf(),
            target_dir: metadata.target_directory.clone(),
            manifest: package.manifest_path.clone(),
            cargo_flags: selection.cargo_flags.clone(),
        })
    }

    /// `cargo test` for this package, run from its directory.
    #[must_use]
    pub fn cargo_test(&self) -> Command {
        let mut command = Command::new(cargo_program());
        command
            .args(["test", "--manifest-path"])
            .arg(&self.manifest)
            .args(&self.cargo_flags)
            .current_dir(&self.dir);
        command
    }
}

impl Metadata {
    /// The workspace that the command line's directory is in, and the
    /// manifest it names.
    fn find(selection: &Selection) -> Result<(Self, Manifest)> {
        let (start, manifest) = Self::locate(selection)?;
        Ok((Self::load(&start, &selection.cargo_flags)?, manifest))
    }

    fn locate(selection: &Selection) -> Result<(PathBuf, Manifest)> {
        let (start, manifest) = match (&selection.app, &selection.package) {
            (Some(dir), _) => {
                let manifest =
                    std::path::absolute(dir.join("Cargo.toml")).context("bad --app directory")?;
                if !manifest.is_file() {
                    bail!("{} has no Cargo.toml", dir.display());
                }
                (dir.clone(), Manifest::Required(manifest))
            }
            (None, Some(_)) => (PathBuf::from("."), Manifest::None),
            (None, None) => {
                let cwd = std::env::current_dir().context("cannot read the current directory")?;
                let with_config = cwd
                    .ancestors()
                    .find(|dir| dir.join(FILE_NAME).is_file() && dir.join("Cargo.toml").is_file());
                let manifest = match with_config {
                    Some(dir) => Manifest::Required(dir.join("Cargo.toml")),
                    // A virtual workspace manifest is no package; then the
                    // workspace's only package is the app.
                    None => cwd
                        .ancestors()
                        .map(|dir| dir.join("Cargo.toml"))
                        .find(|manifest| manifest.is_file())
                        .map_or(Manifest::None, Manifest::Preferred),
                };
                (cwd, manifest)
            }
        };
        Ok((start, manifest))
    }

    /// Resolves with every feature enabled: apps usually make the mobile
    /// shell a non-default feature, and its packages must still be found.
    fn load(dir: &Path, cargo_flags: &[&str]) -> Result<Self> {
        let output = Self::read(dir, cargo_flags)?;
        serde_json::from_slice(&output.stdout).context("cannot read `cargo metadata` output")
    }

    fn read(dir: &Path, cargo_flags: &[&str]) -> Result<std::process::Output> {
        crate::process::output(
            Command::new(cargo_program())
                .args(["metadata", "--format-version", "1", "--all-features"])
                .args(cargo_flags)
                .current_dir(dir),
        )
    }

    fn select(&self, name: Option<&str>, manifest: &Manifest) -> Result<&Package> {
        let members = || {
            self.packages
                .iter()
                .filter(|package| self.workspace_members.contains(&package.id))
        };
        if let Some(name) = name {
            return members()
                .find(|package| package.name == name)
                .with_context(|| format!("no package {name} in this workspace"));
        }
        if let Manifest::Required(path) | Manifest::Preferred(path) = manifest {
            let canonical = std::fs::canonicalize(path)
                .with_context(|| format!("cannot read {}", path.display()))?;
            let found = members().find(|package| {
                std::fs::canonicalize(&package.manifest_path).is_ok_and(|path| path == canonical)
            });
            match (found, manifest) {
                (Some(package), _) => return Ok(package),
                (None, Manifest::Required(_)) => {
                    bail!("{} is not a package", path.display())
                }
                _ => {}
            }
        }
        let mut members = members();
        match (members.next(), members.next()) {
            (Some(only), None) => Ok(only),
            _ => bail!(
                "no {FILE_NAME} here or in a parent directory; run from an app's directory, \
                 pick the app with --app <dir> or -p <package>, or make this directory an app \
                 with `cargo incular init`"
            ),
        }
    }
}

impl Package {
    fn targets_of(&self, kind: &str) -> impl Iterator<Item = &str> {
        self.targets
            .iter()
            .filter(move |target| target.kind.iter().any(|candidate| candidate == kind))
            .map(|target| target.name.as_str())
    }

    fn check_target(&self, target: &Target) -> Result<()> {
        self.source_of(target).map(drop)
    }

    fn source_of(&self, target: &Target) -> Result<&Path> {
        let kind = match target {
            Target::Bin(_) => "bin",
            Target::Example(_) => "example",
        };
        self.targets
            .iter()
            .find(|candidate| {
                candidate.name == target.name() && candidate.kind.iter().any(|name| name == kind)
            })
            .map(|found| found.src_path.as_path())
            .with_context(|| {
                format!(
                    "package {} has no {kind} named {}",
                    self.name,
                    target.name()
                )
            })
    }

    /// `[build] bin` from `Incular.toml`, else the package's only binary.
    fn default_target(&self, configured: Option<&str>) -> Result<Target> {
        if let Some(bin) = configured {
            let target = Target::Bin(bin.to_owned());
            self.check_target(&target)
                .context("build.bin in Incular.toml names no binary")?;
            return Ok(target);
        }
        let bins: Vec<&str> = self.targets_of("bin").collect();
        match bins.as_slice() {
            [only] => Ok(Target::Bin((*only).to_owned())),
            [] => bail!(
                "package {} has no binary; an Incular app is a binary with `fn main`",
                self.name
            ),
            several => bail!(
                "package {} has several binaries ({}); pick one with --bin, or set build.bin in \
                 {FILE_NAME}",
                self.name,
                several.join(", ")
            ),
        }
    }

    /// The local name of the `incular` dependency, which the package's
    /// feature lists use.
    fn incular_dependency(&self) -> Option<&Dependency> {
        self.dependencies.iter().find(|dependency| {
            dependency.name == "incular"
                && dependency.kind.as_deref().is_none_or(|kind| kind != "dev")
        })
    }

    fn hot_reload(&self) -> HotReload {
        let Some(incular) = self.incular_dependency() else {
            return HotReload::Unavailable;
        };
        if incular
            .features
            .iter()
            .any(|feature| feature == "hot-reload")
        {
            return HotReload::Always;
        }
        let local = incular.local_name();
        let enables = |entry: &String| {
            entry.split_once('/').is_some_and(|(dependency, feature)| {
                dependency.trim_end_matches('?') == local && feature == "hot-reload"
            })
        };
        self.features
            .iter()
            .find(|(_, entries)| entries.iter().any(enables))
            .map_or(HotReload::Unavailable, |(name, _)| {
                HotReload::Feature(name.clone())
            })
    }
}
