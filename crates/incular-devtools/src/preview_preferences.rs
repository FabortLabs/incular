//! Durable settings shared between launches of a widget-preview host.

use std::{
    collections::BTreeMap,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

use serde_json::Value;

/// A file-backed preference snapshot for one preview-host session.
///
/// The caller chooses an application-data path outside generated scaffold
/// files, so refreshes of the project do not erase user settings.
pub struct PreviewPreferences {
    path: PathBuf,
    values: BTreeMap<String, Value>,
}

impl PreviewPreferences {
    /// Creates an empty file on first use and loads any existing settings.
    /// Invalid JSON is treated as an empty snapshot.
    pub fn open(path: impl Into<PathBuf>) -> io::Result<Self> {
        let path = path.into();
        let parent = preference_parent(&path);
        fs::create_dir_all(parent)?;
        fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)?;
        let mut store = Self {
            path,
            values: BTreeMap::new(),
        };
        store.reload()?;
        Ok(store)
    }

    /// Returns the durable file used by this preview session.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Reloads settings written by a previous preview session.
    pub fn reload(&mut self) -> io::Result<()> {
        let bytes = fs::read(&self.path)?;
        self.values = serde_json::from_slice(&bytes).unwrap_or_default();
        self.values.retain(|_, value| !value.is_null());
        Ok(())
    }

    /// Reads the current value, or returns none for an unset key.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.values.get(key).filter(|value| !value.is_null())
    }

    /// Reads a boolean flag, or the supplied default when it is absent.
    /// An existing non-boolean is a type error, not an unset flag.
    pub fn get_flag(&self, key: &str, default: bool) -> io::Result<bool> {
        match self.get(key) {
            None => Ok(default),
            Some(Value::Bool(value)) => Ok(*value),
            Some(_) => Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("preview preference {key:?} is not a boolean"),
            )),
        }
    }

    /// Sets, replaces, or removes one setting, atomically updates the file,
    /// and reports whether anything changed. Null removes the entry.
    pub fn set(&mut self, key: impl Into<String>, value: Option<Value>) -> io::Result<bool> {
        let key = key.into();
        let value = value.filter(|value| !value.is_null());
        if self.get(&key) == value.as_ref() {
            return Ok(false);
        }
        let mut next = self.values.clone();
        if let Some(value) = value {
            next.insert(key, value);
        } else {
            next.remove(&key);
        }

        let mut staged = tempfile::NamedTempFile::new_in(preference_parent(&self.path))?;
        serde_json::to_writer_pretty(&mut staged, &next).map_err(io::Error::other)?;
        staged.write_all(b"\n")?;
        staged.as_file().sync_all()?;
        staged.persist(&self.path).map_err(|error| error.error)?;
        self.values = next;
        Ok(true)
    }
}

fn preference_parent(path: &Path) -> &Path {
    path.parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
}
