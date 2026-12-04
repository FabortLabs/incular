//! Preview IDE readiness behavior with a controlled transport.
use std::{
    io,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    task::Poll,
    time::Duration,
};

use futures_util::{StreamExt, poll, stream};
use incular_devtools::preview_ide::{
    PreviewIde, PreviewIdeCapability as Cap, PreviewIdeError, PreviewIdeEvent,
    PreviewIdeStartupError, PreviewIdeTransport, PreviewStreamStatus,
};
use tokio::sync::{Notify, mpsc};

const HOST_TEMPLATE: &str =
    "[package]\nname='preview-host'\nversion='0.1.0'\n[dependencies]\nbase='1.2.3'\n";

type Event = Result<PreviewIdeEvent, io::Error>;

#[derive(Default)]
struct Trace {
    event_tx: Option<mpsc::UnboundedSender<Event>>,
    subscriptions: usize,
    registry_queries: usize,
    registry: Vec<Cap>,
    requested_documents: Vec<Option<PathBuf>>,
    preview_result: Vec<PathBuf>,
    barriers: usize,
    already_subscribed: bool,
    refuse_subscribe: bool,
    refuse_preview_query: bool,
    startup_barrier: Option<(Arc<Notify>, Arc<Notify>)>,
}

#[derive(Clone, Default)]
struct Connection(Arc<Mutex<Trace>>);

impl Connection {
    fn emit(&self, event: PreviewIdeEvent) {
        self.0
            .lock()
            .unwrap()
            .event_tx
            .as_ref()
            .unwrap()
            .send(Ok(event))
            .unwrap();
    }

    fn listener_is_attached(&self) -> bool {
        self.0
            .lock()
            .unwrap()
            .event_tx
            .as_ref()
            .is_some_and(|tx| !tx.is_closed())
    }

    fn request_counts(&self) -> (usize, usize) {
        let trace = self.0.lock().unwrap();
        (trace.subscriptions, trace.registry_queries)
    }

    fn ready() -> Self {
        let connection = Self::default();
        connection.0.lock().unwrap().registry = vec![
            Cap::WorkspacePreviews,
            Cap::DocumentPreviews,
            Cap::AnalysisComplete,
        ];
        connection
    }
}

impl PreviewIdeTransport for Connection {
    type Previews = Vec<PathBuf>;
    type Error = io::Error;

    fn events(&self) -> stream::BoxStream<'static, Event> {
        let (tx, rx) = mpsc::unbounded_channel();
        let mut trace = self.0.lock().unwrap();
        assert!(
            trace.event_tx.as_ref().is_none_or(|old| old.is_closed()),
            "duplicate listener"
        );
        trace.event_tx = Some(tx);
        stream::unfold(rx, |mut rx| async move {
            rx.recv().await.map(|event| (event, rx))
        })
        .boxed()
    }

    async fn subscribe(&self) -> io::Result<PreviewStreamStatus> {
        let mut trace = self.0.lock().unwrap();
        assert!(
            !trace.event_tx.as_ref().unwrap().is_closed(),
            "listen locally before subscribing"
        );
        trace.subscriptions += 1;
        if trace.refuse_subscribe {
            return Err(io::ErrorKind::ConnectionRefused.into());
        }
        Ok(if trace.already_subscribed {
            PreviewStreamStatus::AlreadySubscribed
        } else {
            trace.already_subscribed = true;
            PreviewStreamStatus::Subscribed
        })
    }

    async fn capabilities(&self) -> io::Result<Vec<Cap>> {
        let mut trace = self.0.lock().unwrap();
        trace.registry_queries += 1;
        Ok(trace.registry.clone())
    }

    async fn previews(&self, document: Option<&Path>) -> io::Result<Self::Previews> {
        let mut trace = self.0.lock().unwrap();
        trace.requested_documents.push(document.map(Path::to_owned));
        if trace.refuse_preview_query {
            return Err(io::ErrorKind::ConnectionReset.into());
        }
        Ok(trace.preview_result.clone())
    }

    async fn analysis_complete(&self) -> io::Result<()> {
        let pending = {
            let mut trace = self.0.lock().unwrap();
            trace.barriers += 1;
            trace.startup_barrier.clone()
        };
        if let Some((entered, release)) = pending {
            entered.notify_one();
            release.notified().await;
        }
        Ok(())
    }
}

