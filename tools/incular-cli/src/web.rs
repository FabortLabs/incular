//! Web: compile the app to WebAssembly, let `wasm-bindgen` write the script
//! that loads it, and put both beside a page in `target/incular/<bin>/web`.
//! That directory is the whole site: any static web server can host it.

pub mod bindgen;
pub mod browser;
pub mod page;
pub mod server;
pub mod watch;

use crate::{
    cli::ServeArgs,
    process,
    project::{Profile, Project, Selection},
};
use anyhow::{Context, Result, bail};
use page::Page;
use server::{Options, Report, Server, Site};
use sha2::{Digest as _, Sha256};
use std::{
    fmt::Write as _,
    io::Write as _,
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, Mutex},
    time::Duration,
};
use watch::Watch;

/// The browser's Rust target.
pub const TRIPLE: &str = "wasm32-unknown-unknown";

/// Builds the site and returns its directory.
pub fn build(project: &Project, profile: Profile, features: Option<&[String]>) -> Result<PathBuf> {
    let configured = project.web_features();
    let features = features.unwrap_or(&configured);
    if !has_target() {
        bail!("Rust can't build for browsers yet: run `rustup target add {TRIPLE}`");
    }
    let graph = project.build_graph(TRIPLE, features)?;
    let (Some(_), Some(bindgen)) = (graph.version("incular-web"), graph.version("wasm-bindgen"))
    else {
        bail!(
            "{} doesn't enable incular's `web` feature; add `web = [\"incular/web\"]` under \
             [features] in its Cargo.toml",
            project.package
        );
    };
    let bindgen = bindgen::find(bindgen, project.is_offline())?;
    let mut command = project.cargo("build");
    command
        .args(["--target", TRIPLE, "--no-default-features"])
        .args(profile.cargo_args());
    // Browsers can't read Rust's debug information, and with it `counter` is a
    // module of 660 MB, which `wasm-bindgen` reads after each edit. Panics
    // still say where they came from.
    let debug = "CARGO_PROFILE_DEV_DEBUG";
    if profile == Profile::Debug && std::env::var_os(debug).is_none() {
        command.env(debug, "0");
    }
    if !features.is_empty() {
        command.arg("--features").arg(features.join(","));
    }
    process::run(&mut command)?;
    package(project, profile, &bindgen)
}

/// The module Cargo writes.
fn module(project: &Project, profile: Profile) -> PathBuf {
    project
        .target_dir
        .join(TRIPLE)
        .join(profile.dir())
        .join(project.target.output_path(".wasm"))
}

/// Whether the Rust toolchain can build for browsers, however it was
/// installed. A toolchain that can't say is given a try.
fn has_target() -> bool {
    process::probe(Command::new("rustc").args(["--print", "target-libdir", "--target", TRIPLE]))
        .is_none_or(|dir| Path::new(dir.trim()).is_dir())
}

/// Writes the site for the module that Cargo built.
fn package(project: &Project, profile: Profile, bindgen: &Path) -> Result<PathBuf> {
    let site = project.generated_dir("web");
    // Written aside, so that a page that is open meanwhile finds its files,
    // and by this process alone: `build web` may run beside `hot-run web`.
    let staging = project.generated_dir(&format!("web.{}", std::process::id()));
    let written = write_site(project, profile, bindgen, &staging).and_then(|()| {
        clear(&site)?;
        std::fs::rename(&staging, &site).with_context(|| format!("cannot write {}", site.display()))
    });
    if written.is_err() {
        // The first error is the one to report.
        let _ = clear(&staging);
    }
    written.map(|()| site)
}

