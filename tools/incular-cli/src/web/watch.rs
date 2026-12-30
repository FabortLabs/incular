//! The files an app is built from, and whether they changed. Cargo lists the
//! sources of each build, with the app's local crates and `include_bytes!`
//! files, so looking at those files and their directories now and then is
//! enough.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

const INTERVAL: Duration = Duration::from_millis(300);

/// When a file was last changed and its size; `None` when there is no file.
type Stamp = Option<(SystemTime, u64)>;

/// What to watch.
#[derive(Clone, Debug)]
pub struct Inputs {
    /// Files that a build read.
    pub files: BTreeSet<PathBuf>,
    /// Directories where every `.rs` file counts, new ones too: Cargo lists a
    /// file only once a build with it worked.
    pub sources: BTreeSet<PathBuf>,
    /// The directories of the app and its local crates. What a failed build
    /// lacked may appear anywhere in them.
    pub crates: BTreeSet<PathBuf>,
    /// Directories where every file counts.
    pub whole: BTreeSet<PathBuf>,
    /// Never looked into: Cargo's target directory.
    pub ignored: PathBuf,
}

impl Inputs {
    /// Whether [`Self::look`] would find `file`, or miss it.
    fn covers(&self, file: &Path) -> bool {
        self.files.contains(file)
            || is_in(file, &self.whole)
            || is_in(file, &self.sources)
            || is_in(file, &self.crates)
    }

    /// Every file, whether it counts or not, as it is now.
    fn look(&self) -> BTreeMap<PathBuf, Stamp> {
        let sources = outermost(self.sources.union(&self.crates));
        let sources = sources.into_iter().flat_map(|root| {
            files(root, |directory| {
                directory == self.ignored || (directory != root && is_private(directory))
            })
        });
        let whole = outermost(&self.whole);
        let whole = whole.into_iter().flat_map(|root| files(root, |_| false));
        self.files
            .iter()
            .cloned()
            .chain(sources)
            .chain(whole)
            .map(|file| {
                let stamp = stamp(&file);
                (file, stamp)
            })
            .collect()
    }
}

/// Those of `directories`, which are in order, that are not in another of them.
fn outermost<'a>(directories: impl IntoIterator<Item = &'a PathBuf>) -> Vec<&'a Path> {
    // A directory comes before those in it.
    let mut roots: Vec<&Path> = Vec::new();
    for directory in directories {
        if !roots.iter().any(|root| directory.starts_with(root)) {
            roots.push(directory);
        }
    }
    roots
}

fn is_in(file: &Path, directories: &BTreeSet<PathBuf>) -> bool {
    file.ancestors()
        .any(|directory| directories.contains(directory))
}

/// The inputs as they were when last looked at.
#[derive(Debug)]
pub struct Watch {
    inputs: Inputs,
    /// Whether the last build failed. Nobody knows which file it lacked, so
    /// then any new one counts. One that was there and only changed does not:
    /// it may be the log that this command writes, which grows with each build.
    failed: bool,
    /// Files that counted for being new, whose later changes count too.
    added: BTreeSet<PathBuf>,
    seen: BTreeMap<PathBuf, Stamp>,
}

impl Watch {
    /// Watches `inputs` from now on.
    #[must_use]
    pub fn new(inputs: Inputs) -> Self {
        Self {
            seen: inputs.look(),
            inputs,
            failed: false,
            added: BTreeSet::new(),
        }
    }

    /// Watches `inputs` instead of the ones before, after a build that worked
    /// or `failed`. What was watched already keeps its stamp, so a change made
    /// during the build still counts.
    pub fn set(&mut self, inputs: Inputs, failed: bool) {
        let before = std::mem::replace(&mut self.inputs, inputs);
        self.failed = failed;
        if !failed {
            self.added.clear();
        }
        self.seen.retain(|file, _| self.inputs.covers(file));
        for (file, stamp) in self.inputs.look() {
            if !before.covers(&file) {
                self.seen.insert(file, stamp);
            }
        }
    }

    /// Whether a file changed, appeared or went since the last look.
    pub fn changed(&mut self) -> bool {
        let now = self.inputs.look();
        let mut changed = false;
        for file in self.seen.keys().chain(now.keys()) {
            let before = self.seen.get(file).copied().flatten();
            let after = now.get(file).copied().flatten();
            if before == after {
                continue;
            }
            if self.failed && before.is_none() && !is_log(file) {
                self.added.insert(file.clone());
            }
            let is_source = file.extension().is_some_and(|extension| extension == "rs");
            changed |= self.inputs.files.contains(file)
                || is_in(file, &self.inputs.whole)
                || self.added.contains(file)
                || is_source && (self.failed || is_in(file, &self.inputs.sources));
        }
        self.seen = now;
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

/// Files that builds and tools write, and no build reads.
fn is_log(file: &Path) -> bool {
    file.extension()
        .is_some_and(|extension| extension == "log" || extension == "lock")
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

/// Every file under `directory`, without following links or looking into the
/// directories that `skip` picks.
#[must_use]
pub fn files(directory: &Path, skip: impl Fn(&Path) -> bool) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut directories = vec![directory.to_path_buf()];
    while let Some(directory) = directories.pop() {
        if skip(&directory) {
            continue;
        }
        let entries = std::fs::read_dir(directory).into_iter().flatten().flatten();
        for entry in entries {
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                directories.push(entry.path());
            } else {
                found.push(entry.path());
            }
        }
    }
    found
}

/// Whether a tool keeps `directory` for itself: hidden ones, `node_modules`
/// and those tagged as caches, like Cargo's.
fn is_private(directory: &Path) -> bool {
    directory
        .file_name()
        .is_some_and(|name| name == "node_modules" || name.to_string_lossy().starts_with('.'))
        || directory.join("CACHEDIR.TAG").is_file()
}
