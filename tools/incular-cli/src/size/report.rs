//! The report itself: what `--json` writes, what the terminal shows, and the
//! difference between two.

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fmt::{self, Write as _},
    fs,
    path::Path,
};

/// Raised when a field changes its meaning.
const FORMAT: u32 = 1;
/// The rows of each table in the terminal.
const ROWS: usize = 20;
/// The longest name a row shows.
const WIDTH: usize = 90;

/// What makes an app big. Sizes are in bytes.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Report {
    format: u32,
    /// The program, package or folder.
    pub name: String,
    /// Unpacked, without function names and debug info.
    pub size: u64,
    /// As an installer or a download.
    pub compressed: u64,
    /// The files of a package or a folder.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub entries: Vec<Entry>,
    /// The program in it.
    pub program: Option<Program>,
}

/// A file in a package or a folder.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Entry {
    pub path: String,
    pub size: u64,
    pub compressed: u64,
}

/// A program or library, without function names and debug info.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct Program {
    /// Its path in a package, else its name.
    pub name: String,
    pub size: u64,
    /// What function names and debug info add when a build keeps them.
    pub names: u64,
    pub sections: Vec<Section>,
    /// Empty when the program holds no function names.
    pub crates: Vec<Crate>,
    /// The largest functions.
    pub functions: Vec<Function>,
    /// The files that crates embed.
    pub files: Vec<File>,
    /// Parts of Incular behind a Cargo feature.
    pub removable: Vec<Removable>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Section {
    pub name: String,
    pub size: u64,
    pub compressed: u64,
}

/// What a crate adds under its own name. Code of a generic function counts
/// for the crate that wrote it.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct Crate {
    pub name: String,
    pub code: u64,
    /// Its statics. Only programs for Linux, Android and the web name them.
    pub data: u64,
    /// The files that it embeds.
    pub files: u64,
}

impl Crate {
    #[must_use]
    pub const fn size(&self) -> u64 {
        self.code + self.data + self.files
    }
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct Function {
    #[serde(rename = "crate")]
    pub crate_name: String,
    pub name: String,
    /// Of all its copies.
    pub size: u64,
    pub copies: u32,
}

/// A file that a crate embeds, such as a font.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct File {
    #[serde(rename = "crate")]
    pub crate_name: String,
    pub name: String,
    pub size: u64,
}

/// A part of Incular that the app can leave out.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Removable {
    pub name: String,
    /// The feature of `incular` that brings it in.
    pub feature: String,
    pub size: u64,
}

impl Report {
    pub(super) fn of_program(name: String, program: Program) -> Self {
        let compressed = program.sections.iter().map(|section| section.compressed);
        Self {
            format: FORMAT,
            name,
            size: program.size,
            compressed: compressed.sum(),
            entries: Vec::new(),
            program: Some(program),
        }
    }

    pub(super) fn of_package(
        name: String,
        compressed: u64,
        mut entries: Vec<Entry>,
        program: Option<Program>,
    ) -> Self {
        entries.sort_by(|a, b| {
            let sizes = (b.compressed, b.size).cmp(&(a.compressed, a.size));
            sizes.then_with(|| a.path.cmp(&b.path))
        });
        Self {
            format: FORMAT,
            name,
            size: entries.iter().map(|entry| entry.size).sum(),
            compressed,
            entries,
            program,
        }
    }

    /// Reads what `--json` wrote.
    pub fn read(path: &Path) -> Result<Self> {
        #[derive(Deserialize)]
        struct Format {
            format: u32,
        }
        let shown = path.display();
        let text = fs::read(path).with_context(|| format!("cannot read {shown}"))?;
        let Format { format } = serde_json::from_slice(&text)
            .with_context(|| format!("{shown} is no report of `cargo incular size --json`"))?;
        if format != FORMAT {
            bail!("another version of cargo incular wrote {shown}; make that report again");
        }
        serde_json::from_slice(&text).with_context(|| format!("cannot read {shown}"))
    }