#[tokio::test]
async fn concurrent_workspace_requests_wait_on_one_initialization() {
    let connection = Connection::default();
    let ide = PreviewIde::new(connection.clone());
    let mut first = Box::pin(ide.workspace_previews());
    let mut second = Box::pin(ide.workspace_previews());
    assert!(poll!(&mut first).is_pending());
    assert!(poll!(&mut second).is_pending());
    assert_eq!(connection.request_counts(), (1, 1));
    connection.emit(PreviewIdeEvent::Initialized);
    let (first, second) = tokio::join!(first, second);
    assert!(first.unwrap().is_empty());
    assert!(second.unwrap().is_empty());
    assert_eq!(connection.request_counts(), (1, 1));
    assert!(!connection.listener_is_attached());
}

#[tokio::test]
async fn workspace_and_document_requests_share_the_listener_and_preserve_document() {
    let connection = Connection::default();
    let ide = PreviewIde::new(connection.clone());
    let document = Path::new("src/main.rs");
    let mut workspace = Box::pin(ide.workspace_previews());
    let mut single = Box::pin(ide.document_previews(document));
    assert!(poll!(&mut workspace).is_pending());
    assert!(poll!(&mut single).is_pending());
    connection.emit(PreviewIdeEvent::Initialized);
    assert!(workspace.await.unwrap().is_empty());
    assert!(single.await.unwrap().is_empty());
    assert_eq!(connection.request_counts(), (1, 1));
    assert_eq!(
        connection.0.lock().unwrap().requested_documents,
        [None, Some(document.to_owned())]
    );
}

#[tokio::test]
async fn tolerates_a_stream_already_registered_by_the_connected_ide() {
    let connection = Connection::default();
    connection.0.lock().unwrap().already_subscribed = true;
    let ide = PreviewIde::new(connection.clone());
    let mut request = Box::pin(ide.workspace_previews());
    assert!(poll!(&mut request).is_pending());
    connection.emit(PreviewIdeEvent::Initialized);
    assert!(request.await.unwrap().is_empty());
    assert_eq!(connection.request_counts(), (1, 1));
}

#[tokio::test]
async fn analysis_uses_the_connected_transport_barrier_only_after_readiness() {
    let connection = Connection::default();
    let ide = PreviewIde::new(connection.clone());
    let mut wait = Box::pin(ide.wait_for_analysis_after(Duration::ZERO));
    assert!(poll!(&mut wait).is_pending());
    assert_eq!(connection.0.lock().unwrap().barriers, 0);
    connection.emit(PreviewIdeEvent::Initialized);
    wait.await.unwrap();
    let trace = connection.0.lock().unwrap();
    assert_eq!(trace.barriers, 1);
    assert!(trace.requested_documents.is_empty());
}

#[tokio::test]
async fn incomplete_registry_and_unrelated_events_do_not_unblock_lookup() {
    let connection = Connection::default();
    connection.0.lock().unwrap().registry = vec![Cap::WorkspacePreviews];
    let ide = PreviewIde::new(connection.clone());
    let mut request = Box::pin(ide.workspace_previews());
    assert!(poll!(&mut request).is_pending());
    connection.emit(PreviewIdeEvent::Other);
    assert!(poll!(&mut request).is_pending());
    assert!(connection.0.lock().unwrap().requested_documents.is_empty());
    connection.emit(PreviewIdeEvent::Initialized);
    assert!(request.await.unwrap().is_empty());
}

#[tokio::test]
async fn complete_registry_proceeds_without_an_event_and_is_cached() {
    let connection = Connection::ready();
    let ide = PreviewIde::new(connection.clone());
    let mut request = Box::pin(ide.workspace_previews());
    assert!(matches!(poll!(&mut request), Poll::Ready(Ok(result)) if result.is_empty()));
    assert!(ide.workspace_previews().await.unwrap().is_empty());
    assert_eq!(connection.request_counts(), (1, 1));
    assert!(!connection.listener_is_attached());
}

