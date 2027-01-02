//! `Incular.toml`: the app's name, id, version and native settings. It sits
//! next to the app package's `Cargo.toml` (see `system-design/MOBILE.md`
//! §14).
//!
//! The file is parsed into raw, all-optional sections, then resolved against
//! the package (its name and version fill the gaps) and validated, so an
//! [`AppConfig`] always holds values every platform accepts.

use crate::{
    background::Background, links::Links, package::config::PackageConfig, permissions::Permissions,
    shortcuts::Shortcut, updates::Updates,
};
use anyhow::{Context, Result, bail};
use clap::ValueEnum;
use incular_assets::{AssetsConfig, FontsConfig};
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    fmt,
    path::{Path, PathBuf},
};

mod build_version;
mod flavors;

/// The configuration file's name.
pub const FILE_NAME: &str = "Incular.toml";
/// The oldest Android API level the Incular shell runs on (Android 8.0).
pub const MIN_ANDROID_SDK: u32 = 26;
/// The oldest iOS release Incular supports.
pub const MIN_IOS_VERSION: (u32, u32) = (16, 0);
/// The oldest macOS that packaged apps run on by default.
const MIN_MACOS_VERSION: &str = "11.0";
/// Android caps `versionCode` here.
const MAX_ANDROID_VERSION_CODE: u32 = 2_100_000_000;

/// An Android ABI, as Gradle's `jniLibs` directories name it.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, ValueEnum)]
pub enum Abi {
    #[serde(rename = "arm64-v8a")]
    #[value(name = "arm64-v8a")]
    Arm64V8a,
    #[serde(rename = "x86_64")]
    #[value(name = "x86_64")]
    X86_64,
    #[serde(rename = "armeabi-v7a")]
    #[value(name = "armeabi-v7a")]
    ArmeabiV7a,
}

impl Abi {
    /// Devices and emulators: 64-bit ARM phones and x86_64 emulators.
    pub const DEFAULT: [Self; 2] = [Self::Arm64V8a, Self::X86_64];

    /// Gradle's directory name, also what `ro.product.cpu.abilist` reports.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Arm64V8a => "arm64-v8a",
            Self::X86_64 => "x86_64",
            Self::ArmeabiV7a => "armeabi-v7a",
        }
    }

    /// The ABI Android reports under `name`, when Incular builds for it.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::value_variants()
            .iter()
            .copied()
            .find(|abi| abi.name() == name)
    }

    /// The Rust target triple.
    #[must_use]
    pub const fn triple(self) -> &'static str {
        match self {
            Self::Arm64V8a => "aarch64-linux-android",
            Self::X86_64 => "x86_64-linux-android",
            Self::ArmeabiV7a => "armv7-linux-androideabi",
        }
    }

    /// The NDK's clang wrapper prefix, which differs from the triple on
    /// 32-bit ARM.
    #[must_use]
    pub const fn clang_prefix(self) -> &'static str {
        match self {
            Self::ArmeabiV7a => "armv7a-linux-androideabi",
            other => other.triple(),
        }
    }
}

impl fmt::Display for Abi {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.name())
    }
}

/// An `Info.plist` value set in `[ios.info]`.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(untagged)]
pub enum PlistValue {
    String(String),
    Bool(bool),
    Integer(i64),
    Real(f64),
    Array(Vec<Self>),
    Dict(BTreeMap<String, Self>),
}

/// `[android] signing`: the key that signs release builds. A value that
/// starts with `$` names an environment variable. The passwords come from the
/// environment only, so they never end up in a file.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct AndroidSigning {
    /// The keystore file, relative to `Incular.toml`.
    pub keystore: String,
    /// The key's alias in the keystore.
    pub alias: String,
}

/// `[network]`: where the app may use plain HTTP. Android and iOS refuse it
/// to their own HTTP clients, media players and web views by default. Sockets
/// opened from Rust are not affected.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
pub struct NetworkConfig {
    /// Plain HTTP to any host.
    pub cleartext: bool,
    /// Plain HTTP to these hosts and their subdomains.
    pub cleartext_domains: Vec<String>,
}

