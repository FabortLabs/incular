//! Native filesystem notifications for preview source and manifest changes.

use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    fs, io,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use notify::{
    Config, ErrorKind, Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher,
    event::{CreateKind, ModifyKind, RemoveKind},
};
use tokio::sync::{Notify, mpsc, watch};

use crate::preview_changes::{PreviewChange, PreviewChangeRouter, PreviewChangeScope};

/// An accepted filesystem notification or a request for a full refresh.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PreviewWatchUpdate {
    /// A registered source or manifest changed.
    Change(PreviewChange),
    /// The scope changed or the backend could not retain all events.
    RescanRequired,
}

/// A native watch failed or its configured source scope could not be read.
#[derive(Debug, thiserror::Error)]
pub enum PreviewWatchError {
    /// Couldn't resolve the configured watch directories.
    #[error("could not read preview watch scope: {0}")]
    Scope(#[from] std::io::Error),
    /// The selected operating-system watcher failed.
    #[error("preview filesystem watcher failed: {0}")]
    Backend(#[from] notify::Error),
}

#[derive(Default)]
struct Overflow {
    dropped: AtomicBool,
    signal: Notify,
}

struct WatchBackend {
    watcher: RecommendedWatcher,
    events: mpsc::Receiver<notify::Result<Event>>,
    overflow: Arc<Overflow>,
    #[cfg(test)]
    injected_events: mpsc::Sender<notify::Result<Event>>,
}

impl WatchBackend {
    fn open() -> Result<Self, notify::Error> {
        let (sender, events) = mpsc::channel(128);
        #[cfg(test)]
        let injected_events = sender.clone();
        let overflow = Arc::new(Overflow::default());
        let signal = overflow.clone();
        let watcher = RecommendedWatcher::new(
            move |event| {
                if matches!(
                    sender.try_send(event),
                    Err(mpsc::error::TrySendError::Full(_))
                ) {
                    signal.dropped.store(true, Ordering::Release);
                    signal.signal.notify_one();
                }
            },
            Config::default().with_follow_symlinks(false),
        )?;
        Ok(Self {
            watcher,
            events,
            overflow,
            #[cfg(test)]
            injected_events,
        })
    }

    fn watch(&mut self, path: &Path, recursive: bool) -> Result<(), notify::Error> {
        let mode = if recursive {
            RecursiveMode::Recursive
        } else {
            RecursiveMode::NonRecursive
        };
        self.watcher.watch(path, mode)
    }
}

/// Watches only registered preview source directories and manifest parents.
/// There is no application polling loop. Dropping it releases the backend.
pub struct PreviewWatcher {
    scope: Arc<PreviewChangeScope>,
    routing: watch::Receiver<Arc<PreviewChangeScope>>,
    backend: WatchBackend,
    installed: BTreeMap<PathBuf, bool>,
    source_directories: BTreeSet<PathBuf>,
    pending: VecDeque<PreviewChange>,
    last_recovery: Option<Instant>,
}

impl PreviewWatcher {
    /// Starts a bounded native watcher for this router's current workspace.
    pub fn start(router: PreviewChangeRouter) -> Result<Self, PreviewWatchError> {
        let mut routing = router.subscribe();
        let scope = routing.borrow_and_update().clone();
        let mut stream = Self {
            scope,
            routing,
            backend: WatchBackend::open()?,
            installed: BTreeMap::new(),
            source_directories: BTreeSet::new(),
            pending: VecDeque::new(),
            last_recovery: None,
        };
        stream.refresh_after_gap()?;
        Ok(stream)
    }

    /// Waits for the next relevant change. Irrelevant accesses and metadata
    /// events do not trigger reanalysis. A rescan notice must be handled before
    /// any caller treats the pending event stream as a complete history.
    pub async fn next_update(&mut self) -> Result<Option<PreviewWatchUpdate>, PreviewWatchError> {
        loop {
            let new_scope = {
                let scope = self.routing.borrow_and_update();
                (!Arc::ptr_eq(&self.scope, &scope)).then(|| scope.clone())
            };
            if let Some(scope) = new_scope {
                let old_scope = std::mem::replace(&mut self.scope, scope);
                if let Err(error) = self.refresh_after_gap() {
                    self.scope = old_scope;
                    return Err(error);
                }
                self.pending.retain(|change| {
                    let path = match change {
                        PreviewChange::Source(path) | PreviewChange::Manifest(path) => path,
                    };
                    self.scope.route(path.as_path()).as_ref() == Some(change)
                });
                // Files may have changed between metadata publication and
                // installation of the new OS watches; use the existing
                // rescan boundary instead of claiming a complete stream.
                return Ok(Some(PreviewWatchUpdate::RescanRequired));
            }
            if self.backend.overflow.dropped.swap(false, Ordering::AcqRel) {
                self.refresh_after_gap()?;
                return Ok(Some(PreviewWatchUpdate::RescanRequired));
            }
            if let Some(change) = self.pending.pop_front() {
                return Ok(Some(PreviewWatchUpdate::Change(change)));
            }
            let routing_open = self.routing.has_changed().is_ok();
            let event = tokio::select! {
                biased;
                _ = self.routing.changed(), if routing_open => continue,
                _ = self.backend.overflow.signal.notified() => continue,
                event = self.backend.events.recv() => event,
            };
            let Some(event) = event else { return Ok(None) };
            let event = match event {
                Ok(event) => event,
                Err(error) if recoverable_backend_gap(&error) => {
                    let now = Instant::now();
                    if self
                        .last_recovery
                        .is_some_and(|last| now.duration_since(last) < Duration::from_secs(1))
                    {
                        return Err(error.into());
                    }
                    self.last_recovery = Some(now);
                    self.reopen_after_backend_gap()?;
                    return Ok(Some(PreviewWatchUpdate::RescanRequired));
                }
                Err(error) => return Err(error.into()),
            };
            if event.need_rescan() {
                self.refresh_after_gap()?;
                return Ok(Some(PreviewWatchUpdate::RescanRequired));
            }
            if matches!(
                event.kind,
                EventKind::Create(CreateKind::Folder | CreateKind::Any)
                    | EventKind::Remove(RemoveKind::Folder | RemoveKind::Any)
                    | EventKind::Modify(ModifyKind::Name(_))
            ) {
                let changed = if self.refresh_scope()? {
                    self.refresh_source_directories()?;
                    true
                } else {
                    let mut changed = false;
                    for path in &event.paths {
                        changed |= self.refresh_source_subtree(path)?;
                    }
                    changed
                };
                // Install any newly required watches before looking for
                // complete packages, so a manifest written between these
                // operations is either observed here or queued by the OS.
                for path in &event.paths {
                    if let Some(change) = self.scope.moved_workspace_package(path)?
                        && !self.pending.contains(&change)
                    {
                        self.pending.push_back(change);
                    }
                }
                if changed {
                    // Recursive backends may report only the directory for
                    // a subtree move, leaving no events for its source files.
                    return Ok(Some(PreviewWatchUpdate::RescanRequired));
                }
            }
            if matches!(
                event.kind,
                EventKind::Any
                    | EventKind::Create(_)
                    | EventKind::Remove(_)
                    | EventKind::Modify(
                        ModifyKind::Any | ModifyKind::Data(_) | ModifyKind::Name(_)
                    )
            ) {
                for path in event.paths {
                    if !path.is_dir()
                        && let Some(change) = self.scope.route(path)
                        && !self.pending.contains(&change)
                    {
                        self.pending.push_back(change);
                    }
                }
            }
        }
    }

    fn reopen_after_backend_gap(&mut self) -> Result<(), PreviewWatchError> {
        let installed = self.scope.watch_plan()?;
        let mut backend = WatchBackend::open()?;
        for (path, recursive) in &installed {
            backend.watch(path, *recursive)?;
        }
        let stack = self.scope.source_roots().map(|path| (path, true)).collect();
        let source_directories = self.collect_source_directories(stack)?;
        // Install the whole replacement before dropping the old subscription.
        // Its queued events no longer describe a complete stream; rescan
        // from current source and keep only the replacement channel's events.
        self.backend = backend;
        self.installed = installed;
        self.source_directories = source_directories;
        self.pending.clear();
        Ok(())
    }

    fn refresh_after_gap(&mut self) -> Result<(), PreviewWatchError> {
        self.refresh_scope()?;
        self.refresh_source_directories()?;
        Ok(())
    }

    fn refresh_source_directories(&mut self) -> io::Result<bool> {
        // A broader topology watch can cover several known source roots.
        // Preserve the local source inventory even when that watch dedupes
        // the corresponding explicit watches.
        let stack = self.scope.source_roots().map(|path| (path, true)).collect();
        let next = self.collect_source_directories(stack)?;
        let changed = next != self.source_directories;
        self.source_directories = next;
        Ok(changed)
    }

    fn refresh_source_subtree(&mut self, path: &Path) -> io::Result<bool> {
        if !self.scope.is_source_directory(path) {
            return Ok(false);
        }
        let current = self
            .source_directories
            .range(path.to_owned()..)
            .take_while(|known| known.starts_with(path));
        if !self.source_directories.contains(path)
            && !fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_dir())
        {
            return Ok(false);
        }
        // Work only on the affected subtree for routine local events.
        let next = self.collect_source_directories(vec![(path.to_owned(), true)])?;
        if current.clone().eq(&next) {
            return Ok(false);
        }
        let stale: Vec<_> = current.cloned().collect();
        for path in stale {
            self.source_directories.remove(&path);
        }
        self.source_directories.extend(next);
        Ok(true)
    }

    fn collect_source_directories(
        &self,
        mut stack: Vec<(PathBuf, bool)>,
    ) -> io::Result<BTreeSet<PathBuf>> {
        let mut next = BTreeSet::new();
        while let Some((path, recursive)) = stack.pop() {
            // A directory can vanish while rename events are still queued.
            let metadata = match fs::symlink_metadata(&path) {
                Ok(metadata) => metadata,
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(error) => return Err(error),
            };
            if !metadata.is_dir() {
                continue;
            }
            if recursive {
                let entries = match fs::read_dir(&path) {
                    Ok(entries) => entries,
                    Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                    Err(error) => return Err(error),
                };
                for entry in entries {
                    let entry = entry?;
                    match entry.file_type() {
                        Ok(kind) if kind.is_dir() => {
                            let child = entry.path();
                            if self.scope.is_source_directory(&child) {
                                stack.push((child, true));
                            }
                        }
                        Ok(_) => {}
                        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                        Err(error) => return Err(error),
                    }
                }
            }
            next.insert(path);
        }
        Ok(next)
    }

    fn refresh_scope(&mut self) -> Result<bool, PreviewWatchError> {
        let next = self.scope.watch_plan()?;
        if self.installed == next {
            return Ok(false);
        }
        for (path, recursive) in &next {
            if self.installed.get(path) != Some(recursive) {
                self.backend.watch(path, *recursive)?;
                self.installed.insert(path.clone(), *recursive);
            }
        }
        let stale: Vec<_> = self
            .installed
            .keys()
            .filter(|path| !next.contains_key(*path))
            .cloned()
            .collect();
        for path in stale {
            if let Err(error) = self.backend.watcher.unwatch(&path)
                && !matches!(error.kind, ErrorKind::WatchNotFound)
            {
                return Err(error.into());
            }
            self.installed.remove(&path);
        }
        Ok(true)
    }
}

fn recoverable_backend_gap(error: &notify::Error) -> bool {
    match &error.kind {
        ErrorKind::PathNotFound | ErrorKind::WatchNotFound => true,
        ErrorKind::Io(error) => matches!(
            error.kind(),
            io::ErrorKind::Interrupted
                | io::ErrorKind::NotFound
                | io::ErrorKind::BrokenPipe
                | io::ErrorKind::UnexpectedEof
        ),
        _ => false,
    }
}

#[cfg(test)]
mod backend_recovery_tests {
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

    #[tokio::test]
    async fn native_backend_gap_rescans_and_keeps_watching() {
        let (temp, mut watcher) = watcher();
        watcher
            .backend
            .injected_events
            .send(Err(notify::Error::io(io::Error::new(
                io::ErrorKind::Interrupted,
                "temporary native watch interruption",
            ))))
            .await
            .unwrap();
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
        watcher
            .backend
            .injected_events
            .send(Err(notify::Error::new(ErrorKind::MaxFilesWatch)))
            .await
            .unwrap();
        assert!(matches!(
            watcher.next_update().await,
            Err(PreviewWatchError::Backend(notify::Error {
                kind: ErrorKind::MaxFilesWatch,
                ..
            })),
        ));
        watcher.last_recovery = Some(Instant::now());
        watcher
            .backend
            .injected_events
            .send(Err(notify::Error::io(io::Error::new(
                io::ErrorKind::Interrupted,
                "second immediate watch interruption",
            ))))
            .await
            .unwrap();
        assert!(matches!(
            watcher.next_update().await,
            Err(PreviewWatchError::Backend(notify::Error {
                kind: ErrorKind::Io(_),
                ..
            })),
        ));
    }
}
