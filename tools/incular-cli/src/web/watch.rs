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
    /// Directories where a new `.rs` file is a change too: Cargo lists a file
    /// only once a build with it worked.
    pub sources: BTreeSet<PathBuf>,
    /// Directories where every file counts.
    pub whole: BTreeSet<PathBuf>,
    /// Never looked into: Cargo's target directory.
    pub ignored: PathBuf,
}

impl Inputs {
    fn counts(&self, file: &Path) -> bool {
        self.files.contains(file)
            || file.extension().is_some_and(|extension| extension == "rs")
            || file.ancestors().any(|path| self.whole.contains(path))
    }

    /// Whether [`Self::look`] would find `file`, or miss it.
    fn covers(&self, file: &Path) -> bool {
        self.files.contains(file)
            || file
                .ancestors()
                .any(|path| self.whole.contains(path) || self.sources.contains(path))
    }

    /// Every file, whether it counts or not, as it is now.
    fn look(&self) -> BTreeMap<PathBuf, Stamp> {
        let sources = outermost(&self.sources).into_iter().flat_map(|root| {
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

/// Those of `directories` that are not in another of them.
fn outermost(directories: &BTreeSet<PathBuf>) -> Vec<&Path> {
    // A directory comes before those in it.
    let mut roots: Vec<&Path> = Vec::new();
    for directory in directories {
        if !roots.iter().any(|root| directory.starts_with(root)) {
            roots.push(directory);
        }
    }
    roots
}

/// The inputs as they were when last looked at.
#[derive(Debug)]
pub struct Watch {
    inputs: Inputs,
    /// Whether any new or changed file counts.
    any: bool,
    seen: BTreeMap<PathBuf, Stamp>,
}

impl Watch {
    /// Watches `inputs` from now on.
    #[must_use]
    pub fn new(inputs: Inputs) -> Self {
        Self {
            seen: inputs.look(),
            inputs,
            any: false,
        }
    }

    /// Watches `inputs` instead of the ones before. With `any`, a file of any
    /// kind in their directories counts: after a build that failed, nobody
    /// knows which file it lacked. What was watched already keeps its stamp, so
    /// a change made during a build still counts.
    pub fn set(&mut self, inputs: Inputs, any: bool) {
        let before = std::mem::replace(&mut self.inputs, inputs);
        self.any = any;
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
        let differs = |file: &PathBuf| {
            let (before, after) = (self.seen.get(file), now.get(file));
            before.copied().flatten() != after.copied().flatten()
        };
        let changed = self
            .seen
            .keys()
            .chain(now.keys())
            .any(|file| (self.any || self.inputs.counts(file)) && differs(file));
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
