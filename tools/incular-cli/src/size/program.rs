//! What a program is made of: its sections, and its functions by crate.

use super::{
    archive::compressed,
    embedded::EmbeddedFiles,
    linker_map::LinkerMap,
    parts,
    report::{Crate, Function, Program, Section},
};
use anyhow::{Context, Result};
use object::{
    FileKind, Object as _, ObjectSection as _, ObjectSymbol as _, SectionFlags, SectionKind, elf,
};
use std::{
    borrow::Cow,
    collections::{BTreeMap, HashMap},
};

/// The report keeps this many functions, the largest.
const FUNCTIONS: usize = 500;
/// The crate of functions that Rust didn't compile.
const FOREIGN: &str = "C and assembly";
/// What the standard library's crates are counted as.
const STANDARD: &str = "std";

/// Whether these are the bytes of a program or a library to load.
pub(super) fn is_program(bytes: &[u8]) -> bool {
    FileKind::parse(bytes).is_ok_and(|kind| {
        matches!(
            kind,
            FileKind::Elf32
                | FileKind::Elf64
                | FileKind::MachO32
                | FileKind::MachO64
                | FileKind::Pe32
                | FileKind::Pe64
                | FileKind::Wasm
        )
    })
}

/// A function or a static, where it is in the file.
struct Symbol<'a> {
    name: Cow<'a, str>,
    /// From the start of the file.
    start: u64,
    size: u64,
    code: bool,
}

/// Looks into the program in `bytes`. `map` is the list of Windows' linker.
pub(super) fn inspect(
    name: String,
    bytes: &[u8],
    map: Option<&str>,
    files: &EmbeddedFiles,
) -> Result<Program> {
    let object = parse(bytes)?;
    let mut program = Program {
        name,
        ..Program::default()
    };
    let mut kept = 0;
    for section in object.sections() {
        // What starts as zeros, like `.bss`, takes nothing in the file.
        let data = section.data().unwrap_or_default();
        if data.is_empty() {
            continue;
        }
        if !is_shipped(&section) {
            continue;
        }
        let size = data.len() as u64;
        kept += size;
        program.sections.push(Section {
            name: section.name().unwrap_or("?").to_owned(),
            size,
            compressed: compressed(data),
        });
    }
    program.names = names_in(&object);
    program.size = kept;
    program
        .sections
        .sort_by_key(|section| std::cmp::Reverse(section.size));

    let mut symbols = sized_symbols(&object);
    if symbols.is_empty() {
        let map = map.map(LinkerMap::parse).unwrap_or_default();
        let named = map
            .functions
            .into_iter()
            .map(|(address, name)| (address, Cow::Owned(name)));
        symbols = measured_symbols(&object, symbols_without_sizes(&object).chain(named));
    }
    let embedded = files.in_program(bytes);
    count(&mut program, symbols, embedded);
    Ok(program)
}

/// The bytes of function names and debug info in the program in `bytes`.
pub(super) fn names(bytes: &[u8]) -> Result<u64> {
    Ok(names_in(&parse(bytes)?))
}

fn names_in(object: &object::File<'_>) -> u64 {
    object
        .sections()
        .filter(|section| !is_shipped(section))
        .map(|section| section.data().unwrap_or_default().len() as u64)
        .sum()
}

fn parse(bytes: &[u8]) -> Result<object::File<'_>> {
    object::File::parse(bytes)
        .context("it is neither a program for one kind of processor nor a package")
}

/// Whether a section is still there once `strip` has run.
fn is_shipped(section: &object::Section<'_, '_>) -> bool {
    match section.flags() {
        SectionFlags::Elf { sh_flags, .. } => sh_flags & u64::from(elf::SHF_ALLOC) != 0,
        _ => {
            let name = section.name().unwrap_or_default();
            // `object` calls the parts of every wasm module `<type>`,
            // `<function>` and so on. It takes some for metadata.
            name.starts_with('<')
                || !matches!(
                    section.kind(),
                    SectionKind::Debug | SectionKind::DebugString | SectionKind::Metadata
                ) && !name.starts_with(".debug_")
                    && name != "name"
        }
    }
}

/// The symbols of formats that store how long each one is: Linux, Android
/// and the web.
fn sized_symbols<'a>(object: &object::File<'a>) -> Vec<Symbol<'a>> {
    let mut symbols: Vec<_> = object
        .symbols()
        .filter(|symbol| symbol.size() > 0)
        .filter_map(|symbol| {
            let section = object.section_by_index(symbol.section_index()?).ok()?;
            let (start, _) = section.file_range()?;
            Some(Symbol {
                name: symbol.name().ok()?.into(),
                start: start + symbol.address().checked_sub(section.address())?,
                size: symbol.size(),
                code: section.kind() == SectionKind::Text,
            })
        })
        .collect();
    // Functions with the same code are one, under several names.
    symbols.sort_by_key(|symbol| (symbol.start, std::cmp::Reverse(symbol.size)));
    let mut end = 0;
    symbols.retain(|symbol| {
        let is_new = symbol.start >= end;
        if is_new {
            end = symbol.start + symbol.size;
        }
        is_new
    });
    symbols
}

fn symbols_without_sizes<'a>(
    object: &object::File<'a>,
) -> impl Iterator<Item = (u64, Cow<'a, str>)> {
    object
        .symbols()
        .filter(|symbol| symbol.is_definition())
        .filter_map(|symbol| Some((symbol.address(), symbol.name().ok()?.into())))
        .collect::<Vec<_>>()
        .into_iter()
}

