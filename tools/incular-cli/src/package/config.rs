//! `[package]` in `Incular.toml`: what installers say about the app, and how
//! they are signed.

use crate::config::{PlistValue, is_word};
use anyhow::{Result, bail};
use serde::Deserialize;
use std::{collections::BTreeMap, path::PathBuf};

/// `[package]`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct PackageConfig {
    /// A square PNG of at least 512 pixels, relative to `Incular.toml`.
    pub icon: Option<PathBuf>,
    /// One line about the app [default: the package's description].
    pub description: Option<String>,
    /// Who makes the app, as people know them [default: the app's name].
    pub publisher: Option<String>,
    /// Where menus list the app [default: Utility].
    pub category: Category,
    pub windows: WindowsPackage,
    pub macos: MacosPackage,
    pub linux: LinuxPackage,
}

/// `[package.windows]`. Values that start with `$` name an environment
/// variable, in every table here.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
pub struct WindowsPackage {
    /// The package's name to Windows [default: the app id, each `_` as `-`].
    /// The Microsoft Store assigns one.
    pub identity: Option<String>,
    /// The subject of the signing certificate, like `CN=Example Ltd`, or the
    /// publisher id that the Microsoft Store assigns.
    pub publisher: Option<String>,
    pub signing: Option<WindowsSigning>,
}

/// `[package.windows] signing`: one of its three ways.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(
    deny_unknown_fields,
    untagged,
    expecting = "package.windows.signing takes one of { certificate = \"file.pfx\" }, { thumbprint = \"…\" } and { command = [\"tool\", \"{file}\"] }"
)]
pub enum WindowsSigning {
    /// A `.pfx` file, relative to `Incular.toml`.
    Certificate { certificate: String },
    /// A certificate in the user's store, such as one on a hardware token, by
    /// its SHA-1 thumbprint.
    Thumbprint { thumbprint: String },
    /// Another signing tool and its arguments, for a key in the cloud.
    /// `{file}` stands for the package.
    Command { command: Vec<String> },
}

/// `[package.macos]`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
pub struct MacosPackage {
    /// The oldest macOS the app runs on [default: 11.0].
    pub minimum_version: Option<String>,
    /// The certificate in the keychain that signs the app, like
    /// `Developer ID Application: Example Ltd (AB12CD34EF)`.
    pub identity: Option<String>,
    /// The keychain profile `notarytool store-credentials` made.
    pub notary_profile: Option<String>,
    /// Entitlements beside those `[permissions]` needs.
    pub entitlements: BTreeMap<String, PlistValue>,
}

/// `[package.linux]`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
pub struct LinuxPackage {
    /// The version of `org.freedesktop.Platform` a Flatpak runs on.
    pub flatpak_runtime: Option<String>,
    /// `flatpak build-finish` options, like `--filesystem=xdg-documents`.
    pub flatpak_permissions: Vec<String>,
}

/// Where app menus put the app: freedesktop.org's main categories.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq)]
pub enum Category {
    Audio,
    AudioVideo,
    Development,
    Education,
    Game,
    Graphics,
    Network,
    Office,
    Science,
    Settings,
    System,
    #[default]
    Utility,
    Video,
}

impl Category {
    /// A desktop entry's `Categories`.
    #[must_use]
    pub const fn freedesktop(self) -> &'static str {
        match self {
            Self::Audio => "AudioVideo;Audio;",
            Self::AudioVideo => "AudioVideo;",
            Self::Development => "Development;",
            Self::Education => "Education;",
            Self::Game => "Game;",
            Self::Graphics => "Graphics;",
            Self::Network => "Network;",
            Self::Office => "Office;",
            Self::Science => "Science;",
            Self::Settings => "Settings;",
            Self::System => "System;",
            Self::Utility => "Utility;",
            Self::Video => "AudioVideo;Video;",
        }
    }

    /// The nearest `LSApplicationCategoryType`.
    #[must_use]
    pub const fn apple(self) -> &'static str {
        match self {
            Self::Audio => "public.app-category.music",
            Self::AudioVideo => "public.app-category.entertainment",
            Self::Development => "public.app-category.developer-tools",
            Self::Education | Self::Science => "public.app-category.education",
            Self::Game => "public.app-category.games",
            Self::Graphics => "public.app-category.graphics-design",
            Self::Office => "public.app-category.productivity",
            Self::Network | Self::Settings | Self::System | Self::Utility => {
                "public.app-category.utilities"
            }
            Self::Video => "public.app-category.video",
        }
    }
}

impl PackageConfig {
    pub(crate) fn validate(&self) -> Result<()> {
        let one_line = |text: &str| !text.trim().is_empty() && !text.contains(char::is_control);
        for (key, text) in [
            ("description", &self.description),
            ("publisher", &self.publisher),
            ("windows.publisher", &self.windows.publisher),
            ("macos.identity", &self.macos.identity),
            ("macos.notary-profile", &self.macos.notary_profile),
        ] {
            if text.as_deref().is_some_and(|text| !one_line(text)) {
                bail!("package.{key} must be non-empty text on one line");
            }
        }
        if let Some(name) = &self.windows.identity
            && !(is_windows_identity(name) || name.starts_with('$'))
        {
            bail!("package.windows.identity: {name:?} must be 3 to 50 letters, digits, . and -");
        }
        if let Some(WindowsSigning::Command { command }) = &self.windows.signing
            && !command.iter().skip(1).any(|part| part.contains("{file}"))
        {
            bail!(
                "package.windows.signing: the command needs the argument \"{{file}}\", which \
                 stands for the package"
            );
        }
        if let Some(version) = &self.macos.minimum_version
            && crate::config::parse_os_version(version).is_none()
        {
            bail!("package.macos.minimum-version: {version:?} is not a version like \"12.0\"");
        }
        if self.macos.notary_profile.is_some() && self.macos.identity.is_none() {
            bail!("package.macos.notary-profile needs an identity too: Apple checks signed apps");
        }
        if let Some(option) = self
            .linux
            .flatpak_permissions
            .iter()
            .find(|option| !option.starts_with("--"))
        {
            bail!(
                "package.linux.flatpak-permissions: {option:?} is not an option like \
                 \"--filesystem=xdg-documents\""
            );
        }
        if let Some(runtime) = &self.linux.flatpak_runtime
            && !is_word(runtime, ".")
        {
            bail!("package.linux.flatpak-runtime: {runtime:?} is not a version like \"25.08\"");
        }
        Ok(())
    }
}

/// What Windows takes as a package's name.
pub(crate) fn is_windows_identity(name: &str) -> bool {
    (3..=50).contains(&name.len()) && is_word(name, ".-")
}
