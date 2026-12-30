//! Desktop: Cargo builds the app for this computer. `run` is `cargo run`;
//! `hot-run` goes through `dx serve --hot-patch` (the Dioxus CLI), which
//! patches edited code into the running app; see
//! `docs/content/docs/api/platform/hot-reload.mdx`.
//!
//! macOS reads an app's permissions and links from the `Info.plist` of its
//! bundle, so an app that declares any is built, and run, as an `.app`. Linux
//! reads links from a desktop entry, which `build` writes.

use crate::{
    config::AppConfig,
    plist, process,
    project::{HotReload, Profile, Project},
};
use anyhow::{Context, Result, bail};
use std::{
    path::{Path, PathBuf},
    process::Command,
};

/// Builds the app and returns its executable, or its bundle on macOS when it
/// needs one.
pub fn build(project: &Project, profile: Profile, features: Option<&[String]>) -> Result<PathBuf> {
    let bundled = needs_bundle(&project.config);
    let mut features = features.unwrap_or_default().to_vec();
    if bundled {
        features.extend(project.permission_features());
    }
    let mut command = cargo(project, "build");
    command.args(profile.cargo_args());
    add_features(&mut command, &features);
    process::run(&mut command)?;
    let executable = project
        .target_dir
        .join(profile.dir())
        .join(project.target.output_path(std::env::consts::EXE_SUFFIX));
    if bundled {
        let dir = project.generated_dir("macos");
        return bundle(&project.config, project.target.name(), &executable, &dir);
    }
    if cfg!(target_os = "linux")
        && let Some(entry) = desktop_entry(&project.config, &executable)
    {
        let path = project
            .generated_dir("linux")
            .join(format!("{}.desktop", project.config.id));
        process::write_if_changed(&path, entry)?;
        eprintln!(
            "note: links open the app once its desktop entry is installed: \
             xdg-desktop-menu install --novendor {}",
            path.display()
        );
    }
    Ok(executable)
}

/// Whether this computer needs an `.app` to see what the app declares.
fn needs_bundle(config: &AppConfig) -> bool {
    // Tasks are kept under the id of the bundle.
    let declares = !config.permissions.names().is_empty()
        || !config.links.schemes.is_empty()
        || config.background.tasks;
    cfg!(target_os = "macos") && declares
}

/// Makes `<name>.app` in `dir` around `executable`, signed ad hoc, and
/// returns its path. Works on macOS only, which has `codesign`.
pub fn bundle(config: &AppConfig, name: &str, executable: &Path, dir: &Path) -> Result<PathBuf> {
    let app = dir.join(format!("{name}.app"));
    // Signing seals the whole bundle, so it is rebuilt from scratch.
    if app.exists() {
        std::fs::remove_dir_all(&app).with_context(|| format!("cannot clear {}", app.display()))?;
    }
    let contents = app.join("Contents");
    process::copy_if_changed(executable, &contents.join("MacOS").join(name))?;
    process::write_if_changed(&contents.join("Info.plist"), info_plist(config, name))?;
    process::run(
        Command::new("codesign")
            .args(["--force", "--sign", "-"])
            .arg(&app),
    )?;
    Ok(app)
}

/// The macOS bundle's `Info.plist`.
#[must_use]
pub fn info_plist(config: &AppConfig, executable: &str) -> String {
    let mut entries = plist::shared_entries(config, executable);
    entries.extend([
        ("NSHighResolutionCapable", "<true/>".to_owned()),
        ("NSPrincipalClass", plist::string("NSApplication")),
    ]);
    plist::document(entries)
}

/// The desktop entry that makes Linux open the app for `[links] schemes`.
#[must_use]
pub fn desktop_entry(config: &AppConfig, executable: &Path) -> Option<String> {
    let schemes = &config.links.schemes;
    if schemes.is_empty() {
        return None;
    }
    // The format's own escapes apply on top of the quoting of `Exec`.
    let escape = |text: &str| text.replace('\\', r"\\");
    let mut exec = String::new();
    for character in executable.to_string_lossy().chars() {
        match character {
            '"' | '`' | '$' | '\\' => exec.extend(['\\', character]),
            '%' => exec.push_str("%%"),
            other => exec.push(other),
        }
    }
    let types: String = schemes
        .iter()
        .map(|scheme| format!("x-scheme-handler/{scheme};"))
        .collect();
    Some(format!(
        "[Desktop Entry]\nType=Application\nName={}\nExec=\"{}\" %u\nTerminal=false\n\
         MimeType={types}\n",
        escape(&config.name),
        escape(&exec)
    ))
}

/// Runs the app with `cargo run`, or from its bundle, until it exits, passing
/// it `app_args`.
pub fn run(
    project: &Project,
    profile: Profile,
    features: Option<&[String]>,
    app_args: &[String],
) -> Result<()> {
    if needs_bundle(&project.config) {
        let app = build(project, profile, features)?;
        if !project.config.links.schemes.is_empty() {
            register(&app);
        }
        // What `cargo run` sets for the app too.
        return process::run(
            Command::new(app.join("Contents/MacOS").join(project.target.name()))
                .args(app_args)
                .env("CARGO_MANIFEST_DIR", &project.dir)
                .current_dir(&project.dir),
        );
    }
    let mut command = cargo(project, "run");
    command.args(profile.cargo_args());
    add_features(&mut command, features.unwrap_or_default());
    if !app_args.is_empty() {
        command.arg("--").args(app_args);
    }
    process::run(&mut command)
}

/// Tells macOS about the bundle's links, which it otherwise learns when the
/// app is opened from the Finder. Best effort: the app runs either way.
fn register(app: &Path) {
    let _ = Command::new(
        "/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/\
         Support/lsregister",
    )
    .arg("-f")
    .arg(app)
    .status();
}

/// Serves the app under `dx serve --hot-patch` until it exits.
pub fn hot_run(project: &Project, features: Option<&[String]>, app_args: &[String]) -> Result<()> {
    process::run(&mut serve_command(
        project,
        features.unwrap_or_default(),
        app_args,
    )?)
}

fn cargo(project: &Project, subcommand: &str) -> Command {
    let mut command = project.cargo(subcommand);
    declare(&mut command, &project.config);
    command
}

/// Tells `incular` what Windows and Linux learn from the app itself. It reads
/// this while it is compiled.
fn declare(command: &mut Command, config: &AppConfig) {
    if let Some(app) = app_variable(config) {
        command.env("INCULAR_APP", app);
    }
    // They hand a link over as an argument.
    if let Some(links) = links_variable(config) {
        command.env("INCULAR_LINKS", links);
    }
}

/// The app's id, under which its background tasks are kept, and its name,
/// which its notifications show, as
/// `incular::notifications::DeclaredApp` reads them.
#[must_use]
pub fn app_variable(config: &AppConfig) -> Option<String> {
    let declared = config.permissions.notifications.is_some() || config.background.tasks;
    declared.then(|| format!("{} {}", config.id, config.name))
}

/// The app's id and its schemes, as `incular::links::DeclaredLinks` reads them.
#[must_use]
pub fn links_variable(config: &AppConfig) -> Option<String> {
    let schemes = &config.links.schemes;
    (!schemes.is_empty()).then(|| format!("{} {}", config.id, schemes.join(" ")))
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
    declare(&mut command, &project.config);
    add_features(&mut command, &features);
    if !app_args.is_empty() {
        command.arg("--args").arg(app_args.join(" "));
    }
    Ok(command)
}
