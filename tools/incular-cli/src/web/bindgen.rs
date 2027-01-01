//! `wasm-bindgen`, which writes the JavaScript between the page and the app.
//! It only reads modules built with its own version, so the app's
//! `Cargo.lock` decides which one is needed.

use crate::{process, project::cargo_program};
use anyhow::{Context, Result, bail};
use std::{path::PathBuf, process::Command};

/// The `wasm-bindgen` of `version`: the one on `PATH` when it matches, else
/// one that `cargo install` builds once, in Cargo's home directory.
pub fn find(version: &str, offline: bool) -> Result<PathBuf> {
    let on_path = PathBuf::from("wasm-bindgen");
    let found = process::probe(Command::new(&on_path).arg("--version"));
    if found.is_some_and(|output| reports(&output, version)) {
        return Ok(on_path);
    }
    let home = cargo_home().context("cannot find Cargo's home directory; set CARGO_HOME")?;
    let root = home.join("incular").join(format!("wasm-bindgen-{version}"));
    let installed = root
        .join("bin")
        .join(format!("wasm-bindgen{}", std::env::consts::EXE_SUFFIX));
    if installed.is_file() {
        return Ok(installed);
    }
    if offline {
        bail!(
            "this app needs wasm-bindgen {version}, which is not installed; build once without \
             --offline or --frozen, or run `cargo install wasm-bindgen-cli --version {version} \
             --locked`"
        );
    }
    eprintln!("Installing wasm-bindgen {version}, once for all apps that use this version");
    process::run(
        Command::new(cargo_program())
            .args(["install", "wasm-bindgen-cli", "--locked", "--version"])
            .arg(format!("={version}"))
            .args(["--bin", "wasm-bindgen", "--root"])
            .arg(&root)
            // The app's own Cargo settings are for the app, and flags for
            // the browser break a program for this computer.
            .env_remove("CARGO_BUILD_TARGET")
            .env_remove("CARGO_BUILD_RUSTFLAGS")
            .env_remove("RUSTFLAGS")
            .env_remove("CARGO_ENCODED_RUSTFLAGS")
            .current_dir(&home),
    )?;
    Ok(installed)
}

/// Whether `wasm-bindgen --version` printed `version`.
#[must_use]
pub fn reports(output: &str, version: &str) -> bool {
    output.split_whitespace().nth(1) == Some(version)
}

fn cargo_home() -> Option<PathBuf> {
    std::env::var_os("CARGO_HOME")
        .filter(|home| !home.is_empty())
        .map(PathBuf::from)
        .or_else(|| Some(std::env::home_dir()?.join(".cargo")))
        .filter(|home| home.is_absolute())
}
