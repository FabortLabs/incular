//! Start a design-system-neutral Incular widget preview on WebGPU.

#[path = "preview/browser.rs"]
mod browser;

use std::{
    env,
    error::Error,
    ffi::OsString,
    fs,
    io::{self, BufRead, Write},
    path::PathBuf,
    process::{self, ExitCode},
    sync::Arc,
};

use incular_devtools::{
    preview_project::PreviewProject,
    preview_web_build::PreviewLockPolicy,
    preview_web_host::{PreparedPreviewWebHost, PreviewWebHostOptions},
};
use serde_json::{Value, json};

const USAGE: &str = "Usage: incular-preview start [PROJECT_DIR] [OPTIONS]

Options:
  --web-server           Serve without opening a browser
  --headless             Launch the browser without a window
  --machine              Write one JSON event per line to stdout
  --restart-on-stdin     Rebuild on a line containing restart, keeping the entry URL
  --locked               Do not reconcile the generated Cargo.lock
  --host-manifest PATH   Override the generated Cargo manifest template
  --target-dir PATH      Reuse an absolute or invocation-relative Cargo cache
  --wasm-bindgen PATH    Binding generator (defaults to WASM_BINDGEN or PATH)
  --help                 Show this command's usage

The host uses WebGPU; Cargo runs offline and uses one build job.";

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
    locked: bool,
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
                Some("--locked") => args.locked = true,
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

fn run(args: Args) -> Result<(), Box<dyn Error>> {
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
    let prepare = Arc::new(move || {
        PreparedPreviewWebHost::prepare(
            &project,
            &PreviewWebHostOptions {
                sdk_version: env!("CARGO_PKG_VERSION"),
                host_manifest: &manifest,
                target_dir: &target,
                cargo: &cargo,
                wasm_bindgen: &bindgen,
                lock_policy: if args.locked {
                    PreviewLockPolicy::Locked
                } else {
                    PreviewLockPolicy::ReconcileWorkspace
                },
            },
        )
    });
    let prepared = prepare()?;
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let mut server = if args.restart_on_stdin {
                prepared.serve_live_reloadable().await?
            } else {
                prepared.serve().await?
            };
            drop(prepared);
            let mut restarts = args.restart_on_stdin.then(restart_requests).transpose()?;
            let mut browser = browser
                .map(|browser| browser.launch(server.url(), args.headless))
                .transpose()?;
            report(
                args.machine,
                "widget_preview.started",
                json!({ "url": server.url().as_str() }),
                &format!("Serving the WebGPU preview at {}", server.url()),
            )?;
            let status = loop {
                tokio::select! {
                    stop = tokio::signal::ctrl_c() => break stop.map(|()| None),
                    status = async {
                        match browser.as_mut() {
                            Some(browser) => browser.wait().await,
                            None => std::future::pending().await,
                        }
                    } => break status.map(Some),
                    request = async { restarts.as_mut().unwrap().recv().await }, if restarts.is_some() => {
                        if request.is_none() {
                            restarts = None;
                            continue;
                        }
                        let build = prepare.clone();
                        let result: Result<(), Box<dyn Error>> = async {
                            let replacement = tokio::task::spawn_blocking(move || build()).await??;
                            replacement.publish_to(&mut server).await?;
                            Ok(())
                        }.await;
                        match result {
                            Ok(()) => report(
                                args.machine,
                                "widget_preview.restarted",
                                json!({ "url": server.url().as_str() }),
                                &format!("Rebuilt the WebGPU preview at {}", server.url()),
                            )?,
                            Err(error) => report(
                                args.machine,
                                "widget_preview.restartFailed",
                                json!({ "url": server.url().as_str(), "error": error.to_string() }),
                                &format!("Preview rebuild failed; serving the previous build: {error}"),
                            )?,
                        }
                    }
                }
            };
            if let Some(browser) = browser {
                browser.close().await?;
            }
            server.close().await;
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