/// Functions of Apple's and Windows' programs, which say only where one
/// starts: it ends where the next does. Data is left out, as what has no name
/// there would count for the static before it.
fn measured_symbols<'a>(
    object: &object::File<'a>,
    named: impl Iterator<Item = (u64, Cow<'a, str>)>,
) -> Vec<Symbol<'a>> {
    let mut named: Vec<_> = named.collect();
    named.sort_by_key(|(address, _)| *address);
    named.dedup_by_key(|(address, _)| *address);
    let mut symbols = Vec::with_capacity(named.len());
    for section in object.sections() {
        let Some((start, length)) = section.file_range() else {
            continue;
        };
        if section.kind() != SectionKind::Text {
            continue;
        }
        let (first, end) = (section.address(), section.address() + length);
        let from = named.partition_point(|(address, _)| *address < first);
        let to = named.partition_point(|(address, _)| *address < end);
        let ends = named[from..to].iter().skip(1).map(|(next, _)| *next);
        for ((address, name), next) in named[from..to].iter().zip(ends.chain([end])) {
            symbols.push(Symbol {
                name: name.clone(),
                start: start + (address - first),
                size: next - address,
                code: true,
            });
        }
    }
    symbols
}

/// Adds up `symbols` and `embedded` files by crate, function and part.
fn count(program: &mut Program, symbols: Vec<Symbol<'_>>, embedded: Vec<(usize, super::File)>) {
    let mut crates: BTreeMap<String, Crate> = BTreeMap::new();
    let mut crate_named = |name: &str, add: &mut dyn FnMut(&mut Crate)| {
        add(crates.entry(name.to_owned()).or_insert_with(|| Crate {
            name: name.to_owned(),
            ..Crate::default()
        }));
    };
    let mut functions: HashMap<String, Function> = HashMap::new();
    let mut parts = parts::Counter::default();
    for symbol in &symbols {
        let readable = readable(&symbol.name);
        let crate_name = crate_of(&readable);
        parts.symbol(&readable, symbol.size);
        // A static may hold a file, which is counted below.
        let end = symbol.start + symbol.size;
        let held = embedded
            .iter()
            .filter(|(start, _)| !symbol.code && (symbol.start..end).contains(&(*start as u64)))
            .map(|(_, file)| file.size)
            .sum();
        let size = symbol.size.saturating_sub(held);
        crate_named(crate_name, &mut |of| {
            if symbol.code {
                of.code += size;
            } else {
                of.data += size;
            }
        });
        if symbol.code {
            let function = functions
                .entry(readable.clone().into_owned())
                .or_insert_with(|| Function {
                    crate_name: crate_name.to_owned(),
                    name: readable.clone().into_owned(),
                    ..Function::default()
                });
            function.size += size;
            function.copies += 1;
        }
    }
    for (_, file) in embedded {
        parts.file(&file);
        crate_named(&file.crate_name, &mut |of| of.files += file.size);
        program.files.push(file);
    }
    program.crates = crates.into_values().collect();
    program
        .crates
        .sort_by_key(|of| (std::cmp::Reverse(of.size()), of.name.clone()));
    program.functions = functions.into_values().collect();
    program
        .functions
        .sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.name.cmp(&b.name)));
    program.functions.truncate(FUNCTIONS);
    program.removable = parts.finish();
}

/// The name as it is in the source, without the compiler's hashes.
fn readable(symbol: &str) -> Cow<'_, str> {
    match rustc_demangle::try_demangle(symbol) {
        Ok(name) => Cow::Owned(format!("{name:#}")),
        Err(_) => without_hashes(symbol),
    }
}

/// `wasm-bindgen` leaves names like `app[e52f79221951e72a]::main`, which are
/// readable but for the hash behind each crate.
fn without_hashes(name: &str) -> Cow<'_, str> {
    let mut parts = name.split('[');
    let first = parts.next().unwrap_or_default();
    if first.len() == name.len() {
        return Cow::Borrowed(name);
    }
    let mut readable = first.to_owned();
    for part in parts {
        match part.split_once(']') {
            Some((hash, rest))
                if rest.starts_with("::") && u64::from_str_radix(hash, 16).is_ok() =>
            {
                readable.push_str(rest);
            }
            _ => {
                readable.push('[');
                readable.push_str(part);
            }
        }
    }
    Cow::Owned(readable)
}

/// The crate whose code a function is, from its readable name: the one of the
/// type for a method, and of the trait where that type is in no crate, as `u8`
/// is.
#[must_use]
pub fn crate_of(function: &str) -> &str {
    match path(function).map(|path| path.split_once("::")) {
        // Only the standard library gives `u8` methods of its own.
        Some(None | Some(("core" | "alloc" | "std" | "__rustc", _))) => STANDARD,
        Some(Some((name, _))) => name,
        None => FOREIGN,
    }
}

/// A function's name from the first path in it: `a::B>::c` for `<&a::B>::c`,
/// and only `c` for `<u8>::c`. C's functions have none.
pub(super) fn path(function: &str) -> Option<&str> {
    let colons = function.find("::")?;
    let is_name = |character: char| character.is_alphanumeric() || character == '_';
    let start = function[..colons]
        .rfind(|character| !is_name(character))
        .map_or(0, |before| before + 1);
    Some(if start == colons {
        let method = &function[colons + 2..];
        &method[..method
            .find(|character| !is_name(character))
            .unwrap_or(method.len())]
    } else {
        &function[start..]
    })
}