#[tokio::test]
async fn transport_subscription_error_detaches_the_listener_and_allows_retry() {
    let connection = Connection::ready();
    connection.0.lock().unwrap().refuse_subscribe = true;
    let ide = PreviewIde::new(connection.clone());
    assert!(matches!(
        ide.workspace_previews().await,
        Err(PreviewIdeError::Transport(error)) if error.kind() == io::ErrorKind::ConnectionRefused
    ));
    assert!(!connection.listener_is_attached());
    assert_eq!(connection.request_counts(), (1, 0));
    connection.0.lock().unwrap().refuse_subscribe = false;
    assert!(ide.workspace_previews().await.unwrap().is_empty());
    assert_eq!(connection.request_counts(), (2, 1));
}

#[tokio::test]
async fn canceling_the_last_waiter_releases_the_listener_without_tearing_down_the_transport() {
    let connection = Connection::default();
    let ide = PreviewIde::new(connection.clone());
    let mut first = Box::pin(ide.workspace_previews());
    let mut second = Box::pin(ide.workspace_previews());
    assert!(poll!(&mut first).is_pending());
    assert!(poll!(&mut second).is_pending());
    drop(first);
    assert!(connection.listener_is_attached());
    drop(second);
    assert!(!connection.listener_is_attached());

    let mut retry = Box::pin(ide.workspace_previews());
    assert!(poll!(&mut retry).is_pending());
    connection.emit(PreviewIdeEvent::Initialized);
    assert!(retry.await.unwrap().is_empty());
    assert_eq!(connection.request_counts(), (2, 2));
}

#[tokio::test]
async fn initialization_deadline_releases_the_listener_and_does_not_issue_preview_rpc() {
    let connection = Connection::default();
    let ide = PreviewIde::with_initialization_timeout(connection.clone(), Duration::ZERO);
    assert!(matches!(
        ide.workspace_previews().await,
        Err(PreviewIdeError::InitializationTimeout)
    ));
    assert!(!connection.listener_is_attached());
    assert!(connection.0.lock().unwrap().requested_documents.is_empty());
}

#[tokio::test]
async fn connected_ide_supplies_both_an_explicit_barrier_and_a_source_reload() {
    use incular_devtools::{
        preview_ide::PreviewIdeReloadHost,
        preview_manifest::{PreviewManifest, PreviewRegeneration},
        preview_reload::{PreviewReload, PreviewReloadCoordinator},
    };

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let cargo = root.join("Cargo.toml");
    let source = root.join("src/lib.rs");
    std::fs::create_dir(root.join("src")).unwrap();
    std::fs::write(&cargo, "[package]\nname='preview'\nversion='0.1.0'").unwrap();
    let manifest = PreviewManifest::new(root.join("preview-out"), "pinned", &cargo);
    manifest.generate().unwrap();

    let connection = Connection::ready();
    connection.0.lock().unwrap().preview_result = vec![root.join("preview-out/sample.rs")];
    let results = Arc::new(Mutex::new(Vec::new()));
    let snapshot = results.clone();
    let host = PreviewIdeReloadHost::new(
        PreviewIde::new(connection.clone()),
        manifest.clone(),
        HOST_TEMPLATE,
        move |source: &Path, previews: &Vec<PathBuf>| {
            snapshot
                .lock()
                .unwrap()
                .push((source.to_owned(), previews.clone()));
            Ok::<(), io::Error>(())
        },
    );

    assert_eq!(connection.request_counts(), (0, 0));
    assert_eq!(connection.0.lock().unwrap().barriers, 0);
    host.ide()
        .wait_for_analysis_after(Duration::ZERO)
        .await
        .unwrap();
    assert_eq!(connection.0.lock().unwrap().barriers, 1);

    let coordinator = PreviewReloadCoordinator::new(manifest.change_router().unwrap(), host);
    std::fs::write(&source, "fn preview() {}").unwrap();
    let result = coordinator.handle(&source).await.unwrap();
    let expected = vec![root.join("preview-out/sample.rs")];
    assert!(
        matches!(result, PreviewReload::Reloaded { source: seen, previews, .. } if seen == source && previews == expected)
    );
    assert_eq!(*results.lock().unwrap(), [(source.clone(), expected)]);
    assert_eq!(connection.0.lock().unwrap().barriers, 2);

    std::fs::write(&cargo, "[package]\nname='preview'\nversion='0.2.0'").unwrap();
    assert_eq!(
        coordinator.handle(&cargo).await.unwrap(),
        PreviewReload::ManifestRefreshed(cargo)
    );
    assert_eq!(manifest.regeneration().unwrap(), PreviewRegeneration::None);
    let trace = connection.0.lock().unwrap();
    assert_eq!(trace.barriers, 2);
    assert_eq!(trace.requested_documents, [Some(source)]);
    assert_eq!((trace.subscriptions, trace.registry_queries), (1, 1));
}

