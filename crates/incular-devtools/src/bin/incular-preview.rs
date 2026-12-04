//! Start a design-system-neutral Incular widget preview on WebGPU.

#[path = "preview/browser.rs"]
mod browser;
#[path = "preview/watch.rs"]
mod watch;

use std::{
    env,
    error::Error,
    ffi::OsString,
    fs,
    io::{self, BufRead, Write},
    path::PathBuf,
    process::{self, ExitCode},
    sync::Arc,
    time::Instant,
};

use incular_devtools::{
    preview_project::PreviewProject,
    preview_web_build::{PreviewCargoNetworkPolicy, PreviewLockPolicy},
    preview_web_host::{PreparedPreviewWebHost, PreviewWebHostError, PreviewWebHostOptions},
};
use serde_json::{Value, json};

const USAGE: &str = "Usage: incular-preview start [PROJECT_DIR] [OPTIONS]

Options:
  --web-server           Serve without opening a browser
  --headless             Launch the browser without a window
  --machine              Write one JSON event per line to stdout
  --watch                Rebuild on Rust source saves (requires preview-watch)
  --no-watch             Do not rebuild automatically
  --restart-on-stdin     Rebuild on a line containing restart, keeping the entry URL
  --locked               Do not reconcile the generated Cargo.lock
  --offline              Use cached Cargo dependencies only (default)
  --online               Allow Cargo to fetch missing preview dependencies
  --host-manifest PATH   Override the generated Cargo manifest template
  --target-dir PATH      Reuse an absolute or invocation-relative Cargo cache
  --wasm-bindgen PATH    Binding generator (defaults to WASM_BINDGEN or PATH)
  --help                 Show this command's usage

The host uses WebGPU, and Cargo uses one build job.";

const HOST_MANIFEST: &str = concat!(
    "[package]\nname = 'incular-preview-host'\nversion = '0.0.0'\nedition = '2024'\n",
    "[workspace]\nresolver = '3'\n",
    "[lib]\ncrate-type = ['cdylib']\n",
    "[dependencies]\nwasm-bindgen = '0.2'\n",
    "[dependencies.incular]\nversion = '=",
    env!("CARGO_PKG_VERSION"),
    "'\n",
    "default-features = false\nfeatures = ['webgpu']\n",
);

#[derive(Default)]
struct Args {
    project: Vec<PathBuf>,
    server: bool,
    headless: bool,
    machine: bool,
    restart_on_stdin: bool,
    watch: Option<bool>,
    locked: bool,
    network: Option<PreviewCargoNetworkPolicy>,
    host_manifest: Option<PathBuf>,
    target_dir: Option<PathBuf>,
    wasm_bindgen: Option<OsString>,
}

fn parse(mut input: impl Iterator<Item = OsString>) -> Result<Option<Args>, String> {
    let Some(command) = input.next() else {
        return Ok(None);
    };
    if command == "--help" || command == "-h" {
        return Ok(None);
    }
    if command != "start" {
        return Err(format!(
            "unknown preview command: {}",
            command.to_string_lossy()
        ));
    }
    let mut args = Args::default();
    let mut positional = false;
    while let Some(arg) = input.next() {
        if !positional && arg.to_string_lossy().starts_with('-') {
            match arg.to_str() {
                Some("--") => positional = true,
                Some("--help" | "-h") => return Ok(None),
                Some("--web-server") => args.server = true,
                Some("--headless") => args.headless = true,
                Some("--machine") => args.machine = true,
                Some("--restart-on-stdin") => args.restart_on_stdin = true,
                Some("--watch") => args.watch = Some(true),
                Some("--no-watch") => args.watch = Some(false),
                Some("--locked") => args.locked = true,
                Some("--offline" | "--online") => {
                    let chosen = if arg == "--online" {
                        PreviewCargoNetworkPolicy::Allow
                    } else {
                        PreviewCargoNetworkPolicy::Offline
                    };
                    if args.network.is_some_and(|previous| previous != chosen) {
                        return Err("--offline and --online cannot be combined".into());
                    }
                    args.network = Some(chosen);
                }
                Some("--host-manifest") => {
                    args.host_manifest =
                        Some(input.next().ok_or("--host-manifest needs a path")?.into());
                }
                Some("--target-dir") => {
                    args.target_dir = Some(input.next().ok_or("--target-dir needs a path")?.into());
                }
                Some("--wasm-bindgen") => {
                    args.wasm_bindgen = Some(input.next().ok_or("--wasm-bindgen needs a path")?);
                }
                _ => return Err(format!("unknown preview option: {}", arg.to_string_lossy())),
            }
        } else {
            args.project.push(arg.into());
        }
    }
    Ok(Some(args))
}

