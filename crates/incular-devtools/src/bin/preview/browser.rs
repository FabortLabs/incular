use std::{
    env,
    ffi::OsString,
    fs, io,
    net::Ipv4Addr,
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
};

use url::{Host, Url};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Family {
    Chrome,
    Edge,
}

#[derive(Debug)]
pub(super) struct Browser(PathBuf);

impl Browser {
    pub(super) fn discover() -> io::Result<Self> {
        let mut candidates = Vec::new();
        if let Some(chrome) = env::var_os("CHROME_EXECUTABLE") {
            candidates.push((Family::Chrome, find_path(chrome)));
        }
        if let Some(edge) = env::var_os("EDGE_EXECUTABLE") {
            candidates.push((Family::Edge, find_path(edge)));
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
        select(candidates)
            .map(|path| std::path::absolute(path).map(Self))
            .transpose()?
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::NotFound,
                    "no Chrome or Edge browser found; install one or use --web-server",
                )
            })
    }

    pub(super) fn launch(&self, url: &Url, headless: bool) -> io::Result<BrowserProcess> {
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

fn select(candidates: impl IntoIterator<Item = (Family, PathBuf)>) -> Option<PathBuf> {
    candidates
        .into_iter()
        .filter(|(_, path)| executable(path))
        .min_by_key(|(family, _)| *family)
        .map(|(_, path)| path)
}

fn find_path(executable_name: OsString) -> PathBuf {
    let candidate = PathBuf::from(executable_name);
    if candidate.components().count() == 1 && candidate.is_relative() {
        if let Some(path) = env::var_os("PATH") {
            if let Some(found) = env::split_paths(&path)
                .map(|root| root.join(&candidate))
                .find(|candidate| executable(candidate))
            {
                return found;
            }
        }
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

fn leaf_names() -> &'static [(Family, &'static [&'static str])] {
    #[cfg(windows)]
    {
        &[
            (Family::Chrome, &["chrome.exe"]),
            (Family::Edge, &["msedge.exe"]),
        ]
    }
    #[cfg(not(windows))]
    {
        &[
            (
                Family::Chrome,
                &[
                    "google-chrome",
                    "google-chrome-stable",
                    "chromium",
                    "chromium-browser",
                ],
            ),
            (Family::Edge, &["microsoft-edge", "microsoft-edge-stable"]),
        ]
    }
}

fn platform_candidates(candidates: &mut Vec<(Family, PathBuf)>) {
    #[cfg(target_os = "macos")]
    {
        for (family, app) in [
            (Family::Chrome, "Google Chrome"),
            (Family::Chrome, "Chromium"),
            (Family::Edge, "Microsoft Edge"),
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
                Family::Chrome,
                prefix.join("Google/Chrome/Application/chrome.exe"),
            ));
            candidates.push((
                Family::Edge,
                prefix.join("Microsoft/Edge/Application/msedge.exe"),
            ));
        }
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    let _ = candidates;
}

pub(super) struct BrowserProcess {
    child: Child,
    profile: tempfile::TempDir,
}

impl BrowserProcess {
    pub(super) async fn close(mut self) -> io::Result<()> {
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

    pub(super) async fn wait(&mut self) -> io::Result<ExitStatus> {
        loop {
            if let Some(status) = self.child.try_wait()? {
                return Ok(status);
            }
            tokio::time::sleep(std::time::Duration::from_millis(150)).await;
        }
    }
}

// Chromium subprocesses can finish cache writes after the browser parent
// has exited, including recreating a directory after a successful removal.
async fn remove_private_profile(path: &Path) -> io::Result<()> {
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

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[tokio::test]
    async fn profile_cleanup_retries_after_an_exiting_worker_recreates_the_cache() {
        let temp = tempfile::tempdir().unwrap();
        let profile = temp.path().join("private");
        fs::create_dir(&profile).unwrap();
        fs::write(temp.path().join("other"), b"not the preview profile").unwrap();

        let worker_path = profile.clone();
        let worker = tokio::spawn(async move {
            tokio::time::timeout(std::time::Duration::from_secs(2), async {
                while worker_path.exists() {
                    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
                }
                let cache = worker_path.join("Default/Cache/Cache_Data");
                fs::create_dir_all(&cache).unwrap();
                fs::write(cache.join("index"), b"late write").unwrap();
            })
            .await
            .unwrap();
        });

        remove_private_profile(&profile).await.unwrap();
        worker.await.unwrap();
        assert!(!profile.exists());
        assert_eq!(
            fs::read(temp.path().join("other")).unwrap(),
            b"not the preview profile"
        );
    }

    fn browser(root: &Path, name: &str) -> PathBuf {
        let path = root.join(name);
        fs::write(&path, b"#!/bin/sh\nexit 0\n").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
        path
    }

    #[test]
    fn unavailable_browser_target_is_not_selected() {
        let root = tempfile::tempdir().unwrap();
        let non_executable = root.path().join("chrome");
        fs::write(&non_executable, "not executable").unwrap();
        assert!(
            select([
                (Family::Chrome, non_executable),
                (Family::Edge, root.path().join("missing"))
            ])
            .is_none()
        );
    }

    #[test]
    fn chrome_wins_over_edge_listed_first() {
        let root = tempfile::tempdir().unwrap();
        let edge = browser(root.path(), "edge");
        let chrome = browser(root.path(), "chrome");
        assert_eq!(
            select([(Family::Edge, edge), (Family::Chrome, chrome.clone())]),
            Some(chrome)
        );
    }

    #[test]
    fn edge_is_used_when_chrome_is_unavailable() {
        let root = tempfile::tempdir().unwrap();
        let edge = browser(root.path(), "edge");
        assert_eq!(
            select([
                (Family::Chrome, root.path().join("missing")),
                (Family::Edge, edge.clone())
            ]),
            Some(edge)
        );
    }
}
