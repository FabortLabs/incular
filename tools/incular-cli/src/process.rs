//! Running external tools, and writing generated files, with readable
//! failures.

use anyhow::{Context, Result, bail};
use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

/// Runs `command` with inherited output and fails on a bad exit status.
pub fn run(command: &mut Command) -> Result<()> {
    let status = command
        .status()
        .with_context(|| format!("cannot start {}", describe(command)))?;
    if !status.success() {
        bail!("{} failed with {status}", describe(command));
    }
    Ok(())
}

/// Runs `command` and returns its captured output, failing on a bad status.
pub fn output(command: &mut Command) -> Result<Output> {
    let output = command
        .output()
        .with_context(|| format!("cannot start {}", describe(command)))?;
    if !output.status.success() {
        bail!(
            "{} failed with {}:\n{}",
            describe(command),
            output.status,
            String::from_utf8_lossy(&output.stderr).trim_end()
        );
    }
    Ok(output)
}

/// The command's captured standard output as text, or `None` when it can't
/// start or fails. For probes, such as `java -version` in `doctor`.
#[must_use]
pub fn probe(command: &mut Command) -> Option<String> {
    let output = command
        .output()
        .ok()
        .filter(|output| output.status.success())?;
    Some(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn describe(command: &Command) -> String {
    let mut text = command.get_program().to_string_lossy().into_owned();
    for argument in command.get_args() {
        text.push(' ');
        text.push_str(&argument.to_string_lossy());
    }
    text
}

/// Writes `contents` to `path`, creating parent directories, unless the file
/// already holds exactly that. Untouched files keep their timestamps, so
/// Gradle and Xcode stay incremental across builds.
pub fn write_if_changed(path: &Path, contents: impl AsRef<[u8]>) -> Result<()> {
    let contents = contents.as_ref();
    if fs::read(path).is_ok_and(|existing| existing == contents) {
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("cannot create {}", parent.display()))?;
    }
    fs::write(path, contents).with_context(|| format!("cannot write {}", path.display()))
}

/// Copies `from` to `to` unless `to` is already a copy of it. Copies have the
/// modification time of the original, so comparing that and the length avoids
/// reading native libraries that are tens of megabytes.
///
/// The copy takes the place of an older file instead of overwriting it, which
/// a program that runs from there or maps it could not take.
pub fn copy_if_changed(from: &Path, to: &Path) -> Result<()> {
    let source = fs::metadata(from).with_context(|| format!("cannot read {}", from.display()))?;
    let current = fs::metadata(to).ok().is_some_and(|destination| {
        destination.len() == source.len()
            && matches!(
                (destination.modified(), source.modified()),
                (Ok(copied), Ok(original)) if copied == original
            )
    });
    if current {
        return Ok(());
    }
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("cannot create {}", parent.display()))?;
    }
    let copy = to.with_added_extension("copying");
    let result = fs::copy(from, &copy).and_then(|_| {
        // Best effort: without the time, the next build only copies again.
        if let Ok(modified) = source.modified() {
            let _ = fs::File::open(&copy).and_then(|file| file.set_modified(modified));
        }
        fs::rename(&copy, to)
    });
    if result.is_err() {
        // The first error is the one to report.
        let _ = fs::remove_file(&copy);
    }
    result.with_context(|| format!("cannot copy {} to {}", from.display(), to.display()))
}

/// Forward slashes, which Gradle scripts and plists accept on every host.
#[must_use]
pub fn portable(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// A reverse-DNS-safe identifier segment: lowercase ASCII letters, digits
/// and `_`, not starting with a digit.
#[must_use]
pub fn identifier(name: &str) -> String {
    let mut segment: String = name
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() {
                character.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    if segment.is_empty() || segment.starts_with(|character: char| character.is_ascii_digit()) {
        segment.insert(0, 'x');
    }
    segment
}

/// `text` escaped for XML character data and attribute values.
#[must_use]
pub fn xml_escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&apos;"),
            other => escaped.push(other),
        }
    }
    escaped
}

/// `text` escaped for a Kotlin (Gradle script) string literal.
#[must_use]
pub fn kotlin_string(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '\\' | '"' | '$' => {
                escaped.push('\\');
                escaped.push(character);
            }
            other => escaped.push(other),
        }
    }
    escaped
}