#[tokio::test]
async fn startup_does_not_request_or_launch_before_analysis_finishes() {
    let connection = Connection::ready();
    let entered = Arc::new(Notify::new());
    let release = Arc::new(Notify::new());
    {
        let mut trace = connection.0.lock().unwrap();
        trace.startup_barrier = Some((entered.clone(), release.clone()));
        trace.preview_result = vec![PathBuf::from("src/first.rs")];
    }
    let ide = PreviewIde::new(connection.clone());
    let calls = Arc::new(AtomicUsize::new(0));
    let mut start = Box::pin(ide.start_with_previews({
        let calls = calls.clone();
        move |previews| async move {
            calls.fetch_add(1, Ordering::Relaxed);
            Ok::<_, io::Error>(previews)
        }
    }));
    tokio::select! {
        result = &mut start => panic!("startup bypassed analysis: {result:?}"),
        entered = tokio::time::timeout(Duration::from_secs(2), entered.notified()) => {
            entered.expect("the initial analysis barrier was never entered");
        }
    }
    {
        let trace = connection.0.lock().unwrap();
        assert_eq!(trace.barriers, 1);
        assert!(trace.requested_documents.is_empty());
    }
    assert_eq!(calls.load(Ordering::Relaxed), 0);

    release.notify_one();
    let result = start.await.unwrap();
    assert_eq!(result, [PathBuf::from("src/first.rs")]);
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    assert_eq!(connection.0.lock().unwrap().requested_documents, [None]);
}

#[tokio::test]
async fn a_failed_workspace_lookup_does_not_launch_and_can_retry() {
    let connection = Connection::ready();
    connection.0.lock().unwrap().refuse_preview_query = true;
    let ide = PreviewIde::new(connection.clone());
    let calls = AtomicUsize::new(0);
    let result = ide
        .start_with_previews(|_snapshot| async {
            calls.fetch_add(1, Ordering::Relaxed);
            Ok::<(), io::Error>(())
        })
        .await;
    assert_eq!(calls.load(Ordering::Relaxed), 0);
    assert!(matches!(
        &result,
        Err(PreviewIdeStartupError::Analysis(PreviewIdeError::Transport(error)))
            if error.kind() == io::ErrorKind::ConnectionReset
    ));
    let message = result.unwrap_err().to_string();
    assert!(message.contains("Failed to retrieve widget previews"));
    assert!(message.contains("running and reachable"));
    let recovered_path = PathBuf::from("src/recovered.rs");
    {
        let mut trace = connection.0.lock().unwrap();
        assert_eq!(trace.barriers, 1);
        assert_eq!(trace.requested_documents, [None]);
        trace.refuse_preview_query = false;
        trace.preview_result = vec![recovered_path.clone()];
    }

    let recovered = ide
        .start_with_previews(|snapshot| async {
            calls.fetch_add(1, Ordering::Relaxed);
            Ok::<_, io::Error>(snapshot)
        })
        .await
        .unwrap();
    assert_eq!(recovered, [recovered_path]);
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    let trace = connection.0.lock().unwrap();
    assert_eq!(trace.barriers, 2);
    assert_eq!(trace.requested_documents, [None, None]);
    assert_eq!((trace.subscriptions, trace.registry_queries), (1, 1));
}

