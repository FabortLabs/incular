//! Browsers: the user's own for `run web`, and a headless Chrome for its
//! `--screenshot`.

use anyhow::{Context, Result, bail};
use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

/// Opens `url` in the user's browser. A computer without one, such as a
/// server reached over SSH, is no failure: the address is printed anyway.
pub fn open(url: &str) {
    let mut command = if cfg!(target_os = "macos") {
        Command::new("open")
    } else if cfg!(windows) {
        let mut command = Command::new("rundll32");
        command.arg("url.dll,FileProtocolHandler");
        command
    } else {
        Command::new("xdg-open")
    };
    let started = command
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    if let Ok(mut opener) = started {
        // Without this the finished process stays until `cargo incular` ends.
        std::thread::spawn(move || opener.wait());
    }
}

/// Chrome, Chromium or Edge: `CHROME_EXECUTABLE`, then `PATH`, then where the
/// installers put them.
#[must_use]
pub fn chrome() -> Option<PathBuf> {
    if let Some(chosen) = std::env::var_os("CHROME_EXECUTABLE") {
        return Some(chosen.into());
    }
    let names = [
        "google-chrome",
        "google-chrome-stable",
        "chromium",
        "chromium-browser",
        "chrome",
        "microsoft-edge",
        "msedge",
    ];
    let path = std::env::var_os("PATH").unwrap_or_default();
    let on_path = names.iter().flat_map(|name| {
        let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
        std::env::split_paths(&path).map(move |dir| dir.join(&file))
    });
    let windows = ["PROGRAMFILES", "PROGRAMFILES(X86)", "LOCALAPPDATA"]
        .into_iter()
        .filter_map(std::env::var_os)
        .flat_map(|base| {
            [
                "Google/Chrome/Application/chrome.exe",
                "Microsoft/Edge/Application/msedge.exe",
            ]
            .map(|file| Path::new(&base).join(file))
        });
    let mac = ["Google Chrome", "Chromium", "Microsoft Edge"]
        .map(|app| PathBuf::from(format!("/Applications/{app}.app/Contents/MacOS/{app}")));
    on_path
        .chain(windows)
        .chain(mac)
        .find(|candidate| candidate.is_file())
}

/// Lets `chrome` save a picture of `url` to `path` once the page's load event
/// fires, with a browser profile of its own in `profile`.
pub fn screenshot(
    chrome: &Path,
    url: &str,
    path: &Path,
    profile: &Path,
    limit: Duration,
) -> Result<()> {
    let mut command = Command::new(chrome);
    command
        .args(["--headless=new", "--no-first-run", "--hide-scrollbars"])
        .args(["--window-size=1280,800", "--force-device-scale-factor=1"])
        // Without a GPU, Chrome draws WebGL on the CPU only when it is told
        // that it may: the page here is the user's own.
        .arg("--enable-unsafe-swiftshader")
        .arg(prefixed("--user-data-dir=", profile))
        .arg(prefixed("--screenshot=", path));
    if std::env::var_os("CI").is_some() {
        // CI runners restrict the user namespaces that Chrome's sandbox needs.
        command.arg("--no-sandbox");
    }
    let mut child = command
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .with_context(|| format!("cannot start {}", chrome.display()))?;
    let deadline = Instant::now() + limit;
    while child
        .try_wait()
        .context("cannot wait for the browser")?
        .is_none()
    {
        if Instant::now() > deadline {
            // It may just have ended; either way there is no picture.
            let _ = child.kill();
            let _ = child.wait();
            bail!(
                "{} took no picture within {} s",
                chrome.display(),
                limit.as_secs()
            );
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    if !path.is_file() {
        bail!(
            "{} took no picture of the page; `cargo incular run web` shows it in your browser",
            chrome.display()
        );
    }
    Ok(())
}

fn prefixed(flag: &str, path: &Path) -> std::ffi::OsString {
    let mut argument = std::ffi::OsString::from(flag);
    argument.push(path);
    argument
}
