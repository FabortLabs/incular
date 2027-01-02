//! The files that crates embed with `include_bytes!` and its like.
//!
//! Beside each library the compiler lists the files it read. Those that are
//! in the finished program, byte for byte, are what the app carries.

use super::report::File;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

/// Smaller files don't decide what an app weighs.
const SMALLEST: u64 = 4 * 1024;

/// Files that the app's crates read while they were compiled, each with the
/// crate's name.
#[derive(Debug, Default)]
pub struct EmbeddedFiles {
    files: BTreeMap<PathBuf, String>,
}

impl EmbeddedFiles {
    /// Reads the compiler's lists in `libraries`, where Cargo keeps what it
    /// built with one profile. Paths in them start at `workspace_root`.
    #[must_use]
    pub fn find(libraries: &Path, workspace_root: &Path) -> Self {
        // `build/<package>/<hash>/out`, and `deps` before Cargo 1.91.
        let hashes = subdirectories(&libraries.join("build"))
            .into_iter()
            .flat_map(|package| subdirectories(&package));
        let dirs = hashes
            .map(|dir| dir.join("out"))
            .chain([libraries.join("deps"), libraries.join("examples")]);
        let mut files = BTreeMap::new();
        for list in dirs.flat_map(|dir| children(&dir)) {
            let Some(name) = crate_name(&list) else {
                continue;
            };
            let Ok(text) = fs::read_to_string(&list) else {
                continue;
            };
            for file in Self::listed(&text) {
                files
                    .entry(workspace_root.join(file))
                    .or_insert_with(|| name.to_owned());
            }
        }
        Self { files }
    }

    /// The files of a list other than Rust's sources: `target: file file`,
    /// where `\ ` is a space in a path.
    pub fn listed(list: &str) -> impl Iterator<Item = PathBuf> {
        let files = list
            .lines()
            .next()
            .and_then(|line| line.split_once(": "))
            .map_or("", |(_, files)| files);
        files
            .replace("\\ ", "\0")
            .split(' ')
            .filter(|file| !file.is_empty())
            .map(|file| PathBuf::from(file.replace('\0', " ")))
            .filter(|file| file.extension().is_none_or(|extension| extension != "rs"))
            .collect::<Vec<_>>()
            .into_iter()
    }

    /// Those that are in `program`, with where they start, largest first.
    #[must_use]
    pub fn in_program(&self, program: &[u8]) -> Vec<(usize, File)> {
        let mut found: BTreeMap<usize, File> = BTreeMap::new();
        for (path, crate_name) in &self.files {
            if fs::metadata(path).map_or(0, |file| file.len()) < SMALLEST {
                continue;
            }
            let Ok(contents) = fs::read(path) else {
                continue;
            };
            let Some(start) = memchr::memmem::find(program, &contents) else {
                continue;
            };
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            // An older build leaves another copy of a generated file.
            found.entry(start).or_insert_with(|| File {
                crate_name: crate_name.clone(),
                name: name.into_owned(),
                size: contents.len() as u64,
            });
        }
        let mut found: Vec<_> = found.into_iter().collect();
        found.sort_by_key(|(_, file)| std::cmp::Reverse(file.size));
        found
    }
}

/// The crate that the compiler's list `<crate>-<hash>.d` is of. Build scripts
/// put nothing in the app themselves.
fn crate_name(list: &Path) -> Option<&str> {
    if list.extension()? != "d" {
        return None;
    }
    let stem = list.file_stem()?.to_str()?;
    let name = stem.rsplit_once('-').map_or(stem, |(name, _)| name);
    (!name.starts_with("build_script_")).then_some(name)
}

fn children(dir: &Path) -> Vec<PathBuf> {
    let entries = fs::read_dir(dir).into_iter().flatten().flatten();
    entries.map(|entry| entry.path()).collect()
}

fn subdirectories(dir: &Path) -> Vec<PathBuf> {
    let mut children = children(dir);
    children.retain(|path| path.is_dir());
    children
}
