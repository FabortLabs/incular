use serde::{Deserialize, Serialize};
use std::{fmt, str::FromStr};

/// `app.version` and `app.build`, in the order in which one follows another:
/// `1.2` equals `1.2.0`, and the build decides between equal versions.
///
/// As text it is `1.2.0+5`.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(try_from = "String", into = "String")]
pub struct Version {
    numbers: [u64; 3],
    build: u32,
}

/// The text is not one to three numbers with dots between them.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{0:?} is not a version like \"1.2.0\"")]
pub struct VersionError(String);

impl Version {
    /// `version` is one to three numbers, as in `Incular.toml`.
    ///
    /// # Errors
    ///
    /// When it is anything else.
    pub fn new(version: &str, build: u32) -> Result<Self, VersionError> {
        let error = || VersionError(version.to_owned());
        let mut numbers = [0; 3];
        for (index, part) in version.split('.').enumerate() {
            let digits = part.bytes().all(|byte| byte.is_ascii_digit());
            let slot = numbers.get_mut(index).filter(|_| digits);
            *slot.ok_or_else(error)? = part.parse().map_err(|_| error())?;
        }
        Ok(Self { numbers, build })
    }

    /// Without the build, as users know it: `1.2.0`.
    #[must_use]
    pub fn number(self) -> String {
        let [major, minor, patch] = self.numbers;
        format!("{major}.{minor}.{patch}")
    }

    #[must_use]
    pub const fn build(self) -> u32 {
        self.build
    }
}

impl fmt::Display for Version {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}+{}", self.number(), self.build)
    }
}

impl FromStr for Version {
    type Err = VersionError;

    fn from_str(text: &str) -> Result<Self, VersionError> {
        let (version, build) = text.split_once('+').unwrap_or((text, "0"));
        let build = build.parse().map_err(|_| VersionError(text.to_owned()))?;
        Self::new(version, build)
    }
}

impl TryFrom<String> for Version {
    type Error = VersionError;

    fn try_from(text: String) -> Result<Self, VersionError> {
        text.parse()
    }
}

impl From<Version> for String {
    fn from(version: Version) -> Self {
        version.to_string()
    }
}