fn report(machine: bool, event: &str, params: Value, plain: &str) -> io::Result<()> {
    let mut stdout = io::stdout().lock();
    if machine {
        serde_json::to_writer(&mut stdout, &json!([{ "event": event, "params": params }]))?;
        writeln!(stdout)?;
    } else {
        writeln!(stdout, "{plain}")?;
    }
    stdout.flush()
}

// A blocking input reader on its own thread does not delay listener or
// browser shutdown when the terminal is still open. Keep at most one
// pending restart while Cargo is building the previous request.
fn restart_requests() -> io::Result<tokio::sync::mpsc::Receiver<()>> {
    let (sender, receiver) = tokio::sync::mpsc::channel(1);
    std::thread::Builder::new()
        .name("preview restart input".into())
        .spawn(move || {
            let mut input = io::stdin().lock();
            let mut candidate = [0; 8];
            let mut used = 0usize;
            while let Ok(buffer) = input.fill_buf() {
                if buffer.is_empty() || sender.is_closed() {
                    break;
                }
                let consumed = buffer.len();
                for &byte in buffer {
                    if byte == b'\n' {
                        if (used == 7 && &candidate[..7] == b"restart")
                            || (used == 8 && &candidate == b"restart\r")
                        {
                            let _ = sender.try_send(());
                        }
                        used = 0;
                    } else if used < candidate.len() {
                        candidate[used] = byte;
                        used += 1;
                    } else {
                        used = candidate.len() + 1;
                    }
                }
                input.consume(consumed);
            }
        })?;
    Ok(receiver)
}

struct BuildOptions {
    manifest: String,
    target: PathBuf,
    cargo: OsString,
    bindgen: OsString,
    lock_policy: PreviewLockPolicy,
}

impl BuildOptions {
    fn options(&self) -> PreviewWebHostOptions<'_> {
        PreviewWebHostOptions {
            sdk_version: env!("CARGO_PKG_VERSION"),
            host_manifest: &self.manifest,
            target_dir: &self.target,
            cargo: &self.cargo,
            wasm_bindgen: &self.bindgen,
            lock_policy: self.lock_policy,
        }
    }
}

async fn publish(
    gallery: &PreparedPreviewWebHost,
    server: &mut incular_devtools::preview_web_server::PreviewWebServer,
    _manual: bool,
) -> io::Result<bool> {
    #[cfg(feature = "preview-watch")]
    if !_manual {
        return gallery.publish_changed_to(server).await;
    }
    gallery.publish_to(server).await.map(|()| true)
}

async fn wait_for_browser(
    browser: &mut Option<browser::BrowserProcess>,
) -> io::Result<process::ExitStatus> {
    match browser.as_mut() {
        Some(browser) => browser.wait().await,
        None => std::future::pending().await,
    }
}

