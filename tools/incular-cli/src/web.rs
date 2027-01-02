//! Web: compile the app to WebAssembly, let `wasm-bindgen` write the script
//! that loads it, and put both beside a page in `target/incular/<bin>/web`.
//! That directory is the whole site: any static web server can host it. The
//! sites that `run` serves are kept apart, so that the one to publish is always
//! what `build` wrote last.

pub mod bindgen;
pub mod browser;
mod devtools;
pub mod page;
pub mod server;
pub mod watch;

use crate::{
    assets,
    cli::ServeArgs,
    process,
    project::{Profile, Project, Selection},
};
use anyhow::{Context, Result, bail};
use incular_assets::{AppFiles, AssetManifestFormat, PACKAGE_DIRECTORY, startup_keys};
use page::{Page, SiteFiles};
use server::{Options, Report, Server, Site};
use sha2::{Digest as _, Sha256};
use std::{
    collections::BTreeSet,
    fmt::Write as _,
    io::Write as _,
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, Mutex},
    time::Duration,
};
use watch::{Inputs, Watch};

/// The browser's Rust target.
pub const TRIPLE: &str = "wasm32-unknown-unknown";

/// What a site is for. Each has a directory of its own under
/// `target/incular/<bin>`, since commands may run at the same time.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Purpose {
    /// `build web`: to publish.
    Publish,
    /// `run web` and `hot-run web`.
    Serve,
    /// `run web --screenshot`.
    Picture,
}

impl Purpose {
    #[must_use]
    pub const fn directory(self) -> &'static str {
        match self {
            Self::Publish => "web",
            Self::Serve => "web-run",
            Self::Picture => "web-screenshot",
        }
    }
}

/// Builds the site and returns its directory.
pub fn build(
    project: &Project,
    profile: Profile,
    features: Option<&[String]>,
    purpose: Purpose,
) -> Result<PathBuf> {
    // Before the build, which takes longer than finding a mistake here.
    let files = assets::collect(project)?;
    let bindgen = compile(project, profile, features, &[])?;
    package(project, profile, &bindgen, &files, purpose.directory())
}

/// Builds the app's module as it is in the site, but with its function names,
/// and returns it. [`build`] makes the one in the site.
pub(crate) fn program_with_names(
    project: &Project,
    profile: Profile,
    features: Option<&[String]>,
) -> Result<PathBuf> {
    let bindgen = compile(project, profile, features, &["-C", "strip=none"])?;
    let dir = project.generated_dir("size");
    clear(&dir)?;
    bind(&bindgen, &module(project, profile), "app", &dir, &[])?;
    Ok(dir.join("app_bg.wasm"))
}

/// Compiles the app, with arguments for `rustc` if any, and returns the
/// `wasm-bindgen` that reads the module.
fn compile(
    project: &Project,
    profile: Profile,
    features: Option<&[String]>,
    rustc: &[&str],
) -> Result<PathBuf> {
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
    let mut command = project.cargo(if rustc.is_empty() { "build" } else { "rustc" });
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
    if !rustc.is_empty() {
        command.arg("--").args(rustc);
    } else if crate::symbols::enabled(profile, false) {
        crate::symbols::configure(&mut command, profile, true);
    }
    process::run(&mut command)?;
    Ok(bindgen)
}

/// Writes `module` and the script that loads it into `dir`, as `<name>_bg.wasm`
/// and `<name>.js`.
fn bind(bindgen: &Path, module: &Path, name: &str, dir: &Path, options: &[&str]) -> Result<()> {
    process::run(
        Command::new(bindgen)
            .args(["--target", "web", "--no-typescript"])
            .args(options)
            .args(["--out-name", name, "--out-dir"])
            .arg(dir)
            .arg(module),
    )
}

