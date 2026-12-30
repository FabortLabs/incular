//! Browsers: the user's own for `run web`, and a headless Chrome for its
//! `--screenshot`.

use anyhow::{Context, Result, bail};
use std::{
    fs::File,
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
    std::fs::create_dir_all(profile)
        .with_context(|| format!("cannot create {}", profile.display()))?;
    // A file, since nobody empties a pipe while Chrome runs.
    let messages = profile.join("messages.txt");
    let output =
        File::create(&messages).with_context(|| format!("cannot write {}", messages.display()))?;
    let mut command = Command::new(chrome);
    command
        .args(["--headless=new", "--no-first-run", "--hide-scrollbars"])
        .args(["--window-size=1280,800", "--force-device-scale-factor=1"])
        // Without a GPU, Chrome draws WebGL on the CPU only when it is told
        // that it may: the page here is the user's own.
        .arg("--enable-unsafe-swiftshader")
        .arg(prefixed("--user-data-dir=", profile))
        .arg(prefixed("--screenshot=", path));
    if std::env::var_os("CI").is_some() || is_root() {
        // Chrome's sandbox does not work for root, nor in the user namespaces
        // that CI runners have.
        command.arg("--no-sandbox");
    }
    let mut child = command
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(output)
        .spawn()
        .with_context(|| format!("cannot start {}", chrome.display()))?;
    let deadline = Instant::now() + limit;
    let ended = loop {
        if let Some(status) = child.try_wait().context("cannot wait for the browser")? {
            break Some(status);
        }
        if Instant::now() > deadline {
            // It may just have ended; either way there is no picture.
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    let how = match ended {
        Some(_) if path.is_file() => return Ok(()),
        Some(status) => format!("ended with {status}"),
        None => format!("was stopped after {} s", limit.as_secs()),
    };
    let messages = std::fs::read(&messages).unwrap_or_default();
    bail!(
        "{} took no picture and {how}{}",
        chrome.display(),
        last_lines(&String::from_utf8_lossy(&messages), 8)
    );
}

/// The last `count` lines that say something, each on a new line.
#[must_use]
pub fn last_lines(text: &str, count: usize) -> String {
    let lines: Vec<&str> = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    lines[lines.len().saturating_sub(count)..]
        .iter()
        .flat_map(|line| ["\n", line])
        .collect()
}

/// Whether this process runs as root, as in most containers.
fn is_root() -> bool {
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::MetadataExt as _;
        std::fs::metadata("/proc/self").is_ok_and(|process| process.uid() == 0)
    }
    #[cfg(not(target_os = "linux"))]
    false
}

fn prefixed(flag: &str, path: &Path) -> std::ffi::OsString {
    let mut argument = std::ffi::OsString::from(flag);
    argument.push(path);
    argument
}
