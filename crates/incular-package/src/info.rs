use crate::{Version, VersionError};
use serde::{Deserialize, Serialize};
use std::fmt;

/// `incular-package.json`, which `cargo incular package` puts in every
/// package: beside the executable, or in `Contents/Resources` on macOS.
/// Builds that no package holds have none.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackageInfo {
    /// `app.id` of `Incular.toml`.
    pub id: String,
    /// `app.version`.
    pub version: String,
    /// `app.build`.
    pub build: u32,
    pub format: PackageFormat,
    /// `[updates]`. Without it the app does not update itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updates: Option<UpdateSource>,
}

impl PackageInfo {
    pub const FILE_NAME: &str = "incular-package.json";

    /// The version and build.
    ///
    /// # Errors
    ///
    /// When `version` is not one to three numbers.
    pub fn version(&self) -> Result<Version, VersionError> {
        Version::new(&self.version, self.build)
    }
}

/// What kind of package holds the app.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PackageFormat {
    /// Windows' app package.
    Msix,
    /// A macOS app bundle, from a disk image or an archive.
    App,
    /// One file that runs on most Linux systems.
    AppImage,
    /// A Linux app that Flatpak installs and updates.
    Flatpak,
}

impl PackageFormat {
    /// As in `incular-package.json` and in the feed's keys.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Msix => "msix",
            Self::App => "app",
            Self::AppImage => "appimage",
            Self::Flatpak => "flatpak",
        }
    }

    /// The system it is for, as `std::env::consts::OS` names it.
    #[must_use]
    pub const fn os(self) -> &'static str {
        match self {
            Self::Msix => "windows",
            Self::App => "macos",
            Self::AppImage | Self::Flatpak => "linux",
        }
    }
}

impl fmt::Display for PackageFormat {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.name())
    }
}

/// `[updates]` of `Incular.toml`: where the app finds its feed, and whose
/// signature it trusts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct UpdateSource {
    /// The feed's `https` address.
    pub url: String,
    /// Ed25519 public keys in base64. A signature by any of them counts, so a
    /// new key can take over from an old one.
    pub public_keys: Vec<String>,
}