/// The module Cargo writes.
pub(crate) fn module(project: &Project, profile: Profile) -> PathBuf {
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
fn package(
    project: &Project,
    profile: Profile,
    bindgen: &Path,
    files: &AppFiles,
    name: &str,
) -> Result<PathBuf> {
    let site = project.generated_dir(name);
    // Written aside, and by this process alone, so that a page that is open
    // meanwhile finds its files.
    let staging = project.generated_dir(&format!("{name}.{}", std::process::id()));
    let written = write_site(project, profile, bindgen, files, &staging)
        .and_then(|()| replace(&site, &staging));
    if written.is_err() {
        // The first error is the one to report.
        let _ = clear(&staging);
    }
    written.map(|()| site)
}

/// Puts the directory `new` in the place of `current`, which stays when that
/// fails.
pub fn replace(current: &Path, new: &Path) -> Result<()> {
    let old = new.with_added_extension("old");
    clear(&old)?;
    let had_one = current.exists();
    let put = |from: &Path, to: &Path| {
        std::fs::rename(from, to).with_context(|| format!("cannot write {}", to.display()))
    };
    if had_one {
        put(current, &old)?;
    }
    put(new, current).inspect_err(|_| {
        if had_one {
            // The error says what went wrong already.
            let _ = std::fs::rename(&old, current);
        }
    })?;
    // Best effort: on Windows a file that is being served can't go yet. The
    // next build of this process or `cargo incular clean` removes it.
    let _ = clear(&old);
    Ok(())
}

fn write_site(
    project: &Project,
    profile: Profile,
    bindgen: &Path,
    files: &AppFiles,
    staging: &Path,
) -> Result<()> {
    let module = module(project, profile);
    clear(staging)?;
    std::fs::create_dir_all(staging)
        .with_context(|| format!("cannot create {}", staging.display()))?;
    let overlay = overlay(project);
    for file in watch::files(&overlay, |_| false) {
        // A link to a directory is neither.
        if file.is_file() {
            let name = file.strip_prefix(&overlay).expect("found under it");
            process::copy_if_changed(&file, &staging.join(name))?;
        }
    }
    // A browser that kept an older version's files must not mix the two.
    let script = format!("{}-{}", project.target.name(), digest([&module])?);
    let options: &[&str] = match profile {
        Profile::Debug => &[],
        // `web_artifact` keeps the names and takes them out of the site.
        _ if crate::symbols::enabled(profile, false) => &["--remove-producers-section"],
        _ => &["--remove-name-section", "--remove-producers-section"],
    };
    bind(bindgen, &module, &script, staging, options)?;
    crate::symbols::web_artifact(
        project,
        profile,
        &staging.join(format!("{script}_bg.wasm")),
        staging,
    )?;

    let files = write_files(files, staging)?;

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
        files: files.as_ref(),
    };
    let page = page
        .render(&template)
        .with_context(|| format!("in {}", custom.display()))?;
    process::write_if_changed(&staging.join("index.html"), page)
}

