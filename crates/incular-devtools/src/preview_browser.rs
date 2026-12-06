//! Chrome or Edge discovery and a private-profile browser process for the
//! web preview host.

use std::{
    env,
    ffi::OsString,
    fs, io,
    net::Ipv4Addr,
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
};

use url::{Host, Url};

/// A supported browser family, in preference order.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum BrowserFamily {
    /// Google Chrome or Chromium.
    Chrome,
    /// Microsoft Edge.
    Edge,
}

/// An installed browser executable that can open the preview.
#[derive(Debug)]
pub struct Browser(PathBuf);

impl Browser {
    /// Finds Chrome, then Edge: `CHROME_EXECUTABLE` and `EDGE_EXECUTABLE`,
    /// the platform's install locations, then `PATH`.
    ///
    /// # Errors
    /// Returns `NotFound` when no executable browser exists.
    pub fn discover() -> io::Result<Self> {
        let mut candidates = Vec::new();
        if let Some(chrome) = env::var_os("CHROME_EXECUTABLE") {
            candidates.push((BrowserFamily::Chrome, find_path(chrome)));
        }
        if let Some(edge) = env::var_os("EDGE_EXECUTABLE") {
            candidates.push((BrowserFamily::Edge, find_path(edge)));
        }
        platform_candidates(&mut candidates);
        if let Some(path) = env::var_os("PATH") {
            let path: Vec<_> = env::split_paths(&path).collect();
            for (family, names) in leaf_names() {
                for name in *names {
                    candidates.extend(path.iter().map(|base| (*family, base.join(name))));
                }
            }
        }
        select_browser(candidates)
            .map(|path| std::path::absolute(path).map(Self))
            .transpose()?
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::NotFound,
                    "no Chrome or Edge browser found; install one or use --web-server",
                )
            })
    }

    /// Opens a loopback preview URL in a private temporary profile, as an
    /// app window or headless.
    ///
    /// # Errors
    /// Rejects a non-loopback URL and reports launch failures.
    pub fn launch(&self, url: &Url, headless: bool) -> io::Result<BrowserProcess> {
        if url.scheme() != "http"
            || url.host() != Some(Host::Ipv4(Ipv4Addr::LOCALHOST))
            || url.port().is_none()
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid preview loopback URL",
            ));
        }
        let profile = tempfile::Builder::new()
            .prefix("incular-preview-browser-")
            .tempdir()?;
        let mut profile_arg = OsString::from("--user-data-dir=");
        profile_arg.push(profile.path());
        let mut command = Command::new(&self.0);
        command
            .arg(profile_arg)
            .args(["--no-first-run", "--no-default-browser-check"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if headless {
            command.arg("--headless").arg(url.as_str());
        } else {
            command.arg(format!("--app={url}"));
        }
        let child = command.spawn()?;
        Ok(BrowserProcess { child, profile })
    }
}

/// The most preferred executable candidate; missing and non-executable
/// paths are skipped.
#[must_use]
pub fn select_browser(
    candidates: impl IntoIterator<Item = (BrowserFamily, PathBuf)>,
) -> Option<PathBuf> {
    candidates
        .into_iter()
        .filter(|(_, path)| executable(path))
        .min_by_key(|(family, _)| *family)
        .map(|(_, path)| path)
}

fn find_path(executable_name: OsString) -> PathBuf {
    let candidate = PathBuf::from(executable_name);
    if candidate.components().count() == 1
        && candidate.is_relative()
        && let Some(path) = env::var_os("PATH")
        && let Some(found) = env::split_paths(&path)
            .map(|root| root.join(&candidate))
            .find(|candidate| executable(candidate))
    {
        return found;
    }
    candidate
}

fn executable(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|metadata| {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            metadata.is_file() && metadata.permissions().mode() & 0o111 != 0
        }
        #[cfg(not(unix))]
        {
            metadata.is_file()
        }
    })
}