fn run(args: Args) -> Result<(), Box<dyn Error>> {
    let startup = Instant::now();
    let invocation = env::current_dir()?;
    let project = PreviewProject::locate(&invocation, &args.project)?;
    let browser = (!args.server)
        .then(browser::Browser::discover)
        .transpose()?;
    report(
        args.machine,
        "widget_preview.initializing",
        json!({ "pid": process::id() }),
        "Building the WebGPU preview…",
    )?;
    let manifest = args
        .host_manifest
        .map(fs::read_to_string)
        .transpose()?
        .unwrap_or_else(|| HOST_MANIFEST.to_owned());
    let target = args.target_dir.map_or_else(
        || project.scaffold_path().join("target"),
        |path| invocation.join(path),
    );
    let cargo = env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let bindgen = args
        .wasm_bindgen
        .or_else(|| env::var_os("WASM_BINDGEN"))
        .unwrap_or_else(|| "wasm-bindgen".into());
    let build = Arc::new(BuildOptions {
        manifest,
        target,
        cargo,
        bindgen,
        lock_policy: if args.locked {
            PreviewLockPolicy::Locked
        } else {
            PreviewLockPolicy::ReconcileWorkspace
        },
    });
    let auto_watch = args
        .watch
        .unwrap_or(cfg!(feature = "preview-watch") && !args.restart_on_stdin);
    let (mut session, mut source_watch, prepared) = watch::BuildSession::prepare(
        project,
        &build.options(),
        auto_watch,
        args.network.unwrap_or_default(),
    )?;
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let mut server = if args.restart_on_stdin || auto_watch {
                prepared.serve_live_reloadable().await?
            } else {
                prepared.serve().await?
            };
            let initial_count = prepared.preview_count();
            drop(prepared);
            let mut restarts = args.restart_on_stdin.then(restart_requests).transpose()?;
            let mut browser = browser
                .map(|browser| browser.launch(server.url(), args.headless))
                .transpose()?;
            // A local machine diagnostic, not analytics. It ends at
            // successful publication and launch, not at first paint.
            report(
                args.machine,
                "widget_preview.started",
                json!({
                    "url": server.url().as_str(),
                    "previewCount": initial_count,
                    "startupMillis": startup.elapsed().as_secs_f64() * 1000.,
                }),
                &format!("Serving the WebGPU preview at {}", server.url()),
            )?;
            let stop = tokio::signal::ctrl_c();
            tokio::pin!(stop);
            let mut in_flight = None;
            let status = loop {
                let (manual, refresh_metadata) = tokio::select! {
                    result = &mut stop => break result.map(|()| None),
                    status = wait_for_browser(&mut browser) => break status.map(Some),
                    request = async { restarts.as_mut().unwrap().recv().await }, if restarts.is_some() => {
                        if request.is_none() {
                            restarts = None;
                            continue;
                        }
                        (true, true)
                    }
                    update = source_watch.next() => match update {
                        Ok(metadata) => (false, metadata),
                        Err(error) => break Err(error),
                    },
                };

                let build = build.clone();
                let task = in_flight.insert(tokio::task::spawn_blocking(move || {
                    let result = session.rebuild(&build.options(), refresh_metadata);
                    (session, result)
                }));
                let (resumed, result): (_, Result<_, PreviewWebHostError>) = tokio::select! {
                    biased;
                    result = &mut stop => break result.map(|()| None),
                    status = wait_for_browser(&mut browser) => break status.map(Some),
                    result = task => result?,
                };
                in_flight = None;
                session = resumed;
                let result: Result<_, Box<dyn Error>> = async {
                    let gallery = result?;
                    let published = publish(&gallery, &mut server, manual).await?;
                    Ok(published.then(|| gallery.preview_count()))
                }.await;
                match result {
                    Ok(Some(count)) => report(
                        args.machine,
                        "widget_preview.restarted",
                        json!({ "url": server.url().as_str(), "previewCount": count }),
                        &format!("Rebuilt the WebGPU preview at {}", server.url()),
                    )?,
                    Ok(None) => {}
                    Err(error) => report(
                        args.machine,
                        "widget_preview.restartFailed",
                        json!({ "url": server.url().as_str(), "error": error.to_string() }),
                        &format!("Preview rebuild failed; serving the previous build: {error}"),
                    )?,
                }
            };
            server.close().await;
            let closed = if let Some(browser) = browser {
                browser.close().await
            } else {
                Ok(())
            };
            // Close the listener and tab immediately, but reap our in-flight
            // Cargo job before the CLI exits instead of leaving a live child.
            if let Some(task) = in_flight {
                let _ = task.await;
            }
            closed?;
            if let Some(status) = status?
                && !status.success()
            {
                return Err(
                    io::Error::other(format!("preview browser exited with {status}")).into(),
                );
            }
            Ok(())
        })
}

fn main() -> ExitCode {
    match parse(env::args_os().skip(1)) {
        Ok(Some(args)) => match run(args) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("incular-preview: {error}");
                ExitCode::FAILURE
            }
        },
        Ok(None) => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{error}\n\n{USAGE}");
            ExitCode::from(2)
        }
    }
}
