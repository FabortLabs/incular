//! What installing does to each file.

use super::{
    lock,
    source::{File, Item},
};
use std::path::PathBuf;

/// What to do with one file of an item.
#[derive(Debug)]
pub struct Plan<'a> {
    pub item: &'a Item,
    pub file: &'a File,
    pub path: PathBuf,
    pub change: Change,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Change {
    /// There is no such file yet.
    Add,
    /// The file is as it was installed, or may be overwritten.
    Update,
    /// The file is what the registry has.
    Same,
    /// The app changed the file, and the registry did not.
    Yours,
    /// Both changed the file: the app's stays.
    Keep,
    /// A different file that did not come from the registry.
    Untracked,
}

impl Change {
    /// Whether the app has the registry's version afterwards. A kept file
    /// stays recorded as it was installed, so the next update knows that the
    /// registry's changes are still not in it.
    #[must_use]
    pub const fn records(self) -> bool {
        matches!(self, Self::Add | Self::Update | Self::Same)
    }
}

/// Decides from the file's text now, if it exists, and the digest it was
/// `installed` with, if it was.
#[must_use]
pub fn decide(
    current: Option<&str>,
    installed: Option<&str>,
    new: &File,
    overwrite: bool,
) -> Change {
    let Some(current) = current else {
        return Change::Add;
    };
    let current = lock::digest(current);
    match installed {
        _ if current == new.sha256 => Change::Same,
        _ if overwrite => Change::Update,
        Some(installed) if installed == current => Change::Update,
        Some(installed) if installed == new.sha256 => Change::Yours,
        Some(_) => Change::Keep,
        None => Change::Untracked,
    }
}