/// Puts the app's files in `site`, in a directory named after their contents:
/// a browser or a cache that has an older version's can't mix the two.
pub fn write_files(files: &AppFiles, site: &Path) -> Result<Option<SiteFiles>> {
    if files.is_empty() {
        return Ok(None);
    }
    let format = AssetManifestFormat::WebJson;
    assets::package(files, site, &[format])?;
    let written = site.join(PACKAGE_DIRECTORY);
    let metadata = files.metadata(format);
    let names = metadata.iter().map(|(name, _)| *name);
    // The manifest and the index have the names of all the others.
    let contents: Vec<_> = names
        .clone()
        .chain(files.keys())
        .map(|key| written.join(key))
        .collect();
    let directory = format!("{PACKAGE_DIRECTORY}-{}", digest(&contents)?);
    let renamed = site.join(&directory);
    std::fs::rename(&written, &renamed)
        .with_context(|| format!("cannot write {}", renamed.display()))?;
    let [(_, index), _] = &metadata;
    let started = startup_keys(index).map_err(anyhow::Error::msg)?;
    let preload = names.map(str::to_owned).chain(started).collect();
    Ok(Some(SiteFiles { directory, preload }))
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

/// Twelve digits that differ between two builds of `files`.
fn digest(files: impl IntoIterator<Item = impl AsRef<Path>>) -> Result<String> {
    let mut digest = Sha256::new();
    for file in files {
        let file = file.as_ref();
        let bytes =
            std::fs::read(file).with_context(|| format!("cannot read {}", file.display()))?;
        // The length keeps apart where one file ends and the next begins.
        digest.update((bytes.len() as u64).to_le_bytes());
        digest.update(bytes);
    }
    let mut digits = String::new();
    for byte in digest.finalize().iter().take(6) {
        // Writing to a `String` can't fail.
        let _ = write!(digits, "{byte:02x}");
    }
    Ok(digits)
}

/// Builds and serves the app, opens it in the browser, and shows its log
/// until Ctrl-C.
pub fn run(
    project: &Project,
    profile: Profile,
    features: Option<&[String]>,
    serve: &ServeArgs,
    devtools: bool,
) -> Result<()> {
    let configured;
    let features = if devtools {
        if profile != Profile::Debug {
            bail!("--devtools requires a debug web build");
        }
        let mut selected = features
            .map(<[String]>::to_vec)
            .unwrap_or_else(|| project.web_features());
        let feature = project.automation_feature()?;
        if !selected.contains(&feature) {
            selected.push(feature);
        }
        configured = selected;
        Some(configured.as_slice())
    } else {
        features
    };
    let site = site(project, build(project, profile, features, Purpose::Serve)?);
    start(project, site, serve, false, devtools)?.wait();
    Ok(())
}

/// Like [`run`], and builds again and reloads the page whenever a file of the
/// app changes. A build that fails leaves the page as it is.
pub fn hot_run(
    selection: &Selection,
    features: Option<&[String]>,
    serve: &ServeArgs,
) -> Result<()> {
    let mut project = Project::find(selection)?;
    let mut watch = Watch::new(inputs(&project));
    let built = build(&project, Profile::Debug, features, Purpose::Serve)?;
    watch.set(inputs(&project), false);
    let server = start(&project, site(&project, built), serve, true, false)?;
    eprintln!("Save a file to build again and reload the page");
    loop {
        watch.wait();
        // `Incular.toml` and `Cargo.toml` may have changed too.
        let built = Project::find(selection).and_then(|found| {
            project = found;
            build(&project, Profile::Debug, features, Purpose::Serve)
        });
        watch.set(inputs(&project), built.is_err());
        match built {
            Ok(built) => {
                server.publish(site(&project, built));
                eprintln!("Reloaded");
            }
            Err(error) => eprintln!("error: {error:#}\nThe page keeps the last build"),
        }
    }
}

/// What a debug build of the app reads.
fn inputs(project: &Project) -> Inputs {
    let listed = module(project, Profile::Debug).with_extension("d");
    let sources = std::fs::read_to_string(listed)
        .map(|text| watch::sources(&text))
        .unwrap_or_default();
    let mut files: BTreeSet<PathBuf> = sources
        .into_iter()
        // Relative names are relative to where Cargo ran.
        .map(|file| project.dir.join(file))
        // Build scripts write theirs during the build.
        .filter(|file| !file.starts_with(&project.target_dir))
        .chain([project.main_source().to_path_buf()])
        .collect();
    let directories: BTreeSet<PathBuf> = files
        .iter()
        .filter(|file| file.extension().is_some_and(|extension| extension == "rs"))
        .filter_map(|file| file.parent().map(Path::to_path_buf))
        .collect();
    // The manifests of the app, its workspace and its local crates.
    let manifests: BTreeSet<PathBuf> = directories
        .iter()
        .flat_map(|directory| directory.ancestors())
        .map(|directory| directory.join("Cargo.toml"))
        .filter(|manifest| manifest.is_file())
        .collect();
    files.extend(manifests);
    files.insert(project.manifest.clone());
    files.insert(project.dir.join(crate::config::FILE_NAME));
    let mut whole = BTreeSet::from([overlay(project), project.dir.join("assets")]);
    let included = project.config.assets.include.iter().flatten();
    let included = included.map(|path| project.dir.join(path));
    whole.extend(included.filter(|path| path.is_dir()));
    // A mistake in the list of files stops the build, which says what it is.
    if let Ok(shipped) = assets::collect(project) {
        for path in shipped.keys().map(|key| shipped.path(key)) {
            let directory = path.parent().filter(|directory| *directory != project.dir);
            whole.extend(directory.map(Path::to_path_buf));
            files.insert(path);
        }
    }
    Inputs {
        files,
        sources: directories,
        crates: project.local_crates(),
        whole,
        ignored: project.target_dir.clone(),
    }
}

fn site(project: &Project, dir: PathBuf) -> Site {
    Site {
        dir,
        base: project.config.web.base.clone(),
    }
}

fn start(
    project: &Project,
    site: Site,
    serve: &ServeArgs,
    reload: bool,
    devtools: bool,
) -> Result<Server> {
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
    let server = if devtools {
        Server::start_with_devtools(site, serve.port, options, project.config.name.clone())?
    } else {
        Server::start(site, serve.port, options)?
    };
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
    let dir = build(project, profile, features, Purpose::Picture)?;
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
            "the app drew nothing within {} s; see {}. When the log is empty, `main` may have \
             returned an error, which a page does not show, or need a longer --wait",
            wait.as_secs(),
            log_path.display()
        );
    }
    Ok(())
}
