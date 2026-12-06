//! A native watch gap rescans once and keeps watching; exhaustion and a
//! repeated immediate gap end the stream.
#![cfg(feature = "preview-watch")]

use std::{fs, io, time::Duration};

use incular_devtools::{
    preview_changes::PreviewChange,
    preview_manifest::PreviewManifest,
    preview_watcher::{PreviewWatchError, PreviewWatchUpdate, PreviewWatcher},
};
use notify::ErrorKind;

fn watcher() -> (tempfile::TempDir, PreviewWatcher) {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    fs::create_dir(root.join("src")).unwrap();
    let cargo = root.join("Cargo.toml");
    fs::write(
        &cargo,
        "[package]\nname='watch-recovery'\nversion='0.1.0'\n",
    )
    .unwrap();
    let manifest = PreviewManifest::new(root.join(".widget_preview"), "sdk", cargo);
    let watcher = PreviewWatcher::start(manifest.change_router().unwrap()).unwrap();
    (temp, watcher)
}

// Feed the failure through the same queue that next_update reads. A
// recovered watcher must keep accepting real native events afterwards.
fn report_error(watcher: &mut PreviewWatcher, error: notify::Error) {
    assert!(watcher.forward_backend_error(error));
}

fn interruption() -> notify::Error {
    notify::Error::io(io::Error::new(
        io::ErrorKind::Interrupted,
        "temporary native watch interruption",
    ))
}

#[tokio::test]
async fn native_backend_gap_rescans_and_keeps_watching() {
    let (temp, mut watcher) = watcher();
    report_error(&mut watcher, interruption());
    assert_eq!(
        watcher.next_update().await.unwrap(),
        Some(PreviewWatchUpdate::RescanRequired),
    );

    let new_source = temp.path().join("src/after_restart.rs");
    fs::write(&new_source, "pub fn after_restart() {}").unwrap();
    let update = tokio::time::timeout(Duration::from_secs(5), watcher.next_update())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        update,
        Some(PreviewWatchUpdate::Change(PreviewChange::Source(
            new_source
        )))
    );
}

#[tokio::test]
async fn resource_exhaustion_and_a_repeated_immediate_gap_are_not_retried() {
    let (_temp, mut watcher) = watcher();
    report_error(&mut watcher, notify::Error::new(ErrorKind::MaxFilesWatch));
    assert!(matches!(
        watcher.next_update().await,
        Err(PreviewWatchError::Backend(notify::Error {
            kind: ErrorKind::MaxFilesWatch,
            ..
        })),
    ));

    report_error(&mut watcher, interruption());
    assert_eq!(
        watcher.next_update().await.unwrap(),
        Some(PreviewWatchUpdate::RescanRequired)
    );
    report_error(&mut watcher, interruption());
    assert!(matches!(
        watcher.next_update().await,
        Err(PreviewWatchError::Backend(notify::Error {
            kind: ErrorKind::Io(_),
            ..
        })),
    ));
}