/// `Incular.toml` as written: every key optional.
#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RawConfig {
    app: RawApp,
    build: RawBuild,
    assets: AssetsConfig,
    fonts: FontsConfig,
    network: NetworkConfig,
    permissions: Permissions,
    links: Links,
    shortcuts: Vec<Shortcut>,
    background: Background,
    android: RawAndroid,
    ios: RawIos,
    web: RawWeb,
    package: PackageConfig,
    updates: Option<Updates>,
    registry: RegistryConfig,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct RawApp {
    name: Option<String>,
    id: Option<String>,
    version: Option<String>,
    build: Option<u32>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
struct RawBuild {
    bin: Option<String>,
    mobile_features: Option<Vec<String>>,
    web_features: Option<Vec<String>>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
struct RawAndroid {
    min_sdk: Option<u32>,
    abis: Option<Vec<Abi>>,
    permissions: Vec<String>,
    sources: Vec<PathBuf>,
    dependencies: Vec<String>,
    signing: Option<AndroidSigning>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
struct RawIos {
    deployment_target: Option<String>,
    info: BTreeMap<String, PlistValue>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct RawWeb {
    base: Option<String>,
}

/// `[registry]`: where `cargo incular add` gets components and puts them.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct RegistryConfig {
    /// An `https://` URL, or a directory relative to `Incular.toml`
    /// [default: Incular's own registry].
    pub url: Option<String>,
    /// The component directory, relative to `Incular.toml` [default: `ui`
    /// beside the file with `main`].
    pub dir: Option<PathBuf>,
}

impl RawConfig {
    /// Reads `dir/Incular.toml`; `None` when the file doesn't exist.
    pub fn load(dir: &Path) -> Result<Option<Self>> {
        Self::load_flavor(dir, None)
    }

    /// Reads the base file with one explicitly selected overlay.
    pub fn load_flavor(dir: &Path, flavor: Option<&str>) -> Result<Option<Self>> {
        let path = dir.join(FILE_NAME);
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                if flavor.is_some() {
                    bail!("--flavor requires an Incular.toml");
                }
                return Ok(None);
            }
            Err(error) => {
                return Err(error).with_context(|| format!("cannot read {}", path.display()));
            }
        };
        Self::parse_flavor(&text, flavor)
            .map(Some)
            .with_context(|| format!("in {}", path.display()))
    }

    /// Parses the file's text.
    pub fn parse(text: &str) -> Result<Self> {
        Self::parse_flavor(text, None)
    }

    /// Parses and applies a named overlay, or validates the base and all
    /// declared flavor shapes without selecting one.
    pub fn parse_flavor(text: &str, flavor: Option<&str>) -> Result<Self> {
        flavors::parse(text, flavor)
    }

    /// The binary named in `[build] bin`, if any.
    #[must_use]
    pub fn bin(&self) -> Option<&str> {
        self.build.bin.as_deref()
    }

    /// `[registry]`, which commands outside an app use too.
    #[must_use]
    pub fn registry(&self) -> RegistryConfig {
        self.registry.clone()
    }
}

/// What the package says, for the keys `Incular.toml` leaves out.
#[derive(Clone, Copy, Debug)]
pub struct Defaults<'a> {
    /// The binary or example name: the default display name, and the last
    /// segment of the default id.
    pub target: &'a str,
    /// The package version: the default app version.
    pub version: &'a str,
    /// The package's description: the default for installers.
    pub description: Option<&'a str>,
    /// Whether the package has a `mobile` feature, the default mobile
    /// feature set.
    pub has_mobile_feature: bool,
}