fn write_site(project: &Project, profile: Profile, bindgen: &Path, staging: &Path) -> Result<()> {
    let module = module(project, profile);
    clear(staging)?;
    std::fs::create_dir_all(staging)
        .with_context(|| format!("cannot create {}", staging.display()))?;
    let overlay = overlay(project);
    for file in watch::tree(&overlay) {
        if file.is_file() {
            let name = file.strip_prefix(&overlay).expect("found under it");
            process::copy_if_changed(&file, &staging.join(name))?;
        }
    }
    // A browser that kept an older version's files must not mix the two.
    let script = format!("{}-{}", project.target.name(), digest(&module)?);
    let mut command = Command::new(bindgen);
    command
        .args(["--target", "web", "--no-typescript"])
        .args(["--out-name", &script, "--out-dir"])
        .arg(staging);
    if profile != Profile::Debug {
        command.args(["--remove-name-section", "--remove-producers-section"]);
    }
    process::run(command.arg(&module))?;
    if profile != Profile::Debug {
        optimize(&staging.join(format!("{script}_bg.wasm")))?;
    }

    let custom = overlay.join("index.html");
    let template = match std::fs::read_to_string(&custom) {
        Ok(template) => template,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => page::DEFAULT.to_owned(),
        Err(error) => {
            return Err(error).with_context(|| format!("cannot read {}", custom.display()));
        }
    };
    let page = Page {
        name: &project.config.name,
        base: project.config.web.base.as_deref(),
        icon: page::ICONS
            .into_iter()
            .find(|icon| staging.join(icon).is_file()),
        script: &script,
    };
    let page = page
        .render(&template)
        .with_context(|| format!("in {}", custom.display()))?;
    process::write_if_changed(&staging.join("index.html"), page)
}

/// The app's own files for the site.
fn overlay(project: &Project) -> PathBuf {
    project.dir.join("platform").join("web")
}

fn clear(dir: &Path) -> Result<()> {
    match std::fs::remove_dir_all(dir) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            Err(error).with_context(|| format!("cannot clear {}", dir.display()))
        }
        _ => Ok(()),
    }
}

/// Twelve digits that differ between two builds.
fn digest(module: &Path) -> Result<String> {
    let bytes =
        std::fs::read(module).with_context(|| format!("cannot read {}", module.display()))?;
    let mut digits = String::new();
    for byte in Sha256::digest(bytes).iter().take(6) {
        // Writing to a `String` can't fail.
        let _ = write!(digits, "{byte:02x}");
    }
    Ok(digits)
}

/// Shrinks the module with Binaryen's `wasm-opt` when it is installed.
fn optimize(module: &Path) -> Result<()> {
    if process::probe(Command::new("wasm-opt").arg("--version")).is_none() {
        eprintln!("Binaryen's `wasm-opt` would make the app smaller; it is not installed");
        return Ok(());
    }
    let smaller = module.with_extension("opt");
    // The compiler's defaults, which a stripped module no longer lists.
    let enabled = [
        "bulk-memory",
        "multivalue",
        "mutable-globals",
        "nontrapping-float-to-int",
        "reference-types",
        "sign-ext",
    ]
    .map(|feature| format!("--enable-{feature}"));
    process::run(
        Command::new("wasm-opt")
            .arg("-Oz")
            .args(enabled)
            .arg(module)
            .arg("-o")
            .arg(&smaller),
    )?;
    std::fs::rename(&smaller, module).with_context(|| format!("cannot write {}", module.display()))
}

/// Builds and serves the app, opens it in the browser, and shows its log
/// until Ctrl-C.
pub fn run(
    project: &Project,
    profile: Profile,
    features: Option<&[String]>,
    serve: &ServeArgs,
) -> Result<()> {
    let site = site(project, build(project, profile, features)?);
    start(project, site, serve, false)?.wait();
    Ok(())
}

/// Like [`run`], and builds again and reloads the page whenever a file of the
/// app changes. A build that fails leaves the page as it is.
pub fn hot_run(
    selection: &Selection,
    features: Option<&[String]>,
    serve: &ServeArgs,
) -> Result<()> {
    let project = Project::find(selection)?;
    let mut watch = Watch::default();
    watch.set_files(inputs(&project));
    let built = build(&project, Profile::Debug, features)?;
    watch.set_files(inputs(&project));
    let server = start(&project, site(&project, built), serve, true)?;
    eprintln!("Save a file to build again and reload the page");
    loop {
        watch.wait();
        // `Incular.toml` and `Cargo.toml` may have changed too.
        let rebuilt = Project::find(selection).and_then(|project| {
            let built = build(&project, Profile::Debug, features)?;
            Ok((inputs(&project), site(&project, built)))
        });
        match rebuilt {
            Ok((files, site)) => {
                watch.set_files(files);
                server.publish(site);
                eprintln!("Reloaded");
            }
            Err(error) => eprintln!("error: {error:#}\nThe page keeps the last build"),
        }
    }
}

