//! Desktop: Cargo builds the app for this computer. `run` is `cargo run`;
//! `hot-run` goes through `dx serve --hot-patch` (the Dioxus CLI), which
//! patches edited code into the running app; see
//! `docs/content/docs/api/platform/hot-reload.mdx`.

use crate::{
    assets, process,
    project::{HotReload, Profile, Project},
};
use anyhow::{Context, Result, bail};
use incular_assets::{AppFiles, AssetManifestFormat};
use std::{
    path::{Path, PathBuf},
    process::Command,
};

/// Builds the app and returns its executable.
pub fn build(project: &Project, profile: Profile, features: Option<&[String]>) -> Result<PathBuf> {
    let mut command = project.cargo("build");
    command.args(profile.cargo_args());
    if profile == Profile::Dist {
        // Leaves out the code that finds the files of an app in development.
        command.env("INCULAR_PACKAGED", "1");
    }
    add_features(&mut command, features.unwrap_or_default());
    process::run(&mut command)?;
    Ok(project
        .target_dir
        .join(profile.dir())
        .join(project.target.output_path(std::env::consts::EXE_SUFFIX)))
}

/// Puts `executable` and the app's files in one directory, which runs on any
/// computer it is copied to, and returns the executable there.
pub fn bundle(project: &Project, files: &AppFiles, executable: &Path) -> Result<PathBuf> {
    let directory = project.generated_dir("desktop");
    let name = executable.file_name().context("the app has no file name")?;
    let copy = directory.join(name);
    process::copy_if_changed(executable, &copy)?;
    assets::package(files, &directory, &[AssetManifestFormat::Binary])?;
    Ok(copy)
}

/// Runs the app with `cargo run` until it exits, passing it `app_args`.
pub fn run(
    project: &Project,
    profile: Profile,
    features: Option<&[String]>,
    app_args: &[String],
) -> Result<()> {
    let mut command = project.cargo("run");
    command.args(profile.cargo_args());
    add_features(&mut command, features.unwrap_or_default());
    if !app_args.is_empty() {
        command.arg("--").args(app_args);
    }
    process::run(&mut command)
}

/// Serves the app under `dx serve --hot-patch` until it exits.
pub fn hot_run(project: &Project, features: Option<&[String]>, app_args: &[String]) -> Result<()> {
    process::run(&mut serve_command(
        project,
        features.unwrap_or_default(),
        app_args,
    )?)
}

fn add_features(command: &mut Command, features: &[String]) {
    if !features.is_empty() {
        command.arg("--features").arg(features.join(","));
    }
}

/// `dx serve --hot-patch` for the app, or why it can't hot reload.
pub fn serve_command(
    project: &Project,
    features: &[String],
    app_args: &[String],
) -> Result<Command> {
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
        bail!(
            "hot-run serves the app with the Dioxus CLI (`dx`), which is not installed; \
             `cargo install dioxus-cli --locked` adds it, or `cargo incular run` runs the app \
             without hot reload"
        );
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
    if !app_args.is_empty() {
        command.arg("--args").arg(app_args.join(" "));
    }
    Ok(command)
}