/// A validated app configuration.
#[derive(Clone, Debug, PartialEq)]
pub struct AppConfig {
    /// Shown under the app icon.
    pub name: String,
    /// Reverse-DNS id: the Android `applicationId`; iOS uses
    /// [`AppConfig::ios_bundle_id`].
    pub id: String,
    /// `versionName` / `CFBundleShortVersionString`.
    pub version: String,
    /// `versionCode` / `CFBundleVersion`.
    pub build: u32,
    /// Cargo features of Android and iOS builds, which turn default features
    /// off.
    pub mobile_features: Vec<String>,
    /// The files that ship with the app; see [`crate::assets`].
    pub assets: AssetsConfig,
    /// The font files of each family the app registers.
    pub fonts: FontsConfig,
    pub network: NetworkConfig,
    pub permissions: Permissions,
    pub links: Links,
    /// The actions behind the app's icon.
    pub shortcuts: Vec<Shortcut>,
    pub background: Background,
    pub android: AndroidConfig,
    pub ios: IosConfig,
    pub web: WebConfig,
    pub package: PackageConfig,
    /// Where installed copies find new versions, if the app updates itself.
    pub updates: Option<Updates>,
    pub registry: RegistryConfig,
}

/// `[android]`.
#[derive(Clone, Debug, PartialEq)]
pub struct AndroidConfig {
    pub min_sdk: u32,
    /// What `cargo incular build android` packages.
    pub abis: Vec<Abi>,
    /// `<uses-permission>`s that `[permissions]` has no name for.
    pub permissions: Vec<String>,
    /// Directories of the app's own Kotlin and Java, relative to
    /// `Incular.toml`: native views for `AndroidView`, for example.
    pub sources: Vec<PathBuf>,
    /// Maven artifacts those sources use, as `group:name:version`.
    pub dependencies: Vec<String>,
    /// The release key. Without one, release builds use Android's debug key,
    /// which stores refuse.
    pub signing: Option<AndroidSigning>,
}

/// `[ios]`.
#[derive(Clone, Debug, PartialEq)]
pub struct IosConfig {
    pub deployment_target: String,
    /// Entries added to (or replacing) the generated `Info.plist`'s.
    pub info: BTreeMap<String, PlistValue>,
}

/// `[web]`, and the web's key of `[build]`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WebConfig {
    /// `build.web-features`; without it, see
    /// [`AppConfig::web_features`].
    pub features: Option<Vec<String>>,
    /// The folder of the site that the app is served from, like `/shop/`.
    /// Only apps that keep routes in the path need it: other pages work in
    /// any folder.
    pub base: Option<String>,
}

impl AppConfig {
    /// Fills `raw`'s gaps from the package and validates the result.
    /// `explicit` is whether the values came from an `Incular.toml`, which
    /// must name the app's id: an app shipped with a made-up id can't be
    /// updated in a store later.
    pub fn resolve(raw: RawConfig, defaults: Defaults<'_>, explicit: bool) -> Result<Self> {
        let RawConfig {
            app,
            build,
            assets,
            fonts,
            network,
            permissions,
            links,
            shortcuts,
            background,
            android,
            ios,
            web,
            mut package,
            updates,
            registry,
        } = raw;
        if package.description.is_none() {
            package.description = defaults.description.map(one_line);
        }
        let id = match app.id {
            Some(id) => id,
            None if explicit => bail!(
                "app.id is missing: add an id like id = \"com.example.{}\" under [app]",
                crate::process::identifier(defaults.target)
            ),
            None => format!(
                "dev.incular.apps.{}",
                crate::process::identifier(defaults.target)
            ),
        };
        let mobile_features = build.mobile_features.unwrap_or_else(|| {
            if defaults.has_mobile_feature {
                vec!["mobile".to_owned()]
            } else {
                Vec::new()
            }
        });
        let config = Self {
            name: app.name.unwrap_or_else(|| defaults.target.to_owned()),
            id,
            version: app.version.unwrap_or_else(|| defaults.version.to_owned()),
            build: app.build.unwrap_or(1),
            mobile_features,
            assets,
            fonts,
            network,
            permissions,
            links,
            shortcuts,
            background,
            android: AndroidConfig {
                min_sdk: android.min_sdk.unwrap_or(MIN_ANDROID_SDK),
                abis: android.abis.unwrap_or_else(|| Abi::DEFAULT.to_vec()),
                permissions: android.permissions,
                sources: android.sources,
                dependencies: android.dependencies,
                signing: android.signing,
            },
            ios: IosConfig {
                deployment_target: ios
                    .deployment_target
                    .unwrap_or_else(|| format!("{}.{}", MIN_IOS_VERSION.0, MIN_IOS_VERSION.1)),
                info: ios.info,
            },
            web: WebConfig {
                features: build.web_features,
                base: web.base,
            },
            package,
            updates,
            registry,
        };
        config.validate()?;
        Ok(config)
    }

