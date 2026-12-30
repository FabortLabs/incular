//! `cargo incular test`: `cargo test`, then what became of the pictures that
//! `incular::testing::assert_matches_image` compared. The tests write that to
//! a file as they run.

use crate::{cli::TestArgs, project::TestPackage};
use anyhow::{Context, Result, bail};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    path::{Path, PathBuf},
};

/// Tells the tests to save pictures. `incular-testing` reads both.
const UPDATE: &str = "INCULAR_UPDATE_PICTURES";
const LOG: &str = "INCULAR_PICTURE_LOG";

/// Runs the package's tests.
pub fn run(args: &TestArgs) -> Result<()> {
    let package = TestPackage::find(&args.selection())?;
    let directory = package.target_dir.join("incular").join("pictures");
    std::fs::create_dir_all(&directory)
        .with_context(|| format!("cannot create {}", directory.display()))?;
    let log = directory.join(format!("{}-{}.log", package.name, std::process::id()));
    let mut command = package.cargo_test();
    if args.release {
        command.arg("--release");
    }
    if !args.features.is_empty() {
        command.arg("--features").arg(args.features.join(","));
    }
    // One run lists every picture that changed, not those of the first test
    // binary that fails.
    command.arg("--no-fail-fast").args(&args.filter);
    if !args.args.is_empty() {
        command.arg("--").args(&args.args);
    }
    command
        .env(LOG, &log)
        .env(UPDATE, if args.update { "1" } else { "0" });
    let status = command.status().context("cannot start cargo test")?;
    let lines = std::fs::read_to_string(&log).unwrap_or_default();
    let _ = std::fs::remove_file(&log);
    let mut pictures = Pictures::parse(&lines);
    // Only a complete run has compared every picture.
    if status.success() && args.filter.is_none() && args.args.is_empty() {
        pictures.find_unused(&package.dir.join("tests/pictures"))?;
    }
    let base = std::env::current_dir().unwrap_or_default();
    print!("{}", pictures.summary(&base));
    if !status.success() {
        bail!("the tests failed ({status})");
    }
    Ok(())
}

/// What became of each picture in one run.
#[derive(Debug, Default)]
pub struct Pictures {
    checked: BTreeMap<PathBuf, Check>,
    unused: BTreeSet<PathBuf>,
}

/// Later ones say more, and win when a run checks a picture twice.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Check {
    Matched,
    Updated,
    Added,
    /// With the picture that shows why.
    Failed(PathBuf),
}

impl Pictures {
    /// Reads the lines the tests wrote: an outcome, the saved picture and a
    /// picture to look at, with tabs between them.
    #[must_use]
    pub fn parse(lines: &str) -> Self {
        let mut pictures = Self::default();
        for line in lines.lines() {
            let mut fields = line.split('\t');
            let (Some(outcome), Some(path)) = (fields.next(), fields.next()) else {
                continue;
            };
            let check = match outcome {
                "matched" => Check::Matched,
                "updated" => Check::Updated,
                "added" => Check::Added,
                "failed" => Check::Failed(fields.next().unwrap_or_default().into()),
                // From a newer version of the crate.
                _ => continue,
            };
            pictures
                .checked
                .entry(path.into())
                .and_modify(|known| *known = known.clone().max(check.clone()))
                .or_insert(check);
        }
        pictures
    }

    /// Finds pictures that no test compared: all below `usual`, where a package
    /// keeps them, and those beside a checked one.
    pub fn find_unused(&mut self, usual: &Path) -> Result<()> {
        let mut found = BTreeSet::new();
        if usual.is_dir() {
            pictures_in(usual, true, &mut found)?;
        }
        let directories: BTreeSet<&Path> = self
            .checked
            .keys()
            .filter_map(|path| path.parent())
            .collect();
        for directory in directories {
            pictures_in(directory, false, &mut found)?;
        }
        found.retain(|path| !self.checked.contains_key(path));
        self.unused = found;
        Ok(())
    }

    /// What to tell the user, with paths from `base`. Empty when no test
    /// compared a picture.
    #[must_use]
    pub fn summary(&self, base: &Path) -> String {
        use fmt::Write as _;

        if self.checked.is_empty() && self.unused.is_empty() {
            return String::new();
        }
        let shown = |path: &Path| {
            path.strip_prefix(base)
                .unwrap_or(path)
                .display()
                .to_string()
        };
        let mut text = String::from("\n");
        let (mut matched, mut saved) = (0, 0);
        let mut failed = false;
        for (path, check) in &self.checked {
            let path = shown(path);
            let _ = match check {
                Check::Matched => {
                    matched += 1;
                    Ok(())
                }
                Check::Updated => {
                    saved += 1;
                    writeln!(text, "updated  {path}")
                }
                Check::Added => {
                    saved += 1;
                    writeln!(text, "added    {path}")
                }
                Check::Failed(look_at) => {
                    failed = true;
                    writeln!(text, "changed  {path}\n         see {}", shown(look_at))
                }
            };
        }
        for path in &self.unused {
            let _ = writeln!(text, "unused   {}", shown(path));
        }
        let total = self.checked.len();
        let _ = if saved == 0 {
            writeln!(text, "{matched} of {total} pictures match")
        } else {
            writeln!(text, "{matched} of {total} pictures matched; {saved} saved")
        };
        if failed {
            text.push_str("Accept the changes with `cargo incular test --update`\n");
        }
        text
    }
}

fn pictures_in(directory: &Path, recursive: bool, found: &mut BTreeSet<PathBuf>) -> Result<()> {
    let entries = std::fs::read_dir(directory)
        .with_context(|| format!("cannot read {}", directory.display()))?;
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            if recursive {
                pictures_in(&path, true, found)?;
            }
        } else if path.extension().is_some_and(|extension| extension == "png") {
            found.insert(path);
        }
    }
    Ok(())
}
