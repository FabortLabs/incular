//! What must outlive a run: one small file that only one process at a time
//! reads or writes.

use super::MAX_FAILED_STARTS;
use incular_package::Version;
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, TryLockError},
    io::{self, Write},
    ops::{Deref, DerefMut},
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Record {
    /// The installed app that all of this is about, where a user may have
    /// several. `None` where the system has one.
    pub installed: Option<PathBuf>,
    /// When the newest feed that was seen was signed.
    pub newest_feed: u64,
    /// An update that has not run long enough yet.
    pub trial: Option<Trial>,
    /// A package that the system installs once the app has ended.
    pub waiting: Option<Waiting>,
    /// The version to go back to.
    pub previous: Option<Version>,
    /// The newest version that failed or that the user left.
    pub refused: Option<Version>,
    /// The version that was just left, for [`Started`](crate::Started).
    pub left: Option<Version>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Trial {
    pub to: Version,
    pub from: Version,
    /// Starts that nothing confirmed.
    pub starts: u32,
    /// The new version is in place.
    pub replaced: bool,
}

impl Record {
    /// Forgets the package that waits, which the system did not install. When it
    /// was the way back from the `running` version, that stays open: the next
    /// start tries again, unless this version proves to work after all.
    pub fn drop_waiting(&mut self, running: Version) {
        let waiting = self.waiting.take();
        let is_way_back = self.left.take() == Some(running);
        self.trial = None;
        if let Some(waiting) = waiting.filter(|_| is_way_back) {
            self.previous = Some(waiting.version);
            self.trial = Some(Trial {
                to: running,
                from: waiting.version,
                starts: MAX_FAILED_STARTS,
                replaced: true,
            });
        }
    }

    /// Whether this is about the app at `path`. It moves along when the user
    /// moves the app.
    pub fn is_about(&self, path: Option<&Path>) -> bool {
        self.installed
            .as_deref()
            .is_none_or(|installed| Some(installed) == path || !installed.exists())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Waiting {
    pub version: Version,
    /// A start has handed it to the system.
    pub tried: bool,
}

impl Waiting {
    pub const fn new(version: Version) -> Self {
        Self {
            version,
            tried: false,
        }
    }
}

/// The [`Record`] and the right to change it.
#[derive(Debug)]
pub struct State {
    record: Record,
    path: PathBuf,
    _lock: File,
}

impl State {
    /// Waits for its turn, then reads `dir`. A file that nobody can read counts
    /// as none: the app must start.
    pub fn lock(dir: &Path) -> io::Result<Self> {
        let lock = open_lock(dir, "state.lock")?;
        lock.lock()?;
        let path = dir.join("state.json");
        let record = fs::read(&path)
            .ok()
            .and_then(|text| serde_json::from_slice(&text).ok())
            .unwrap_or_default();
        Ok(Self {
            record,
            path,
            _lock: lock,
        })
    }

    /// Replaces the file in one step, so that a crash leaves the old or the new
    /// one.
    pub fn save(&self) -> io::Result<()> {
        let next = self.path.with_extension("json.new");
        let mut file = File::create(&next)?;
        file.write_all(&serde_json::to_vec(&self.record)?)?;
        file.sync_all()?;
        fs::rename(next, &self.path)
    }
}

impl Deref for State {
    type Target = Record;

    fn deref(&self) -> &Record {
        &self.record
    }
}

impl DerefMut for State {
    fn deref_mut(&mut self) -> &mut Record {
        &mut self.record
    }
}

pub fn open_lock(dir: &Path, name: &str) -> io::Result<File> {
    fs::create_dir_all(dir)?;
    File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join(name))
}

/// Takes the lock `name` until the result is dropped or the process ends.
/// `None` when another process has it.
pub fn lock_file(dir: &Path, name: &str) -> io::Result<Option<File>> {
    let file = open_lock(dir, name)?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(error)) => Err(error),
    }
}

/// Deletes a file or a directory with all it holds. Follows no link.
pub fn remove(path: &Path) -> io::Result<()> {
    if fs::symlink_metadata(path)?.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}