fn leaf_names() -> &'static [(BrowserFamily, &'static [&'static str])] {
    #[cfg(windows)]
    {
        &[
            (BrowserFamily::Chrome, &["chrome.exe"]),
            (BrowserFamily::Edge, &["msedge.exe"]),
        ]
    }
    #[cfg(not(windows))]
    {
        &[
            (
                BrowserFamily::Chrome,
                &[
                    "google-chrome",
                    "google-chrome-stable",
                    "chromium",
                    "chromium-browser",
                ],
            ),
            (
                BrowserFamily::Edge,
                &["microsoft-edge", "microsoft-edge-stable"],
            ),
        ]
    }
}

fn platform_candidates(candidates: &mut Vec<(BrowserFamily, PathBuf)>) {
    #[cfg(target_os = "macos")]
    {
        for (family, app) in [
            (BrowserFamily::Chrome, "Google Chrome"),
            (BrowserFamily::Chrome, "Chromium"),
            (BrowserFamily::Edge, "Microsoft Edge"),
        ] {
            let relative =
                Path::new("Applications").join(format!("{app}.app/Contents/MacOS/{app}"));
            candidates.push((family, Path::new("/").join(&relative)));
            if let Some(home) = env::var_os("HOME") {
                candidates.push((family, PathBuf::from(home).join(relative)));
            }
        }
    }
    #[cfg(windows)]
    for prefix in ["LOCALAPPDATA", "PROGRAMFILES", "PROGRAMFILES(X86)"] {
        if let Some(prefix) = env::var_os(prefix).map(PathBuf::from) {
            candidates.push((
                BrowserFamily::Chrome,
                prefix.join("Google/Chrome/Application/chrome.exe"),
            ));
            candidates.push((
                BrowserFamily::Edge,
                prefix.join("Microsoft/Edge/Application/msedge.exe"),
            ));
        }
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    let _ = candidates;
}

/// A launched browser and its private profile, removed on close.
pub struct BrowserProcess {
    child: Child,
    profile: tempfile::TempDir,
}

impl BrowserProcess {
    /// Stops the browser and removes its private profile.
    ///
    /// # Errors
    /// Reports a failure to stop the process or remove the profile.
    pub async fn close(mut self) -> io::Result<()> {
        self.stop()?;
        remove_private_profile(self.profile.path()).await
    }

    fn stop(&mut self) -> io::Result<()> {
        if self.child.try_wait()?.is_none() {
            self.child.kill()?;
            self.child.wait()?;
        }
        Ok(())
    }

    /// Waits for the user to close the browser.
    ///
    /// # Errors
    /// Reports a failure to query the process.
    pub async fn wait(&mut self) -> io::Result<ExitStatus> {
        loop {
            if let Some(status) = self.child.try_wait()? {
                return Ok(status);
            }
            tokio::time::sleep(std::time::Duration::from_millis(150)).await;
        }
    }
}

/// Removes a browser profile directory. Chromium subprocesses can finish
/// cache writes after the browser parent has exited, including recreating
/// the directory after a successful removal, so this retries until the
/// path stays absent.
///
/// # Errors
/// Reports an I/O failure, or a profile that keeps reappearing.
pub async fn remove_private_profile(path: &Path) -> io::Result<()> {
    use std::time::Duration;

    for _ in 0..8 {
        match fs::remove_dir_all(path) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::DirectoryNotEmpty | io::ErrorKind::PermissionDenied
                ) =>
            {
                tokio::time::sleep(Duration::from_millis(75)).await;
                continue;
            }
            Err(error) => return Err(error),
        }
        // A successful remove is not sufficient: let the exiting worker
        // settle and retry if it recreated this session's private path.
        tokio::time::sleep(Duration::from_millis(150)).await;
        match fs::symlink_metadata(path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error),
            Ok(_) => {}
        }
    }
    Err(io::Error::other(
        "Chromium's preview profile did not settle after shutdown",
    ))
}

impl Drop for BrowserProcess {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}
