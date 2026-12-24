//! `registry.lock`: which components are installed, and what their files
//! were like then.

use super::RegistryError;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, fmt::Write as _, fs, io, path::Path};

/// The lock file's name, in the component directory.
pub const FILE_NAME: &str = "registry.lock";
const VERSION: u32 = 1;
const HEADER: &str = "\
# Written by `cargo incular`. Keep it in version control: it tells
# `cargo incular update` which components you have changed.
";

/// The installed components by name.
#[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Lock {
    version: u32,
    #[serde(default)]
    pub components: BTreeMap<String, Component>,
}

/// One installed component.
#[derive(Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct Component {
    /// The digest of each file as the registry had it.
    pub files: BTreeMap<String, String>,
}

impl Default for Lock {
    fn default() -> Self {
        Self {
            version: VERSION,
            components: BTreeMap::new(),
        }
    }
}

impl Lock {
    /// Reads the lock file in `dir`; an empty lock when there is none.
    pub fn load(dir: &Path) -> Result<Self, RegistryError> {
        let path = dir.join(FILE_NAME);
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(source) => return Err(RegistryError::Read { path, source }),
        };
        match toml::from_str::<Self>(&text) {
            Ok(lock) if lock.version == VERSION => Ok(lock),
            Ok(lock) => Err(RegistryError::LockVersion {
                path,
                found: lock.version,
            }),
            Err(source) => Err(RegistryError::ReadLock { path, source }),
        }
    }

    pub fn save(&self, dir: &Path) -> Result<(), RegistryError> {
        let text = toml::to_string(self).map_err(RegistryError::EncodeLock)?;
        super::write(&dir.join(FILE_NAME), &format!("{HEADER}\n{text}"))
    }

    /// The digest `file` of `component` was installed with.
    #[must_use]
    pub fn digest(&self, component: &str, file: &str) -> Option<&str> {
        let component = self.components.get(component)?;
        component.files.get(file).map(String::as_str)
    }

    pub fn record(&mut self, component: &str, file: &str, digest: &str) {
        self.components
            .entry(component.to_owned())
            .or_default()
            .files
            .insert(file.to_owned(), digest.to_owned());
    }
}

/// The digest of a text in lowercase hexadecimal. Line endings don't count,
/// because Git may change them on checkout.
#[must_use]
pub fn digest(text: &str) -> String {
    let mut hex = String::with_capacity(64);
    for byte in Sha256::digest(text.replace("\r\n", "\n")) {
        // Writing to a string cannot fail.
        let _ = write!(hex, "{byte:02x}");
    }
    hex
}