#[cfg(feature = "preview-watch")]
#[tokio::test]
async fn native_manifest_change_updates_the_live_preview_build_inputs_before_restart() {
    use std::fs;

    use incular_devtools::{
        preview_changes::PreviewChange,
        preview_execution::{PreviewExecution, PreviewExecutionKind},
        preview_ide::PreviewIdeReloadHost,
        preview_manifest::{PreviewManifest, PreviewRegeneration},
        preview_reload::{PreviewReload, PreviewReloadCoordinator, PreviewReloadError},
        preview_watcher::{PreviewWatchUpdate, PreviewWatcher},
    };
    use tokio::time::timeout;

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let cargo = root.join("Cargo.toml");
    let scaffold = root.join(".widget_preview");
    fs::create_dir(root.join("src")).unwrap();
    fs::write(root.join("src/lib.rs"), "pub fn preview() {}").unwrap();
    fs::write(&cargo, "[package]\nname='original'\nversion='0.1.0'\n").unwrap();
    let manifest = PreviewManifest::new(&scaffold, "pinned", &cargo);
    manifest.write_scaffold_dependencies(HOST_TEMPLATE).unwrap();
    manifest.generate().unwrap();
    let output = scaffold.join("Cargo.toml");
    let old_manifest = fs::read(manifest.path()).unwrap();

    let connection = Connection::ready();
    let ide = PreviewIde::new(connection.clone());
    ide.start_with_previews(|previews| async move {
        assert!(previews.is_empty());
        Ok::<(), io::Error>(())
    })
    .await
    .unwrap();
    let host = PreviewIdeReloadHost::new(
        ide,
        manifest.clone(),
        HOST_TEMPLATE,
        |_: &Path, _: &Vec<PathBuf>| -> io::Result<()> {
            panic!("manifest edits do not publish source previews")
        },
    );
    let mut execution = PreviewExecution::new();
    let requests = execution.requests();
    assert!(requests.connected());
    let router = manifest.change_router().unwrap();
    let mut watcher = PreviewWatcher::start(router.clone()).unwrap();
    let coordinator = PreviewReloadCoordinator::new(router, host).with_execution_requests(requests);

    fs::write(&cargo, "[package]\nname='renamed'\nversion='0.1.0'\n").unwrap();
    assert_eq!(
        timeout(Duration::from_secs(5), watcher.next_update())
            .await
            .expect("native watcher did not report the Cargo manifest")
            .unwrap(),
        Some(PreviewWatchUpdate::Change(PreviewChange::Manifest(
            cargo.clone()
        )))
    );
    assert_eq!(
        coordinator.handle(&cargo).await.unwrap(),
        PreviewReload::ManifestRefreshed(cargo.clone())
    );

    let applied = timeout(
        Duration::from_secs(1),
        execution.perform_next(|operation| {
            let contents = fs::read_to_string(&output).unwrap();
            let generated: toml::Table = contents.parse().unwrap();
            for entries in [&generated["dependencies"], &generated["patch"]["crates-io"]] {
                let entries = entries.as_table().unwrap();
                assert!(!entries.contains_key("original"));
                let path = entries["renamed"]["path"].as_str().unwrap();
                assert_eq!(Path::new(path).canonicalize().unwrap(), root);
            }
            assert_eq!(generated["dependencies"]["base"].as_str(), Some("1.2.3"));
            assert_ne!(fs::read(manifest.path()).unwrap(), old_manifest);
            assert_eq!(manifest.regeneration().unwrap(), PreviewRegeneration::None);
            std::future::ready(operation)
        }),
    )
    .await
    .expect("preview host did not get a restart request");
    assert_eq!(applied, Some(PreviewExecutionKind::HotRestart));

    let current_cargo = fs::read(&output).unwrap();
    let current_manifest = fs::read(manifest.path()).unwrap();
    fs::write(&cargo, "[broken").unwrap();
    assert!(matches!(
        coordinator.handle(&cargo).await,
        Err(PreviewReloadError::Manifest(_))
    ));
    assert_eq!(fs::read(&output).unwrap(), current_cargo);
    assert_eq!(fs::read(manifest.path()).unwrap(), current_manifest);
    let next = execution.perform_next(std::future::ready);
    assert!(poll!(std::pin::pin!(next)).is_pending());
    let trace = connection.0.lock().unwrap();
    assert_eq!(trace.barriers, 1); // Startup only.
    assert_eq!(trace.requested_documents, [None]);
}
