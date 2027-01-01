//! The path patterns of `[assets]` and `[fonts]` in `Incular.toml`.

use std::{
    collections::BTreeSet,
    fmt, io,
    path::{Path, PathBuf},
};

use super::INDEX_KEY;

/// A `/`-separated path inside the app's directory. `*` and `?` stand for
/// characters of one name and `**` for any number of directories. A pattern
/// that names a directory covers everything in it, and one that names a
/// picture also covers its resolution variants, like `2.0x/logo.png`.
#[derive(Clone, Debug)]
pub(super) struct Pattern {
    text: String,
    segments: Vec<Box<str>>,
}

impl fmt::Display for Pattern {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.text, f)
    }
}

impl Pattern {
    /// `None` when `text` can name something outside the app's directory.
    pub(super) fn parse(text: &str) -> Option<Self> {
        let path = text.strip_prefix("./").unwrap_or(text);
        let segments: Vec<Box<str>> = path
            .strip_suffix('/')
            .unwrap_or(path)
            .split('/')
            .map(Box::from)
            .collect();
        let inside = !path.contains(['\\', ':'])
            && !segments
                .iter()
                .any(|segment| matches!(&**segment, "" | "." | ".."));
        inside.then(|| Self {
            text: text.to_owned(),
            segments,
        })
    }

    /// Whether the pattern names `key` or a directory it is in.
    pub(super) fn covers(&self, key: &str) -> bool {
        let names: Vec<&str> = key.split('/').collect();
        covers(&self.segments, &names)
    }

    /// The files under `root` that the pattern covers, by their real names.
    /// Reads only the directories that can hold one.
    pub(super) fn find(&self, root: &Path) -> io::Result<BTreeSet<String>> {
        let mut found = BTreeSet::new();
        walk(
            root,
            "",
            &self.segments,
            &mut vec![root.canonicalize()?],
            &mut found,
        )?;
        Ok(found)
    }
}

fn covers(segments: &[Box<str>], names: &[&str]) -> bool {
    match segments {
        [] => true,
        [first, rest @ ..] if &**first == "**" => {
            covers(rest, names) || (!names.is_empty() && covers(segments, &names[1..]))
        }
        [_] if names.len() == 2 && pixel_ratio(names[0]).is_some() => {
            covers(segments, &names[1..]) || covers(segments, &names[..1])
        }
        [first, rest @ ..] => names.split_first().is_some_and(|(name, names)| {
            !is_skipped(first, name) && name_matches(first, name) && covers(rest, names)
        }),
    }
}

/// The ratio a directory of resolution variants is for: 2 for `2.0x`.
pub(super) fn pixel_ratio(directory: &str) -> Option<f64> {
    let ratio = directory.strip_suffix('x')?;
    let numeric = ratio.starts_with(|first: char| first.is_ascii_digit())
        && ratio
            .bytes()
            .all(|byte| byte.is_ascii_digit() || byte == b'.');
    ratio.parse().ok().filter(|_| numeric)
}

/// Files that no app means to ship, unless a pattern names them outright.
fn is_skipped(segment: &str, name: &str) -> bool {
    (name.starts_with('.') || matches!(name, "Thumbs.db" | "desktop.ini")) && segment != name
}

/// `above` are the real paths of the directories the walk is in.
fn walk(
    directory: &Path,
    prefix: &str,
    segments: &[Box<str>],
    above: &mut Vec<PathBuf>,
    found: &mut BTreeSet<String>,
) -> io::Result<()> {
    // An empty pattern is what is left inside a directory a pattern names.
    let (first, rest) = segments
        .split_first()
        .map_or(("**", segments), |(first, rest)| (&**first, rest));
    let any_depth = first == "**";
    if any_depth && !rest.is_empty() {
        walk(directory, prefix, rest, above, found)?;
    }
    for entry in std::fs::read_dir(directory)? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        // Cargo's output is no part of the app's own files.
        let build_output = prefix.is_empty() && name == "target" && first != "target";
        if build_output || is_skipped(first, &name) {
            continue;
        }
        let matches = any_depth || name_matches(first, &name);
        let variants = rest.is_empty() && pixel_ratio(&name).is_some();
        let key = format!("{prefix}{name}");
        // Follows links, as reading the file later does.
        if (matches || variants) && entry.path().is_dir() {
            let inside = if any_depth || !matches {
                segments
            } else {
                rest
            };
            let real = entry.path().canonicalize()?;
            // A link to a directory it is in has no end, and a package that
            // `cargo incular` made here holds only copies.
            if !above.contains(&real) && !real.join(INDEX_KEY).is_file() {
                above.push(real);
                walk(&entry.path(), &format!("{key}/"), inside, above, found)?;
                above.pop();
            }
        } else if matches && rest.is_empty() {
            found.insert(key);
        }
    }
    Ok(())
}

fn name_matches(pattern: &str, name: &str) -> bool {
    let Some(first) = pattern.chars().next() else {
        return name.is_empty();
    };
    let rest = &pattern[first.len_utf8()..];
    let mut after_one = name.chars();
    let has_one = after_one.next().is_some();
    match first {
        '*' => name_matches(rest, name) || (has_one && name_matches(pattern, after_one.as_str())),
        '?' => has_one && name_matches(rest, after_one.as_str()),
        _ => name
            .strip_prefix(first)
            .is_some_and(|name| name_matches(rest, name)),
    }
}