    /// The iOS bundle id: `id` with each `_` as `-`, since bundle ids can't
    /// hold `_`. Ids can't hold `-`, so two ids never map to one bundle id.
    #[must_use]
    pub fn ios_bundle_id(&self) -> String {
        self.id.replace('_', "-")
    }

    /// Who makes the app, as people know them.
    #[must_use]
    pub fn publisher(&self) -> &str {
        self.package.publisher.as_deref().unwrap_or(&self.name)
    }

    /// The oldest macOS a packaged app runs on.
    #[must_use]
    pub fn macos_minimum_version(&self) -> &str {
        let version = self.package.macos.minimum_version.as_deref();
        version.unwrap_or(MIN_MACOS_VERSION)
    }

    /// The Cargo features of web builds, which turn default features off:
    /// `build.web-features`, else those of mobile builds with `web` in place
    /// of `mobile` when the package has a `web` feature.
    #[must_use]
    pub fn web_features(&self, has_web_feature: bool) -> Vec<String> {
        if let Some(configured) = &self.web.features {
            return configured.clone();
        }
        let shared = self.mobile_features.iter();
        has_web_feature
            .then(|| "web".to_owned())
            .into_iter()
            .chain(shared.filter(|feature| *feature != "mobile").cloned())
            .collect()
    }

    fn validate(&self) -> Result<()> {
        if self.name.trim().is_empty() || self.name.chars().any(char::is_control) {
            bail!(
                "app.name {:?} must be non-empty text on one line",
                self.name
            );
        }
        if let Some(dir) = &self.registry.dir
            && !dir.file_name().is_some_and(|name| {
                name.to_str()
                    .is_some_and(|name| crate::process::identifier(name) == name)
            })
        {
            bail!(
                "registry.dir: {} must end in a Rust module name, like \"src/ui\"",
                dir.display()
            );
        }
        self.permissions.validate()?;
        self.links.validate()?;
        crate::shortcuts::validate(&self.shortcuts, &self.links)?;
        self.package.validate()?;
        self.updates.as_ref().map_or(Ok(()), Updates::validate)?;
        check_app_id(&self.id)?;
        check_version(&self.version)?;
        if !(1..=MAX_ANDROID_VERSION_CODE).contains(&self.build) {
            bail!(
                "app.build is {}; use 1 to {MAX_ANDROID_VERSION_CODE}",
                self.build
            );
        }
        if let Some(feature) = self
            .mobile_features
            .iter()
            .find(|feature| !is_word(feature, "-_/"))
        {
            bail!("build.mobile-features: {feature:?} is not a Cargo feature name");
        }
        if let Some(feature) = self
            .web
            .features
            .iter()
            .flatten()
            .find(|feature| !is_word(feature, "-_/"))
        {
            bail!("build.web-features: {feature:?} is not a Cargo feature name");
        }
        if let Some(base) = &self.web.base
            && !is_base_path(base)
        {
            bail!(
                "web.base is {base:?}; use the path of the app's folder with a / at both ends, \
                 like \"/shop/\", or \"/\" for the site's root"
            );
        }
        if self.android.min_sdk < MIN_ANDROID_SDK {
            bail!(
                "android.min-sdk is {}, but Incular needs {MIN_ANDROID_SDK} (Android 8.0) or newer",
                self.android.min_sdk
            );
        }
        let mut abis = self.android.abis.clone();
        abis.sort_unstable();
        abis.dedup();
        if abis.is_empty() || abis.len() != self.android.abis.len() {
            bail!("android.abis must list each ABI once, and at least one");
        }
        if let Some(permission) = self
            .android
            .permissions
            .iter()
            .find(|permission| !is_word(permission, "._") || !permission.contains('.'))
        {
            bail!(
                "android.permissions: {permission:?} is not a permission name like \
                 \"android.permission.CAMERA\""
            );
        }
        if let Some(dependency) = self.android.dependencies.iter().find(|dependency| {
            !is_word(dependency, "._-:+") || !matches!(dependency.split(':').count(), 3 | 4)
        }) {
            bail!(
                "android.dependencies: {dependency:?} is not a Maven artifact like \
                 \"com.google.android.material:material:1.12.0\""
            );
        }
        if let Some(signing) = &self.android.signing
            && (signing.keystore.is_empty() || signing.alias.is_empty())
        {
            bail!(
                "android.signing needs a keystore file and an alias, like \
                 {{ keystore = \"upload.jks\", alias = \"upload\" }}"
            );
        }
        if let Some(domain) = self
            .network
            .cleartext_domains
            .iter()
            .find(|domain| !is_word(domain, ".-"))
        {
            bail!(
                "network.cleartext-domains: {domain:?} is not a host like \"example.com\"; leave \
                 out the scheme, port and wildcard (subdomains are included)"
            );
        }
        if parse_os_version(&self.ios.deployment_target)
            .is_none_or(|version| version < MIN_IOS_VERSION)
        {
            bail!(
                "ios.deployment-target is {:?}; use \"{}.{}\" or newer",
                self.ios.deployment_target,
                MIN_IOS_VERSION.0,
                MIN_IOS_VERSION.1
            );
        }
        // Keys may name a device or locale variant, as in `Key~ipad`.
        if let Some(key) = self.ios.info.keys().find(|key| !is_word(key, "_.-~")) {
            bail!("ios.info: {key:?} is not an Info.plist key like \"NSCameraUsageDescription\"");
        }
        Ok(())
    }
}

