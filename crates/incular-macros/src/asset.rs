//! `asset!`: a file of the app, checked while it compiles.

use std::path::Path;

use proc_macro2::TokenStream;
use quote::quote;
use syn::{Error, LitStr};

/// Expands to `key` when `root`, the package's directory, has that file.
pub fn expand(key: &LitStr, root: &Path) -> Result<TokenStream, Error> {
    if !root.join("Incular.toml").is_file() {
        let problem = "only an app has files that ship with it, and there is no Incular.toml \
                       beside this Cargo.toml";
        return Err(Error::new(key.span(), problem));
    }
    let text = key.value();
    match missing(&text, root) {
        None => Ok(quote!(#key)),
        Some(problem) => Err(Error::new(key.span(), problem)),
    }
}

/// Why `key` names no file under `root`, if it doesn't. Names have to match
/// by case too, which Windows and macOS would let pass but a package doesn't.
fn missing(key: &str, root: &Path) -> Option<String> {
    let segments: Vec<&str> = key.split('/').collect();
    if key.contains('\\') || segments.iter().any(|name| matches!(*name, "" | "." | "..")) {
        return Some(format!(
            "write {key:?} relative to Cargo.toml, like \"assets/logo.png\""
        ));
    }
    let mut directory = root.to_path_buf();
    for (index, &name) in segments.iter().enumerate() {
        let names = names_in(&directory);
        let last = index + 1 == segments.len();
        let found = names.iter().any(|other| other == name)
            || (last && has_variant(&directory, &names, name));
        if !found {
            let place = if index == 0 {
                root.display().to_string()
            } else {
                segments[..index].join("/")
            };
            let hint = closest(name, &names).map_or_else(String::new, |other| {
                let mut path = segments.clone();
                path[index] = other;
                format!("; did you mean {:?}?", path.join("/"))
            });
            return Some(format!("there is no {name:?} in {place}{hint}"));
        }
        directory.push(name);
    }
    directory
        .is_dir()
        .then(|| format!("{key:?} is a directory; name a file in it"))
}

fn names_in(directory: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect()
}

/// Whether the picture exists for some pixel ratio only, as `2.0x/logo.png`.
fn has_variant(directory: &Path, names: &[String], name: &str) -> bool {
    names
        .iter()
        .filter(|ratio| {
            ratio
                .strip_suffix('x')
                .is_some_and(|ratio| ratio.parse::<f64>().is_ok())
        })
        .any(|ratio| {
            names_in(&directory.join(ratio))
                .iter()
                .any(|other| other == name)
        })
}

/// The name `wanted` was most likely meant to be.
fn closest<'a>(wanted: &str, names: &'a [String]) -> Option<&'a str> {
    let wanted = wanted.to_lowercase();
    names
        .iter()
        .map(|name| (distance(&wanted, &name.to_lowercase()), name.as_str()))
        .min()
        .filter(|&(distance, _)| distance <= wanted.chars().count() / 3)
        .map(|(_, name)| name)
}

/// The number of characters to add, drop or replace to get from `a` to `b`.
fn distance(a: &str, b: &str) -> usize {
    let mut row: Vec<usize> = (0..=b.chars().count()).collect();
    for (i, x) in a.chars().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, y) in b.chars().enumerate() {
            let replaced = diagonal + usize::from(x != y);
            diagonal = row[j + 1];
            row[j + 1] = replaced.min(diagonal + 1).min(row[j] + 1);
        }
    }
    row[row.len() - 1]
}

#[cfg(test)]
#[path = "../tests/unit/asset.rs"]
mod tests;
