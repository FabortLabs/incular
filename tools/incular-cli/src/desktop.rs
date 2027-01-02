//! Desktop: Cargo builds the app for this computer. `run` is `cargo run`;
//! `hot-run` goes through `dx serve --hot-patch` (the Dioxus CLI), which
//! patches edited code into the running app; see
//! `docs/content/docs/api/platform/hot-reload.mdx`.
//!
//! macOS reads an app's permissions and links from the `Info.plist` of its
//! bundle, so an app that declares any is built, and run, as an `.app`. Linux
//! reads links from a desktop entry, which `build` writes.

use crate::{
    assets,
    config::AppConfig,
    package::icons::Icon,
    plist, process,
    project::{HotReload, Profile, Project, Target},
    shortcuts::shortcuts_variable,
};
use anyhow::{Context, Result, bail};
use incular_assets::{AppFiles, AssetManifestFormat};
use serde::Deserialize;
use std::{
    ffi::OsString,
    fmt::Write as _,
    io::{BufRead as _, BufReader},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

/// Builds the app and returns its executable, or its bundle on macOS when it
/// needs one. An app with files gets a directory that holds both.
pub fn build(project: &Project, profile: Profile, features: Option<&[String]>) -> Result<PathBuf> {
    let capture =
        crate::symbols::NativeCapture::new(profile, false, cfg!(target_os = "macos"), None);
    build_with_capture(project, profile, features, capture)
}

fn build_with_capture(
    project: &Project,
    profile: Profile,
    features: Option<&[String]>,
    mut capture: crate::symbols::NativeCapture,
) -> Result<PathBuf> {
    let files = assets::collect(project)?;
    let bundled = needs_bundle(&project.config);
    let icon = if bundled || cfg!(target_os = "linux") {
        Icon::configured(&project.config, &project.dir)?
    } else {
        None
    };
    let mut features = features.unwrap_or_default().to_vec();
    if bundled {
        features.extend(project.permission_features());
    }
    let built = capture.build(
        project,
        profile,
        None,
        None,
        |capture| {
            let packaged = profile == Profile::Dist || project.flavor.is_some();
            compile(project, profile, &features, packaged, capture, &[])
        },
        |built| &built.executable,
    )?;
    let mut executable = built.shipped;
    if built.id.is_some() {
        crate::symbols::copy_runtime_libraries(&built.original.executable, &executable)?;
    }
    if bundled {
        let dir = project.generated_dir("macos");
        return bundle(
            &project.config,
            &files,
            project.target.name(),
            &executable,
            &dir,
            icon.as_ref(),
        );
    }
    if !files.is_empty() || project.flavor.is_some() {
        executable = directory(project, &files, &executable)?;
    }
    if cfg!(target_os = "linux") && (!project.config.links.schemes.is_empty() || icon.is_some()) {
        // Windows name the program unless a package tells them the id.
        let window_class = executable.file_name().unwrap_or_default().to_string_lossy();
        let directory = project.generated_dir("linux");
        let icon_path = if let Some(icon) = &icon {
            let path = directory.join("app-icon.png");
            process::write_if_changed(&path, icon.png(256)?)?;
            Some(std::path::absolute(path)?)
        } else {
            None
        };
        let entry = desktop_entry_with_icon(
            &project.config,
            &executable,
            &window_class,
            icon_path.as_deref(),
        );
        let path = directory.join(format!("{}.desktop", project.config.id));
        process::write_if_changed(&path, entry)?;
        eprintln!(
            "note: install the generated desktop menu entry with:\n  xdg-desktop-menu install --novendor {}",
            path.display()
        );
    }
    Ok(executable)
}

/// What Cargo made of the app.
#[derive(Debug, PartialEq, Eq)]
pub struct Compiled {
    pub executable: PathBuf,
    /// Every file that Cargo itself made, dependencies' too.
    pub files: Vec<PathBuf>,
}

/// Compiles the app. Cargo says where the executable is: a target in its
/// settings puts it in a directory of its own. A `packaged` one leaves out the
/// code that finds the files of an app in development. `rustc` gets the
/// arguments of that name.
fn compile(
    project: &Project,
    profile: Profile,
    features: &[String],
    packaged: bool,
    capture: bool,
    rustc: &[OsString],
) -> Result<Compiled> {
    let mut command = cargo(project, if rustc.is_empty() { "build" } else { "rustc" });
    command
        .args(profile.cargo_args())
        // Warnings and errors still go to the terminal.
        .arg("--message-format=json-render-diagnostics")
        .stdout(Stdio::piped());
    if packaged {
        command.env("INCULAR_PACKAGED", "1");
    }
    add_features(&mut command, features);
    if capture {
        crate::symbols::configure(&mut command, profile, false);
    }
    if !rustc.is_empty() {
        command.arg("--").args(rustc);
    }
    let mut cargo = command.spawn().context("cannot start cargo")?;
    let output = cargo.stdout.take().context("cargo has no output")?;
    let lines = BufReader::new(output).lines().map_while(Result::ok);
    let compiled = compiled(lines, &project.target);
    let status = cargo.wait().context("cannot wait for cargo")?;
    if !status.success() {
        bail!("cargo build failed with {status}");
    }
    compiled.with_context(|| format!("cargo named no executable for {}", project.target.name()))
}

/// Finds `target` among Cargo's JSON messages, one to a line.
pub fn compiled(messages: impl IntoIterator<Item = String>, target: &Target) -> Option<Compiled> {
    #[derive(Deserialize)]
    struct Message {
        target: MessageTarget,
        filenames: Vec<PathBuf>,
        executable: Option<PathBuf>,
    }
    #[derive(Deserialize)]
    struct MessageTarget {
        name: String,
        kind: Vec<String>,
    }
    let kind = match target {
        Target::Bin(_) => "bin",
        Target::Example(_) => "example",
    };
    let (mut executable, mut files) = (None, Vec::new());
    for line in messages {
        // Only artifacts have these fields.
        let Ok(message) = serde_json::from_str::<Message>(&line) else {
            continue;
        };
        let is_app =
            message.target.name == target.name() && message.target.kind.iter().any(|k| k == kind);
        if is_app && message.executable.is_some() {
            executable = message.executable;
        }
        files.extend(message.filenames);
    }
    Some(Compiled {
        executable: executable?,
        files,
    })
}

/// Compiles the app for an installer. `capture` leaves the symbols in, for
/// [`crate::symbols`] to keep.
pub(crate) fn compile_for_package(
    project: &Project,
    profile: Profile,
    features: Option<&[String]>,
    capture: bool,
) -> Result<Compiled> {
    let features = packaged_features(project, features);
    compile(project, profile, &features, true, capture, &[])
}

/// [`compile_for_package`] with arguments for `rustc`.
pub(crate) fn compile_with(
    project: &Project,
    profile: Profile,
    features: Option<&[String]>,
    rustc: &[OsString],
) -> Result<Compiled> {
    let features = packaged_features(project, features);
    compile(project, profile, &features, true, false, rustc)
}

fn packaged_features(project: &Project, features: Option<&[String]>) -> Vec<String> {
    let mut features = features.unwrap_or_default().to_vec();
    if cfg!(target_os = "macos") {
        features.extend(project.permission_features());
    }
    features
}

/// Puts `executable` and the app's files in one directory, which runs on any
/// computer it is copied to, and returns the executable there.
fn directory(project: &Project, files: &AppFiles, executable: &Path) -> Result<PathBuf> {
    let directory = project.generated_dir("desktop");
    let name = executable.file_name().context("the app has no file name")?;
    let copy = directory.join(name);
    process::copy_if_changed(executable, &copy)?;
    assets::package(files, &directory, &[AssetManifestFormat::Binary])?;
    Ok(copy)
}

/// Whether this computer needs an `.app` to see what the app declares.
fn needs_bundle(config: &AppConfig) -> bool {
    let declares = !config.permissions.names().is_empty()
        || !config.links.schemes.is_empty()
        || config.package.icon.is_some();
    cfg!(target_os = "macos") && declares
}

/// Makes `<name>.app` in `dir` around `executable` and the app's files, signed
/// ad hoc, and returns its path. Works on macOS only, which has `codesign`.
pub fn bundle(
    config: &AppConfig,
    files: &AppFiles,
    name: &str,
    executable: &Path,
    dir: &Path,
    icon: Option<&Icon>,
) -> Result<PathBuf> {
    let app = dir.join(format!("{name}.app"));
    write_bundle(&app, files, name, executable, info_plist(config, name))?;
    if let Some(icon) = icon {
        process::write_if_changed(&app.join("Contents/Resources/AppIcon.icns"), icon.icns()?)?;
    }
    process::run(
        Command::new("codesign")
            .args(["--force", "--sign", "-"])
            .arg(&app)
            .stdout(Stdio::null()),
    )?;
    Ok(app)
}

/// Writes the bundle `app` anew, without a signature.
pub(crate) fn write_bundle(
    app: &Path,
    files: &AppFiles,
    name: &str,
    executable: &Path,
    plist: String,
) -> Result<()> {
    // Signing seals the whole bundle, so it is rebuilt from scratch.
    if app.exists() {
        std::fs::remove_dir_all(app).with_context(|| format!("cannot clear {}", app.display()))?;
    }
    let contents = app.join("Contents");
    process::copy_if_changed(executable, &contents.join("MacOS").join(name))?;
    process::write_if_changed(&contents.join("Info.plist"), plist)?;
    let resources = contents.join("Resources");
    assets::package(files, &resources, &[AssetManifestFormat::Binary])
}

/// The macOS bundle's `Info.plist`.
#[must_use]
pub fn info_plist(config: &AppConfig, executable: &str) -> String {
    let mut entries = plist_entries(config, executable);
    if config.package.icon.is_some() {
        entries.push(("CFBundleIconFile", plist::string("AppIcon")));
    }
    plist::document(entries)
}

/// What every macOS bundle's `Info.plist` holds.
pub(crate) fn plist_entries(config: &AppConfig, executable: &str) -> plist::Entries {
    let mut entries = plist::shared_entries(config, executable);
    entries.extend([
        ("NSHighResolutionCapable", "<true/>".to_owned()),
        ("NSPrincipalClass", plist::string("NSApplication")),
    ]);
    entries
}

/// The desktop entry that puts the app in Linux's menus, and opens it for
/// `[links] schemes`. `window_class` is what its windows call themselves,
/// which ties them to the entry.
#[must_use]
pub fn desktop_entry(config: &AppConfig, executable: &Path, window_class: &str) -> String {
    desktop_entry_with_icon(config, executable, window_class, None)
}

/// A generated development entry uses the absolute icon file; packaged
/// entries continue using the installed icon theme name.
pub fn desktop_entry_with_icon(
    config: &AppConfig,
    executable: &Path,
    window_class: &str,
    icon_path: Option<&Path>,
) -> String {
    // The format's own escapes apply on top of the quoting of `Exec`.
    let escape = |text: &str| text.replace('\\', r"\\");
    let quote = |text: &str| {
        let mut quoted = String::from("\"");
        for character in text.chars() {
            match character {
                '"' | '`' | '$' | '\\' => quoted.extend(['\\', character]),
                '%' => quoted.push_str("%%"),
                other => quoted.push(other),
            }
        }
        quoted.push('"');
        escape(&quoted)
    };
    let program = quote(&executable.to_string_lossy());
    let mut entry = format!(
        "[Desktop Entry]\nType=Application\nName={}\nExec={program} %u\nTerminal=false\n",
        escape(&config.name),
    );
    let mut add = |key: &str, value: &str| {
        // Writing to a `String` can't fail.
        let _ = writeln!(entry, "{key}={value}");
    };
    let icon = icon_path.map_or_else(
        || config.id.clone(),
        |p| {
            escape(&p.to_string_lossy())
                .replace('\n', "\\n")
                .replace('\r', "\\r")
        },
    );
    add("Icon", &icon);
    add("StartupWMClass", &escape(window_class));
    if let Some(description) = &config.package.description {
        add("Comment", &escape(description));
    }
    add("Categories", config.package.category.freedesktop());
    let schemes = &config.links.schemes;
    if !schemes.is_empty() {
        let types = schemes.iter();
        let types: String = types
            .map(|scheme| format!("x-scheme-handler/{scheme};"))
            .collect();
        add("MimeType", &types);
    }
    if !config.shortcuts.is_empty() {
        let ids = (0..config.shortcuts.len()).map(|index| format!("shortcut{index};"));
        add("Actions", &ids.collect::<String>());
    }
    // Each has a group of its own after the entry's keys.
    for (index, shortcut) in config.shortcuts.iter().enumerate() {
        let _ = write!(
            entry,
            "\n[Desktop Action shortcut{index}]\nName={}\nExec={program} {}\n",
            escape(&shortcut.title),
            quote(&shortcut.link)
        );
    }
    entry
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
    let capture =
        crate::symbols::NativeCapture::new(profile, false, cfg!(target_os = "macos"), None);
    if capture.is_enabled() || project.flavor.is_some() || project.has_build_environment() {
        let built = build_with_capture(project, profile, features, capture)?;
        return process::run(
            Command::new(built)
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

/// Build and launch exactly the selected app, using the authenticated
/// DevTools service. The MCP stream owns stdout, never the child.
pub(crate) fn automation_command(
    project: &Project,
    profile: Profile,
    features: Option<&[String]>,
    app_args: &[String],
) -> Result<Command> {
    let mut features = features.unwrap_or_default().to_vec();
    features.push(project.automation_feature()?);
    let built = build(project, profile, Some(&features))?;
    let executable = if needs_bundle(&project.config) {
        built.join("Contents/MacOS").join(project.target.name())
    } else {
        built
    };
    let mut command = Command::new(executable);
    command
        .args(app_args)
        .env("CARGO_MANIFEST_DIR", &project.dir)
        .env("INCULAR_DEVTOOLS", "1")
        .current_dir(&project.dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    Ok(command)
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

/// Tells `incular` what desktops learn from the app itself. It reads this while
/// it is compiled.
fn declare(command: &mut Command, config: &AppConfig) {
    // Background tasks are kept under it.
    command.env("INCULAR_APP_ID", &config.id);
    if let Some(app) = app_variable(config) {
        command.env("INCULAR_APP", app);
    }
    if let Some(shortcuts) = shortcuts_variable(config) {
        command.env("INCULAR_SHORTCUTS", shortcuts);
    }
    // They hand a link over as an argument.
    if let Some(links) = links_variable(config) {
        command.env("INCULAR_LINKS", links);
    }
}

/// The app's id and its name, which its notifications show, as
/// `incular::notifications::DeclaredApp` reads them.
#[must_use]
pub fn app_variable(config: &AppConfig) -> Option<String> {
    let declared = config.permissions.notifications.is_some();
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
    if project.flavor.is_some() || project.has_build_environment() {
        bail!(
            "desktop hot-run cannot isolate flavor assets or build-only environment; use cargo incular run"
        );
    }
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
        .envs(project.config.build_variables())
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