/// `text` with its line breaks as spaces, as a manifest may wrap it.
fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Non-empty ASCII letters and digits, plus the characters in `extra`.
pub(crate) fn is_word(text: &str, extra: &str) -> bool {
    !text.is_empty()
        && text
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || extra.contains(character))
}

/// `/` or `/folder/…/`, in characters that a URL needs no escapes for.
fn is_base_path(base: &str) -> bool {
    base == "/"
        || base
            .strip_prefix('/')
            .and_then(|rest| rest.strip_suffix('/'))
            .is_some_and(|folders| {
                folders.split('/').all(|folder| {
                    is_word(folder, "-_.~") && !folder.bytes().all(|byte| byte == b'.')
                })
            })
}

/// A valid id on both platforms: two or more dot-separated parts, each a
/// letter followed by letters, digits or `_` (Android's rule; iOS gets each
/// `_` as `-`).
pub fn check_app_id(id: &str) -> Result<()> {
    let part_ok = |part: &str| {
        part.starts_with(|character: char| character.is_ascii_alphabetic()) && is_word(part, "_")
    };
    if id.split('.').count() < 2 || !id.split('.').all(part_ok) {
        bail!(
            "app.id {id:?} is not an app id: use reverse-DNS form like \"com.example.my_app\" \
             (letters, digits and _, each part starting with a letter)"
        );
    }
    Ok(())
}

/// One to three dot-separated numbers, which both stores accept as a
/// version name.
fn check_version(version: &str) -> Result<()> {
    let parts = version.split('.').count();
    let numeric = version
        .split('.')
        .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()));
    if !(1..=3).contains(&parts) || !numeric {
        bail!(
            "app.version {version:?} must be one to three numbers like \"1.2.0\"; set app.version \
             in Incular.toml when the package version has a pre-release or build suffix"
        );
    }
    Ok(())
}

/// `major.minor` (or `major`) as numbers.
pub(crate) fn parse_os_version(version: &str) -> Option<(u32, u32)> {
    let mut parts = version.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next().map_or(Some(0), |minor| minor.parse().ok())?;
    parts.next().is_none().then_some((major, minor))
}