    /// What changed since `before`, which came from `origin`.
    #[must_use]
    pub fn since(&self, before: &Self, origin: &str) -> String {
        let mut text = format!(
            "Since {origin}: {} ({} compressed)\n",
            signed(before.size, self.size),
            signed(before.compressed, self.compressed),
        );
        fn rows<'a, T: 'a>(
            items: impl IntoIterator<Item = &'a T>,
            row: impl Fn(&'a T) -> (String, u64),
        ) -> BTreeMap<String, u64> {
            let mut rows = BTreeMap::new();
            for (name, size) in items.into_iter().map(row) {
                *rows.entry(name).or_default() += size;
            }
            rows
        }
        let entries = |report: &Self| rows(&report.entries, |e| (e.path.clone(), e.size));
        changes(&mut text, "File", &entries(before), &entries(self));
        let program = Program::default();
        let (old, new) = [before, self]
            .map(|report| report.program.as_ref().unwrap_or(&program))
            .into();
        let sections = |of: &Program| rows(&of.sections, |s| (s.name.clone(), s.size));
        changes(&mut text, "Section", &sections(old), &sections(new));
        // Without names in one of them every crate would look new or gone.
        if !old.crates.is_empty() && !new.crates.is_empty() {
            let crates = |of: &Program| rows(&of.crates, |c| (c.name.clone(), c.size()));
            changes(&mut text, "Crate", &crates(old), &crates(new));
        }
        text
    }
}

/// Adds a table of the rows that differ most.
fn changes(
    text: &mut String,
    title: &str,
    before: &BTreeMap<String, u64>,
    after: &BTreeMap<String, u64>,
) {
    let names = before
        .keys()
        .chain(after.keys().filter(|name| !before.contains_key(*name)));
    let mut rows: Vec<_> = names
        .map(|name| {
            let size = |rows: &BTreeMap<String, u64>| rows.get(name).copied().unwrap_or(0);
            (name, size(before), size(after))
        })
        .filter(|(_, before, after)| before != after)
        .collect();
    if rows.is_empty() {
        return;
    }
    rows.sort_by_key(|(name, before, after)| (std::cmp::Reverse(before.abs_diff(*after)), *name));
    let _ = writeln!(text, "\n{:>10} {:>10}  {title}", "Change", "Now");
    for (name, before, after) in rows.iter().take(ROWS) {
        let change = signed(*before, *after);
        let _ = writeln!(text, "{change:>10} {:>10}  {}", bytes(*after), short(name));
    }
    more(text, rows.len());
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut text = format!(
            "{}: {}, {} compressed\n",
            self.name,
            bytes(self.size),
            bytes(self.compressed)
        );
        if !self.entries.is_empty() {
            let _ = writeln!(text, "\n{:>10} {:>10}  File", "Size", "Compressed");
            for entry in self.entries.iter().take(ROWS) {
                let (size, compressed) = (bytes(entry.size), bytes(entry.compressed));
                let _ = writeln!(text, "{size:>10} {compressed:>10}  {}", short(&entry.path));
            }
            more(&mut text, self.entries.len());
        }
        if let Some(program) = &self.program {
            if !self.entries.is_empty() {
                let _ = writeln!(text, "\n{}: {}", program.name, bytes(program.size));
            }
            program.write(&mut text);
        }
        f.write_str(&text)
    }
}

impl Program {
    fn write(&self, text: &mut String) {
        let _ = writeln!(text, "\n{:>10} {:>10}  Section", "Size", "Compressed");
        for section in self.sections.iter().take(ROWS) {
            let (size, compressed) = (bytes(section.size), bytes(section.compressed));
            let _ = writeln!(
                text,
                "{size:>10} {compressed:>10}  {}",
                short(&section.name)
            );
        }
        more(text, self.sections.len());
        if self.crates.iter().all(|of| of.code == 0) {
            text.push_str(
                "\nThe program holds no function names, so its crates are unknown. `cargo incular \
                 size` without --file builds one that does.\n",
            );
        } else {
            let _ = writeln!(
                text,
                "\n{:>10} {:>10} {:>10} {:>10}  Crate",
                "Size", "Code", "Data", "Files"
            );
            for of in self.crates.iter().take(ROWS) {
                let [size, code, data, files] =
                    [of.size(), of.code, of.data, of.files].map(bytes_or_blank);
                let _ = writeln!(
                    text,
                    "{size:>10} {code:>10} {data:>10} {files:>10}  {}",
                    of.name
                );
            }
            more(text, self.crates.len());
            let named: u64 = self.crates.iter().map(Crate::size).sum();
            let rest = bytes(self.size.saturating_sub(named));
            let _ = writeln!(
                text,
                "{rest:>10} {:32}  without a name: constants, unwinding, tables",
                ""
            );
            let _ = writeln!(text, "\n{:>10} {:>10}  Function", "Size", "Copies");
            for function in self.functions.iter().take(ROWS) {
                let (size, name) = (bytes(function.size), short(&function.name));
                let _ = writeln!(text, "{size:>10} {:>10}  {name}", function.copies);
            }
        }
        if !self.files.is_empty() {
            let _ = writeln!(text, "\n{:>10}  Embedded file", "Size");
            for file in self.files.iter().take(ROWS) {
                let size = bytes(file.size);
                let _ = writeln!(text, "{size:>10}  {} in {}", file.name, file.crate_name);
            }
            more(text, self.files.len());
        }
        if !self.removable.is_empty() {
            let _ = writeln!(
                text,
                "\n{:>10}  Feature of incular that brings it in",
                "Size"
            );
            for part in &self.removable {
                let size = bytes(part.size);
                let _ = writeln!(text, "{size:>10}  {}: {}", part.feature, part.name);
            }
        }
        if self.names > 0 {
            let _ = writeln!(
                text,
                "\nFunction names and debug info, {} here, are not counted: `strip = \"symbols\"` \
                 in the Cargo profile leaves them out.",
                bytes(self.names)
            );
        }
    }
}

/// Says how many rows a table of `count` leaves out.
fn more(text: &mut String, count: usize) {
    if count > ROWS {
        let _ = writeln!(text, "{:>10}  and {} more", "", count - ROWS);
    }
}

fn bytes(size: u64) -> String {
    match size {
        0..1_000 => format!("{size} B"),
        1_000..999_950 => format!("{:.1} kB", size as f64 / 1e3),
        _ => format!("{:.2} MB", size as f64 / 1e6),
    }
}

fn bytes_or_blank(size: u64) -> String {
    if size == 0 {
        String::new()
    } else {
        bytes(size)
    }
}

fn signed(before: u64, after: u64) -> String {
    let sign = if after < before { '-' } else { '+' };
    format!("{sign}{}", bytes(after.abs_diff(before)))
}

/// The start of a name that is too long for a row.
fn short(name: &str) -> String {
    match name.char_indices().nth(WIDTH) {
        Some((end, _)) => format!("{}…", &name[..end]),
        None => name.to_owned(),
    }
}
