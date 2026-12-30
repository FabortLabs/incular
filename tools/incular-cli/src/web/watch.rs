//! The files an app is built from, and whether they changed. Cargo lists the
//! sources of each build, with the app's local crates and `include_bytes!`
//! files, so looking at those few files now and then is enough.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

const INTERVAL: Duration = Duration::from_millis(300);

/// When a file was last changed and its size; `None` when there is no file.
type Stamp = Option<(SystemTime, u64)>;

/// The files as they were when last looked at.
#[derive(Debug, Default)]
pub struct Watch {
    seen: BTreeMap<PathBuf, Stamp>,
}

impl Watch {
    /// Watches `files` instead of the ones before. A file that was watched
    /// already keeps its stamp, so a change made during a build still counts.
    pub fn set_files(&mut self, files: impl IntoIterator<Item = PathBuf>) {
        let mut seen = BTreeMap::new();
        for file in files {
            // Named twice, it must not get a new stamp the second time.
            if seen.contains_key(&file) {
                continue;
            }
            let stamp = self.seen.remove(&file).unwrap_or_else(|| stamp(&file));
            seen.insert(file, stamp);
        }
        self.seen = seen;
    }

    /// Whether a file changed, appeared or went since the last look.
    pub fn changed(&mut self) -> bool {
        let mut changed = false;
        for (file, seen) in &mut self.seen {
            let now = stamp(file);
            changed |= *seen != now;
            *seen = now;
        }
        changed
    }

    /// Blocks until a file changes, and then until none has for a moment:
    /// editors and formatters write a file more than once.
    pub fn wait(&mut self) {
        while !self.changed() {
            std::thread::sleep(INTERVAL);
        }
        loop {
            std::thread::sleep(INTERVAL / 3);
            if !self.changed() {
                return;
            }
        }
    }
}

fn stamp(file: &Path) -> Stamp {
    let metadata = std::fs::metadata(file).ok()?;
    Some((metadata.modified().ok()?, metadata.len()))
}

/// The sources in a `.d` file, which Cargo writes beside what it builds:
/// `<output>: <source> <source>…`, with `\` before spaces in names.
#[must_use]
pub fn sources(dep_info: &str) -> Vec<PathBuf> {
    let line = dep_info.lines().next().unwrap_or_default();
    let Some((_, list)) = line.split_once(": ") else {
        return Vec::new();
    };
    let mut files = Vec::new();
    let mut name = String::new();
    let mut characters = list.chars().peekable();
    while let Some(character) = characters.next() {
        match character {
            '\\' if characters.peek() == Some(&' ') => {
                name.push(' ');
                characters.next();
            }
            ' ' => files.push(PathBuf::from(std::mem::take(&mut name))),
            other => name.push(other),
        }
    }
    files.push(PathBuf::from(name));
    files.retain(|name| !name.as_os_str().is_empty());
    files
}

/// `dir` and every file and directory under it, without following links. A
/// directory's stamp changes when a file is added to it.
#[must_use]
pub fn tree(dir: &Path) -> Vec<PathBuf> {
    let mut found = vec![dir.to_path_buf()];
    let mut directories = vec![dir.to_path_buf()];
    while let Some(directory) = directories.pop() {
        let entries = std::fs::read_dir(directory).into_iter().flatten().flatten();
        for entry in entries {
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                directories.push(entry.path());
            }
            found.push(entry.path());
        }
    }
    found
}
