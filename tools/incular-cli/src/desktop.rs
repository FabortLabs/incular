//! Desktop: Cargo builds the app for this computer. Debug runs go through
//! `dx serve --hot-patch` (the Dioxus CLI), which patches edited code into
//! the running app; see `docs/content/docs/api/platform/hot-reload.mdx`.

use crate::{
    process,
    project::{HotReload, Profile, Project},
};
use anyhow::{Result, anyhow, bail};
use std::{path::PathBuf, process::Command};

/// Whether `run` serves the app for hot reload.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Watch {
    No,
    /// When `dx` is installed and the app enables Incular's `hot-reload`.
    IfAvailable,
}

/// Builds the app and returns its executable.
pub fn build(project: &Project, profile: Profile, features: Option<&[String]>) -> Result<PathBuf> {
    let mut command = project.cargo("build");
    command.args(profile.cargo_args());
    add_features(&mut command, features.unwrap_or_default());
    process::run(&mut command)?;
    Ok(project
        .target_dir
        .join(profile.dir())
        .join(project.target.output_path(std::env::consts::EXE_SUFFIX)))
}

/// Runs the app until it exits.
pub fn run(
    project: &Project,
    profile: Profile,
    features: Option<&[String]>,
    watch: Watch,
) -> Result<()> {
    if watch == Watch::IfAvailable {
        match serve_command(project, features.unwrap_or_default()) {
            Ok(mut serve) => return process::run(&mut serve),
            Err(reason) => eprintln!("note: no hot reload: {reason:#}"),
        }
    }
    let mut command = project.cargo("run");
    command.args(profile.cargo_args());
    add_features(&mut command, features.unwrap_or_default());
    process::run(&mut command)
}

fn add_features(command: &mut Command, features: &[String]) {
    if !features.is_empty() {
        command.arg("--features").arg(features.join(","));
    }
}

/// `dx serve --hot-patch` for the app, or why it can't hot reload.
fn serve_command(project: &Project, features: &[String]) -> Result<Command> {
    let platform = if cfg!(target_os = "linux") {
        "--linux"
    } else if cfg!(target_os = "macos") {
        "--macos"
    } else if cfg!(windows) {
        "--windows"
    } else {
        bail!("hot reload runs on Windows, macOS and Linux");
    };
    let mut features = features.to_vec();
    match &project.hot_reload {
        HotReload::Always => {}
        HotReload::Feature(feature) => {
            if !features.contains(feature) {
                features.push(feature.clone());
            }
        }
        HotReload::Unavailable => bail!(
            "{} doesn't enable incular's `hot-reload` feature; add \
             `hot-reload = [\"incular/hot-reload\"]` under [features] in its Cargo.toml",
            project.package
        ),
    }
    if process::probe(Command::new("dx").arg("--version")).is_none() {
        return Err(anyhow!(
            "the Dioxus CLI (`dx`) is not installed; `cargo install dioxus-cli --locked` adds it"
        ));
    }
    let mut command = Command::new("dx");
    command
        .args([
            "serve",
            "--hot-patch",
            platform,
            "--package",
            &project.package,
        ])
        .args(project.target.cargo_args())
        .current_dir(&project.dir);
    add_features(&mut command, &features);
    Ok(command)
}