/// The files that a debug build of the app reads.
fn inputs(project: &Project) -> Vec<PathBuf> {
    let listed = module(project, Profile::Debug).with_extension("d");
    let sources = std::fs::read_to_string(listed)
        .map(|text| watch::sources(&text))
        .unwrap_or_default();
    let mut files = vec![
        project.manifest.clone(),
        project.dir.join(crate::config::FILE_NAME),
        project.main_source().to_path_buf(),
    ];
    // Relative names are relative to where Cargo ran.
    files.extend(sources.into_iter().map(|file| project.dir.join(file)));
    files.extend(watch::tree(&overlay(project)));
    files
}

fn site(project: &Project, dir: PathBuf) -> Site {
    Site {
        dir,
        base: project.config.web.base.clone(),
    }
}

fn start(project: &Project, site: Site, serve: &ServeArgs, reload: bool) -> Result<Server> {
    let options = Options {
        reload,
        hold: None,
        report: Box::new(|report| {
            if let Some(line) = log_line(&report) {
                // Nobody may be reading any more.
                let _ = writeln!(std::io::stdout(), "{line}");
            }
        }),
    };
    let server = Server::start(site, serve.port, options)?;
    let url = server.url();
    eprintln!("Serving {} at {url} (Ctrl-C to stop)", project.config.name);
    if !serve.no_open {
        browser::open(&url);
    }
    Ok(server)
}

/// How the terminal and the log show `report`.
#[must_use]
pub fn log_line(report: &Report) -> Option<String> {
    match report {
        Report::Ready => None,
        Report::Uncaught(text) => Some(format!("uncaught error: {text}")),
        Report::Console(kind, text) if kind == "warn" || kind == "error" => {
            Some(format!("{kind}: {text}"))
        }
        Report::Console(_, text) => Some(text.clone()),
    }
}

/// Builds the app, opens it in a headless browser, waits, and saves a picture
/// to `path` and the page's log beside it. Fails when the app drew nothing or
/// left an error unhandled, so it also checks a build in CI.
pub fn screenshot(
    project: &Project,
    profile: Profile,
    features: Option<&[String]>,
    path: &Path,
    wait: Duration,
) -> Result<()> {
    // There is no point building without one.
    let browser = browser::chrome().context(
        "--screenshot needs Chrome, Chromium or Edge; install one or set CHROME_EXECUTABLE",
    )?;
    let dir = build(project, profile, features)?;
    let path = std::path::absolute(path).context("bad --screenshot path")?;
    let log_path = path.with_extension("log");
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("cannot create {}", parent.display()))?;
    }
    if path.exists() {
        std::fs::remove_file(&path)
            .with_context(|| format!("cannot replace {}", path.display()))?;
    }
    let reports = Arc::new(Mutex::new(Vec::new()));
    let sink = reports.clone();
    let options = Options {
        reload: false,
        hold: Some(wait),
        report: Box::new(move |report| sink.lock().expect("no holder panics").push(report)),
    };
    // Any free port: a server of `run web` may hold the usual one.
    let server = Server::start(site(project, dir), Some(0), options)?;
    let profile = project.generated_dir("web-browser");
    clear(&profile)?;
    let limit = wait + Duration::from_secs(60);
    let taken = browser::screenshot(&browser, &server.url(), &path, &profile, limit);
    // Best effort: the browser's last processes may still write to it.
    let _ = clear(&profile);

    let reports = std::mem::take(&mut *reports.lock().expect("no holder panics"));
    let log: String = reports
        .iter()
        .filter_map(log_line)
        .map(|line| line + "\n")
        .collect();
    process::write_if_changed(&log_path, log)?;
    taken?;
    if reports
        .iter()
        .any(|report| matches!(report, Report::Uncaught(_)))
    {
        bail!("the app failed; see {}", log_path.display());
    }
    if !reports.contains(&Report::Ready) {
        bail!(
            "the app drew nothing within {} s; see {}",
            wait.as_secs(),
            log_path.display()
        );
    }
    Ok(())
}
