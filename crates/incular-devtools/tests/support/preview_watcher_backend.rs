use super::*;
use crate::preview_manifest::PreviewManifest;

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

// Feed the callback result through the same queue that next_update reads.
// A recovered watcher must replace this receiver with a real native queue.
fn report_error(watcher: &mut PreviewWatcher, error: notify::Error) {
    let (send, receive) = mpsc::channel(1);
    send.try_send(Err(error)).unwrap();
    watcher.backend.events = receive;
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
