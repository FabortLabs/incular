//! Preview browser selection and private profile cleanup.
#![cfg(all(unix, feature = "preview-discovery"))]

use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

use incular_devtools::preview_browser::{BrowserFamily, remove_private_profile, select_browser};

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
        select_browser([
            (BrowserFamily::Chrome, non_executable),
            (BrowserFamily::Edge, root.path().join("missing"))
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
        select_browser([
            (BrowserFamily::Edge, edge),
            (BrowserFamily::Chrome, chrome.clone())
        ]),
        Some(chrome)
    );
}

#[test]
fn edge_is_used_when_chrome_is_unavailable() {
    let root = tempfile::tempdir().unwrap();
    let edge = browser(root.path(), "edge");
    assert_eq!(
        select_browser([
            (BrowserFamily::Chrome, root.path().join("missing")),
            (BrowserFamily::Edge, edge.clone())
        ]),
        Some(edge)
    );
}
