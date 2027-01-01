//! Versioned, opt-in declarative application restoration.
//!
//! This module deliberately stores only application-supplied JSON values and
//! stable descriptors. Retained widgets, native windows, GPU objects, tasks,
//! callbacks, gestures, and semantics are never part of a snapshot.

use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet, HashSet},
    fmt,
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
    rc::{Rc, Weak},
    sync::{Arc, Mutex},
    time::Duration,
};

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;

use incular_core::{
    RestorationBackend, RestorationKey, RestorationScope,
    reactivity::{DependencySource, Subscription},
};

use crate::{Signal, tasks};

mod date;
mod enumeration;
mod handoff;
mod properties;
mod relocation;
#[cfg(any(test, target_arch = "wasm32"))]
mod tab;
mod text;
pub use date::{
    RestorableDateTime, RestorableDateTimeN, RestorationDateOutOfRange, RestorationDateTime,
};
pub use enumeration::{RestorableEnum, RestorableEnumError, RestorableEnumN};
pub use handoff::{PendingRestorationScope, RestorationHandoffError, RestorationOwnershipConflict};
pub use properties::{RestorationPropertyRegistry, RestorationRegistrationError};
pub use relocation::RestorationRelocationError;
pub use text::RestorableTextEditingController;

/// The Incular-owned snapshot format. It is intentionally independent from
/// the application's own restoration schema version.
pub const FRAMEWORK_RESTORATION_FORMAT_VERSION: u32 = 1;

/// Normal local-state debounce. Writes are coalesced and happen on Tokio's
/// blocking pool, never on an ordinary UI mutation.
pub const DEFAULT_RESTORATION_DEBOUNCE: Duration = Duration::from_millis(250);

/// A deliberately generous bound for small declarative session state. This is
/// not a database or a place for files, images, credentials, or tokens.
pub const DEFAULT_RESTORATION_SNAPSHOT_LIMIT: usize = 8 * 1024 * 1024;

/// Maximum number of automatic retry attempts after a failed save. Retries
/// use bounded exponential backoff; a new mutation always schedules a normal
/// debounced save regardless of this counter.
pub const MAX_RESTORATION_SAVE_RETRIES: u32 = 3;

/// Base delay for the bounded retry backoff.
pub const RESTORATION_RETRY_BACKOFF: Duration = Duration::from_millis(500);

/// Error reported by a persistence store. Store errors are diagnostics, not
/// application-fatal failures.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct RestorationStoreError {
    message: String,
}

impl RestorationStoreError {
    #[must_use]
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

/// Small persistence boundary for restoration snapshots. Implementations must
/// leave the previous valid snapshot untouched when `save` returns an error.
pub trait RestorationStore: Send + Sync + 'static {
    fn load(&self) -> Result<Option<Vec<u8>>, RestorationStoreError>;
    fn save(&self, bytes: &[u8]) -> Result<(), RestorationStoreError>;
    fn remove(&self) -> Result<(), RestorationStoreError>;

    /// Runs `work`, which loads and then saves, while no other process does
    /// the same with this store, as far as the store can prevent that. The
    /// default only runs it.
    fn exclusively(
        &self,
        work: &mut dyn FnMut() -> Result<(), RestorationStoreError>,
    ) -> Result<(), RestorationStoreError> {
        work()
    }

    /// Keeps a copy of stored bytes that nobody could read, before `save`
    /// replaces them. The default keeps none.
    fn keep_damaged(&self, _bytes: &[u8]) -> Result<(), RestorationStoreError> {
        Ok(())
    }

    /// Returns a human-readable location when one exists. In-memory stores
    /// intentionally return `None`.
    fn location(&self) -> Option<PathBuf> {
        None
    }
}

/// Deterministic store for tests and embedding. It also supports injected
/// write failures so crash-safety behaviour can be verified without a real
/// user directory.
#[derive(Default)]
pub struct InMemoryRestorationStore {
    bytes: Mutex<Option<Vec<u8>>>,
    fail_next_save: Mutex<Option<String>>,
}

impl InMemoryRestorationStore {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn fail_next_save(&self, message: impl Into<String>) {
        *self
            .fail_next_save
            .lock()
            .expect("restoration test-store failure mutex") = Some(message.into());
    }

    #[must_use]
    pub fn bytes(&self) -> Option<Vec<u8>> {
        self.bytes
            .lock()
            .expect("restoration test-store bytes mutex")
            .clone()
    }

    pub fn set_bytes(&self, bytes: Option<Vec<u8>>) {
        *self
            .bytes
            .lock()
            .expect("restoration test-store bytes mutex") = bytes;
    }
}

impl RestorationStore for InMemoryRestorationStore {
    fn load(&self) -> Result<Option<Vec<u8>>, RestorationStoreError> {
        Ok(self.bytes())
    }

    fn save(&self, bytes: &[u8]) -> Result<(), RestorationStoreError> {
        if let Some(message) = self
            .fail_next_save
            .lock()
            .expect("restoration test-store failure mutex")
            .take()
        {
            return Err(RestorationStoreError::new(message));
        }
        *self
            .bytes
            .lock()
            .expect("restoration test-store bytes mutex") = Some(bytes.to_vec());
        Ok(())
    }

    fn remove(&self) -> Result<(), RestorationStoreError> {
        *self
            .bytes
            .lock()
            .expect("restoration test-store bytes mutex") = None;
        Ok(())
    }
}

/// File-backed default persistence store. A new snapshot is completely
/// flushed to a temporary sibling and then renamed into place. On platforms
/// where replacement cannot be atomic, the rename fails rather than deleting
/// the only known-good file; the next mutation may retry it. This guarantees
/// that a reported failed save never overwrites the previous valid snapshot,
/// while filesystem/power-loss durability remains platform/filesystem-specific.
#[derive(Clone, Debug)]
pub struct FileRestorationStore {
    path: PathBuf,
}

impl FileRestorationStore {
    #[must_use]
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// Derives an application-specific user state path with the operating
    /// system's standard project-directory conventions. `application_id` must
    /// be stable across launches and filesystem-safe: empty, path-separator,
    /// current/parent-directory, NUL, and control-character ids are rejected
    /// rather than escaping the application data directory. So are ids with
    /// `:`, `*`, `?`, `"`, `<`, `>` or `|`, which Windows allows in no name.
    pub fn for_application(application_id: &str) -> Result<Self, RestorationStoreError> {
        validate_application_id(application_id)?;
        let base = incular_platform::application_data_local_directory(application_id).ok_or_else(
            || {
                RestorationStoreError::new(
                    "standard application data directory is unavailable for restoration",
                )
            },
        )?;
        Ok(Self::new(base.join("restoration.json")))
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The path with `suffix` after the file name.
    fn sibling(&self, suffix: &str) -> PathBuf {
        let mut path = self.path.clone().into_os_string();
        path.push(suffix);
        path.into()
    }

    /// Locks a file beside the snapshot, as a save replaces the snapshot
    /// itself. The lock ends with the returned file. `None` if the file
    /// system has no locks, or if another process keeps it for too long: it
    /// may be suspended, and that must not keep this one from saving.
    #[cfg(not(target_arch = "wasm32"))]
    fn lock(&self) -> Option<File> {
        const ATTEMPTS: u32 = 50;
        const PAUSE: Duration = Duration::from_millis(10);

        fs::create_dir_all(self.path.parent()?).ok()?;
        let file = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.sibling(".lock"))
            .ok()?;
        for _ in 0..ATTEMPTS {
            match file.try_lock() {
                Ok(()) => return Some(file),
                Err(fs::TryLockError::WouldBlock) => std::thread::sleep(PAUSE),
                Err(fs::TryLockError::Error(_)) => return None,
            }
        }
        None
    }
}

impl RestorationStore for FileRestorationStore {
    fn load(&self) -> Result<Option<Vec<u8>>, RestorationStoreError> {
        match File::open(&self.path) {
            Ok(mut file) => {
                let mut bytes = Vec::new();
                file.read_to_end(&mut bytes)
                    .map_err(|error| RestorationStoreError::new(error.to_string()))?;
                Ok(Some(bytes))
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(RestorationStoreError::new(error.to_string())),
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn save(&self, _bytes: &[u8]) -> Result<(), RestorationStoreError> {
        Err(RestorationStoreError::new(
            "file restoration snapshots are unavailable in browsers",
        ))
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn save(&self, bytes: &[u8]) -> Result<(), RestorationStoreError> {
        let parent = self.path.parent().ok_or_else(|| {
            RestorationStoreError::new("restoration snapshot path has no parent directory")
        })?;
        fs::create_dir_all(parent)
            .map_err(|error| RestorationStoreError::new(error.to_string()))?;
        use std::io::Write as _;

        let mut temporary = tempfile::NamedTempFile::new_in(parent)
            .map_err(|error| RestorationStoreError::new(error.to_string()))?;
        temporary
            .write_all(bytes)
            .and_then(|()| temporary.flush())
            .and_then(|()| temporary.as_file().sync_all())
            .map_err(|error| RestorationStoreError::new(error.to_string()))?;
        temporary
            .persist(&self.path)
            .map_err(|error| RestorationStoreError::new(error.error.to_string()))?;
        // Syncing the directory is unavailable on some desktop platforms; the
        // snapshot file itself has been flushed before replacement.
        Ok(())
    }

    /// Holds a lock on a sibling file with `.lock` after its name. It waits
    /// at most half a second for another process, and then goes on without.
    #[cfg(not(target_arch = "wasm32"))]
    fn exclusively(
        &self,
        work: &mut dyn FnMut() -> Result<(), RestorationStoreError>,
    ) -> Result<(), RestorationStoreError> {
        let _lock = self.lock();
        work()
    }

    /// Keeps the latest damaged content in a sibling file with `.damaged`
    /// after its name.
    fn keep_damaged(&self, bytes: &[u8]) -> Result<(), RestorationStoreError> {
        Self::new(self.sibling(".damaged")).save(bytes)
    }

    fn remove(&self) -> Result<(), RestorationStoreError> {
        match fs::remove_file(&self.path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(RestorationStoreError::new(error.to_string())),
        }
    }

    fn location(&self) -> Option<PathBuf> {
        Some(self.path.clone())
    }
}

/// Browser persistence store: the snapshot is a JSON string in the page
/// origin's `localStorage`, under a key derived from the application ID.
/// `localStorage` replaces a value in one step, so a failed save (for
/// example a full quota) leaves the previous snapshot in place.
///
/// All tabs of the origin share it. [`RestorationConfig::file_backed`] also
/// keeps a snapshot for each tab.
#[cfg(target_arch = "wasm32")]
#[derive(Clone, Debug)]
pub struct BrowserRestorationStore {
    key: String,
}

#[cfg(target_arch = "wasm32")]
impl BrowserRestorationStore {
    /// Uses the storage key `incular.restoration.<application_id>`, with the
    /// same application ID rules as [`FileRestorationStore::for_application`].
    pub fn for_application(application_id: &str) -> Result<Self, RestorationStoreError> {
        validate_application_id(application_id)?;
        Ok(Self {
            key: format!("incular.restoration.{application_id}"),
        })
    }

    #[must_use]
    pub fn key(&self) -> &str {
        &self.key
    }

    fn storage() -> Result<web_sys::Storage, RestorationStoreError> {
        web_sys::window()
            .and_then(|window| window.local_storage().ok().flatten())
            .ok_or_else(|| RestorationStoreError::new("localStorage is unavailable"))
    }
}

#[cfg(target_arch = "wasm32")]
fn storage_error(error: wasm_bindgen::JsValue) -> RestorationStoreError {
    RestorationStoreError::new(format!("browser storage: {error:?}"))
}

#[cfg(target_arch = "wasm32")]
impl RestorationStore for BrowserRestorationStore {
    fn load(&self) -> Result<Option<Vec<u8>>, RestorationStoreError> {
        Ok(Self::storage()?
            .get_item(&self.key)
            .map_err(storage_error)?
            .map(String::into_bytes))
    }

    fn save(&self, bytes: &[u8]) -> Result<(), RestorationStoreError> {
        let text = std::str::from_utf8(bytes)
            .map_err(|_| RestorationStoreError::new("restoration snapshot is not UTF-8"))?;
        Self::storage()?
            .set_item(&self.key, text)
            .map_err(storage_error)
    }

    /// Keeps the latest damaged value under the key with `.damaged` after it.
    fn keep_damaged(&self, bytes: &[u8]) -> Result<(), RestorationStoreError> {
        let key = format!("{}.damaged", self.key);
        Self { key }.save(bytes)
    }

    fn remove(&self) -> Result<(), RestorationStoreError> {
        Self::storage()?
            .remove_item(&self.key)
            .map_err(storage_error)
    }

    fn location(&self) -> Option<PathBuf> {
        Some(PathBuf::from(format!("localStorage:{}", self.key)))
    }
}

/// Where [`Preferences`](crate::Preferences) of an application are kept: next
/// to its restoration snapshot, or in `localStorage`.
pub(crate) fn preferences_store(
    application_id: &str,
    name: Option<&str>,
) -> Result<Arc<dyn RestorationStore>, RestorationStoreError> {
    validate_application_id(application_id)?;
    #[cfg(not(target_arch = "wasm32"))]
    {
        let directory = incular_platform::application_data_local_directory(application_id)
            .ok_or_else(|| {
                RestorationStoreError::new("this system names no application data directory")
            })?;
        let file = name.map_or_else(
            || "preferences.json".to_owned(),
            |name| format!("preferences-{name}.json"),
        );
        Ok(Arc::new(FileRestorationStore::new(directory.join(file))))
    }
    #[cfg(target_arch = "wasm32")]
    {
        // Application IDs contain no slash, so the keys cannot collide.
        let name = name.map(|name| format!("/{name}")).unwrap_or_default();
        Ok(Arc::new(BrowserRestorationStore {
            key: format!("incular.preferences.{application_id}{name}"),
        }))
    }
}

/// Stable configuration for an opt-in application restoration session.
#[derive(Clone)]
pub struct RestorationConfig {
    application_id: String,
    application_schema_version: u32,
    store: Arc<dyn RestorationStore>,
    snapshot_limit: usize,
    debounce: Duration,
    migration: Option<RestorationMigration>,
    forget_when_closed: bool,
}

impl fmt::Debug for RestorationConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RestorationConfig")
            .field("application_id", &self.application_id)
            .field(
                "application_schema_version",
                &self.application_schema_version,
            )
            .field("snapshot_limit", &self.snapshot_limit)
            .field("debounce", &self.debounce)
            .field("forget_when_closed", &self.forget_when_closed)
            .field("store_location", &self.store.location())
            .finish_non_exhaustive()
    }
}

/// Application-owned migration invoked before any restored value is exposed to
/// a UI build. It receives the old schema version and the complete JSON
/// document; failures safely fall back to default state.
pub type RestorationMigration = Arc<dyn Fn(u32, &mut Value) -> Result<(), String> + 'static>;

impl RestorationConfig {
    #[must_use]
    pub fn new(
        application_id: impl Into<String>,
        application_schema_version: u32,
        store: Arc<dyn RestorationStore>,
    ) -> Self {
        Self {
            application_id: application_id.into(),
            application_schema_version,
            store,
            snapshot_limit: DEFAULT_RESTORATION_SNAPSHOT_LIMIT,
            debounce: DEFAULT_RESTORATION_DEBOUNCE,
            migration: None,
            forget_when_closed: false,
        }
    }

    /// Uses the platform's default persistent store: a
    /// [`FileRestorationStore`] in the application data directory natively,
    /// and web storage in browsers, which have no files. There each tab
    /// restores its own state when it reloads (`sessionStorage`), and a new
    /// tab starts with the latest state of any tab (`BrowserRestorationStore`).
    pub fn file_backed(
        application_id: impl Into<String>,
        application_schema_version: u32,
    ) -> Result<Self, RestorationStoreError> {
        let application_id = application_id.into();
        #[cfg(not(target_arch = "wasm32"))]
        let store = Arc::new(FileRestorationStore::for_application(&application_id)?);
        #[cfg(target_arch = "wasm32")]
        let store = {
            let latest = BrowserRestorationStore::for_application(&application_id)?;
            let own = tab::SessionStorage {
                key: latest.key.clone(),
            };
            Arc::new(tab::TabRestorationStore::new(
                Arc::new(own),
                Arc::new(latest),
            ))
        };
        Ok(Self::new(application_id, application_schema_version, store))
    }

    #[must_use]
    pub fn with_snapshot_limit(mut self, bytes: usize) -> Self {
        self.snapshot_limit = bytes.max(1);
        self
    }

    #[must_use]
    pub fn with_debounce(mut self, debounce: Duration) -> Self {
        self.debounce = debounce;
        self
    }

    #[must_use]
    pub fn with_migration(mut self, migration: RestorationMigration) -> Self {
        self.migration = Some(migration);
        self
    }

    /// Starts afresh after someone closes the app on a phone, as Flutter's
    /// state restoration does: the state is back only if the system ended the
    /// app to free memory. Without this it is back after every restart.
    ///
    /// Other platforms do not end apps on their own, so nothing changes there.
    #[must_use]
    pub fn forget_when_closed(mut self) -> Self {
        self.forget_when_closed = true;
        self
    }

    pub(crate) const fn forgets_when_closed(&self) -> bool {
        self.forget_when_closed
    }

    #[must_use]
    pub fn application_id(&self) -> &str {
        &self.application_id
    }

    #[must_use]
    pub const fn application_schema_version(&self) -> u32 {
        self.application_schema_version
    }
}

/// Native-free, stable data for a restorable window. DPI, physical framebuffer
/// dimensions, positions, native handles, and runtime `WindowId`s are omitted.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RestoredWindow {
    pub restoration_id: String,
    pub kind: String,
    pub logical_width: f32,
    pub logical_height: f32,
    pub maximized: bool,
    pub fullscreen: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct SnapshotDocument {
    framework_format_version: u32,
    application_schema_version: u32,
    snapshot_generation: u64,
    application_id: String,
    #[serde(default)]
    state: BTreeMap<String, Value>,
    // Older snapshots encode only values. A scope that has been claimed
    // can persist without inventing an application value inside it.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    claimed_scopes: BTreeSet<String>,
    #[serde(default)]
    windows: Vec<RestoredWindow>,
}

impl SnapshotDocument {
    fn empty(config: &RestorationConfig) -> Self {
        Self {
            framework_format_version: FRAMEWORK_RESTORATION_FORMAT_VERSION,
            application_schema_version: config.application_schema_version,
            snapshot_generation: 0,
            application_id: config.application_id.clone(),
            state: BTreeMap::new(),
            claimed_scopes: BTreeSet::new(),
            windows: Vec::new(),
        }
    }
}

/// Value-free restoration health and write-coalescing diagnostics.
///
/// Non-exhaustive so future counters do not break downstream construction;
/// read the fields and compare with `==` as before.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct RestorationDiagnostics {
    pub restoration_loads: u64,
    pub restoration_load_failures: u64,
    pub restoration_migrations: u64,
    pub restoration_values: usize,
    pub restoration_scopes: usize,
    pub dirty_generation: u64,
    pub persisted_generation: u64,
    pub save_requests: u64,
    pub save_coalesced: u64,
    pub saves_started: u64,
    pub saves_completed: u64,
    pub save_failures: u64,
    pub snapshot_bytes: usize,
    pub peak_snapshot_bytes: usize,
    pub restored_windows: u64,
    pub skipped_windows: u64,
    pub restored_routes: u64,
    pub invalid_routes: u64,
    pub restored_scroll_positions: u64,
    pub stale_or_invalid_values: u64,
    /// Message of the most recent save failure, if any. Cleared after the
    /// next successful save. This makes permanent conditions such as an
    /// oversized snapshot diagnosable without a debugger.
    pub last_save_error: Option<String>,
}

struct ManagerState {
    snapshot: SnapshotDocument,
    /// Value count per scope plus one for each explicitly claimed scope.
    scope_counts: BTreeMap<String, usize>,
    diagnostics: RestorationDiagnostics,
    dirty: bool,
    debounce_pending: bool,
    flush_after_frame: bool,
    save_in_flight: bool,
    consecutive_save_failures: u32,
    retry_pending: bool,
    persist_migrated_snapshot: bool,
    active_scope_paths: HashSet<String>,
    mounted_namespaces: BTreeMap<String, usize>,
    /// Optional process-local diagnostics, never part of the snapshot.
    scope_debug_owners: BTreeMap<String, String>,
    pending_scope_handoffs: BTreeMap<String, usize>,
    handoff_epoch: u64,
}

struct RestorationManagerInner {
    config: RestorationConfig,
    state: std::cell::RefCell<ManagerState>,
    scheduler: std::cell::RefCell<Option<Weak<std::cell::RefCell<tasks::TaskScheduler>>>>,
    _lifetime: incular_core::memory::allocations::ObjectLifetime,
}

/// Runtime-owned manager. The core restoration scope adapts to this manager;
/// applications normally interact through `BuildContext` and `Restorable<T>`.
#[derive(Clone)]
pub(crate) struct RestorationManager {
    inner: Rc<RestorationManagerInner>,
}

/// Cloneable UI-thread capability for explicit restoration actions. It is safe
/// to retain in callbacks: operations update only the in-memory declarative
/// snapshot and schedule normal Tokio-backed persistence work.
#[derive(Clone)]
pub struct RestorationHandle {
    manager: RestorationManager,
}

impl RestorationHandle {
    pub(crate) fn new(manager: RestorationManager) -> Self {
        Self { manager }
    }

    pub fn reset(&self) {
        self.manager.reset();
    }

    pub fn flush(&self) {
        self.manager.flush();
    }

    /// Explicitly removes a stable scope and its descendants, returning
    /// the number of values removed. Temporary rebuilds should keep their
    /// scopes intact.
    pub fn remove_scope(&self, scope: &RestorationScope) -> usize {
        self.manager.remove_scope(scope.path())
    }

    /// Records navigation recovery without exposing live navigator internals.
    pub fn note_navigation_restore(&self, restored_routes: u64, invalid_routes: u64) {
        self.manager
            .note_navigation_restore(restored_routes, invalid_routes);
    }

    /// Claims one stable scope path for the guard's lifetime. A second live
    /// claim of the same path fails instead of silently sharing persistence
    /// state; windows already hold claims for their own scopes, so use this
    /// for application-owned dynamic scopes that must stay unique while
    /// mounted. A new bucket is persisted even when empty. Dropping the
    /// guard releases ownership, not the persisted bucket.
    pub fn claim_scope(&self, scope: &RestorationScope) -> Result<ClaimedRestorationScope, String> {
        let lease = self.manager.acquire_scope(scope.path())?;
        self.manager.remember_encoded_scope(&lease.path);
        Ok(ClaimedRestorationScope { _lease: lease })
    }

    #[must_use]
    pub fn diagnostics(&self) -> RestorationDiagnostics {
        self.manager.diagnostics()
    }

    #[must_use]
    pub fn path(&self) -> Option<PathBuf> {
        self.manager.store_location()
    }
}

/// Live claim on one stable restoration scope path. Dropping releases the
/// path so a later mount may claim it; see
/// [`RestorationHandle::claim_scope`].
pub struct ClaimedRestorationScope {
    _lease: ScopeLease,
}

impl ClaimedRestorationScope {
    /// Names the live owner for explicit handoff diagnostics. The name is
    /// removed when this claim ends and is never serialized.
    #[must_use]
    pub fn with_debug_owner(self, name: impl Into<String>) -> Self {
        let name = name.into();
        if let Some(manager) = self._lease.manager.upgrade() {
            manager
                .state
                .borrow_mut()
                .scope_debug_owners
                .insert(self._lease.path.clone(), name);
        }
        self
    }

    /// Returns this live claim's optional diagnostic name, not saved data.
    pub fn debug_owner(&self) -> Option<String> {
        let manager = self._lease.manager.upgrade()?;
        let state = manager.state.borrow();
        state.scope_debug_owners.get(&self._lease.path).cloned()
    }

    /// Explicitly releases this claim and deletes the persisted subtree.
    /// Ordinary drop still releases ownership without deleting saved data.
    /// Returns the number of removed values, excluding empty-scope metadata.
    pub fn dispose(self) -> usize {
        let manager = self._lease.manager.upgrade();
        let path = self._lease.path.clone();
        drop(self);
        manager.map_or(0, |inner| {
            RestorationManager { inner }.remove_encoded_scope(&path)
        })
    }
}

impl RestorationManager {
    pub(crate) fn load(config: RestorationConfig) -> Self {
        let mut diagnostics = RestorationDiagnostics::default();
        let mut snapshot = SnapshotDocument::empty(&config);
        match config.store.load() {
            Ok(Some(bytes)) => {
                diagnostics.restoration_loads = 1;
                if bytes.len() > config.snapshot_limit {
                    // Fail safe without destroying data: an oversized snapshot
                    // cannot be reasoned about in memory, so expose defaults
                    // and let the next debounced save report the size error.
                    diagnostics.restoration_load_failures = 1;
                } else {
                    diagnostics.snapshot_bytes = bytes.len();
                    diagnostics.peak_snapshot_bytes = bytes.len();
                    match decode_snapshot(&config, &bytes, &mut diagnostics) {
                        Some(decoded) => snapshot = decoded,
                        None => diagnostics.restoration_load_failures += 1,
                    }
                }
            }
            Ok(None) => diagnostics.restoration_loads = 1,
            Err(_) => {
                diagnostics.restoration_loads = 1;
                diagnostics.restoration_load_failures = 1;
            }
        }
        diagnostics.restoration_values = snapshot.state.len();
        let mut scope_counts = scope_counts_of(&snapshot.state);
        for scope in &snapshot.claimed_scopes {
            *scope_counts.entry(scope.clone()).or_default() += 1;
        }
        diagnostics.restoration_scopes = scope_counts.len();
        diagnostics.dirty_generation = snapshot.snapshot_generation;
        diagnostics.persisted_generation = snapshot.snapshot_generation;
        let migrated = diagnostics.restoration_migrations > 0;
        Self {
            inner: Rc::new(RestorationManagerInner {
                config,
                state: std::cell::RefCell::new(ManagerState {
                    snapshot,
                    scope_counts,
                    diagnostics,
                    dirty: false,
                    debounce_pending: false,
                    flush_after_frame: false,
                    save_in_flight: false,
                    consecutive_save_failures: 0,
                    retry_pending: false,
                    persist_migrated_snapshot: migrated,
                    active_scope_paths: HashSet::new(),
                    mounted_namespaces: BTreeMap::new(),
                    scope_debug_owners: BTreeMap::new(),
                    pending_scope_handoffs: BTreeMap::new(),
                    handoff_epoch: 0,
                }),
                scheduler: std::cell::RefCell::new(None),
                _lifetime: incular_core::memory::allocations::ObjectLifetime::new(
                    "services",
                    "RestorationManager",
                ),
            }),
        }
    }

    pub(crate) fn attach_scheduler(
        &self,
        scheduler: &Rc<std::cell::RefCell<tasks::TaskScheduler>>,
    ) {
        *self.inner.scheduler.borrow_mut() = Some(Rc::downgrade(scheduler));
        // A load-time migration produced a document the store does not yet
        // hold; persist it once so a write-less session does not re-run the
        // migration on every launch.
        if self.inner.state.borrow().persist_migrated_snapshot {
            self.inner.state.borrow_mut().persist_migrated_snapshot = false;
            self.mark_dirty();
        }
    }

    pub(crate) fn read(&self, path: &[RestorationKey]) -> Option<Value> {
        self.inner
            .state
            .borrow()
            .snapshot
            .state
            .get(&encode_path(path))
            .cloned()
    }

    pub(crate) fn write(&self, path: &[RestorationKey], value: Value) {
        let encoded = encode_path(path);
        let mut state = self.inner.state.borrow_mut();
        if state.snapshot.state.get(&encoded) == Some(&value) {
            return;
        }
        if !state.snapshot.state.contains_key(&encoded) {
            count_scope(&mut state.scope_counts, &encoded);
        }
        state.snapshot.state.insert(encoded, value);
        refresh_counts(&mut state);
        drop(state);
        self.mark_dirty();
    }

    pub(crate) fn take(&self, path: &[RestorationKey]) -> Option<Value> {
        let encoded = encode_path(path);
        let mut state = self.inner.state.borrow_mut();
        let removed = state.snapshot.state.remove(&encoded)?;
        uncount_scope(&mut state.scope_counts, &encoded);
        refresh_counts(&mut state);
        drop(state);
        self.mark_dirty();
        Some(removed)
    }

    pub(crate) fn remove_scope(&self, path: &[RestorationKey]) -> usize {
        self.remove_encoded_scope(&encode_path(path))
    }

    fn remove_encoded_scope(&self, prefix: &str) -> usize {
        let mut state = self.inner.state.borrow_mut();
        let (removed, changed) = remove_snapshot_scope(&mut state, prefix);
        if changed {
            refresh_counts(&mut state);
        }
        drop(state);
        if changed {
            self.mark_dirty();
        }
        removed
    }

    /// Drops what the last session left, if anything.
    pub(crate) fn forget_session(&self) {
        if !self.inner.state.borrow().snapshot.state.is_empty() {
            self.reset();
        }
    }

    pub(crate) fn reset(&self) {
        let mut state = self.inner.state.borrow_mut();
        state.handoff_epoch = state.handoff_epoch.wrapping_add(1);
        state.pending_scope_handoffs.clear();
        state.snapshot.state.clear();
        state.snapshot.claimed_scopes.clear();
        state.snapshot.windows.clear();
        state.scope_counts.clear();
        refresh_counts(&mut state);
        drop(state);
        self.mark_dirty();
    }

    pub(crate) fn replace_windows(&self, windows: Vec<RestoredWindow>) {
        let mut state = self.inner.state.borrow_mut();
        if state.snapshot.windows == windows {
            return;
        }
        state.snapshot.windows = windows;
        drop(state);
        self.mark_dirty();
    }

    #[must_use]
    pub(crate) fn windows(&self) -> Vec<RestoredWindow> {
        self.inner.state.borrow().snapshot.windows.clone()
    }

    #[must_use]
    pub(crate) fn diagnostics(&self) -> RestorationDiagnostics {
        self.inner.state.borrow().diagnostics.clone()
    }

    #[must_use]
    pub(crate) fn store_location(&self) -> Option<PathBuf> {
        self.inner.config.store.location()
    }

    pub(crate) fn note_restored_window(&self) {
        self.inner.state.borrow_mut().diagnostics.restored_windows += 1;
    }

    pub(crate) fn note_skipped_window(&self) {
        self.inner.state.borrow_mut().diagnostics.skipped_windows += 1;
    }

    pub(crate) fn note_navigation_restore(&self, restored_routes: u64, invalid_routes: u64) {
        let mut state = self.inner.state.borrow_mut();
        state.diagnostics.restored_routes += restored_routes;
        state.diagnostics.invalid_routes += invalid_routes;
    }

    pub(crate) fn record_restoration_outcome(&self, restored: u64, invalid: u64) {
        let mut state = self.inner.state.borrow_mut();
        state.diagnostics.restored_scroll_positions += restored;
        state.diagnostics.stale_or_invalid_values += invalid;
    }

    /// Removes one persisted auxiliary-window descriptor by stable id.
    /// Returns true when a descriptor was removed and persistence was marked
    /// dirty; unopened descriptors are otherwise left intact.
    pub(crate) fn remove_window_descriptor(&self, restoration_id: &str) -> bool {
        let mut state = self.inner.state.borrow_mut();
        let before = state.snapshot.windows.len();
        state
            .snapshot
            .windows
            .retain(|window| window.restoration_id != restoration_id);
        let removed = state.snapshot.windows.len() != before;
        drop(state);
        if removed {
            self.mark_dirty();
        }
        removed
    }

    pub(crate) fn scope(&self) -> RestorationScope {
        RestorationScope::root(Rc::new(self.clone()))
    }

    pub(crate) fn application_scope(&self) -> RestorationScope {
        self.scope()
            .child_unchecked(RestorationKey::new("application").expect("static key"))
    }

    /// Acquires a sibling scope identity for the duration of the returned
    /// lease. A second concurrently mounted scope at the same stable path is
    /// a programming error, never an auto-numbered persistence target.
    pub(crate) fn acquire_scope(&self, path: &[RestorationKey]) -> Result<ScopeLease, String> {
        let path = encode_path(path);
        let mut state = self.inner.state.borrow_mut();
        if state.pending_scope_handoffs.contains_key(&path)
            || !state.active_scope_paths.insert(path.clone())
        {
            return Err(format!("duplicate restoration sibling scope `{path}`"));
        }
        Ok(ScopeLease {
            manager: Rc::downgrade(&self.inner),
            path,
        })
    }

    fn remember_encoded_scope(&self, path: &str) {
        if path.is_empty() {
            return;
        }
        let mut state = self.inner.state.borrow_mut();
        if state.snapshot.claimed_scopes.contains(path) {
            return;
        }
        // A legacy snapshot can already imply this bucket from a value
        // or another bucket below it. Merely opening it is not a write.
        let prefix = format!("{path}/");
        let already_present = state.scope_counts.contains_key(path)
            || state
                .scope_counts
                .range(prefix.clone()..)
                .next()
                .is_some_and(|(scope, _)| scope.starts_with(&prefix));
        state.snapshot.claimed_scopes.insert(path.to_owned());
        *state.scope_counts.entry(path.to_owned()).or_default() += 1;
        refresh_counts(&mut state);
        drop(state);
        if !already_present {
            self.mark_dirty();
        }
    }

    fn mark_dirty(&self) {
        {
            let mut state = self.inner.state.borrow_mut();
            state.dirty = true;
            state.diagnostics.dirty_generation = state.diagnostics.dirty_generation.wrapping_add(1);
            state.snapshot.snapshot_generation = state.diagnostics.dirty_generation;
            state.diagnostics.save_requests += 1;
            state.retry_pending = false;
            if state.save_in_flight || state.debounce_pending {
                state.diagnostics.save_coalesced += 1;
                return;
            }
            state.debounce_pending = true;
        }
        self.schedule_debounce();
    }

    fn schedule_debounce(&self) {
        let Some(scheduler) = self
            .inner
            .scheduler
            .borrow()
            .as_ref()
            .and_then(Weak::upgrade)
        else {
            return;
        };
        let manager = self.clone();
        let debounce = self.inner.config.debounce;
        tasks::TaskScheduler::spawner(&scheduler).spawn_into(
            crate::executor::sleep(debounce),
            move |result, _runtime| {
                if result.is_ok() {
                    manager.start_save();
                }
            },
        );
    }

    pub(crate) fn defer_flush_until_frame(&self) {
        self.inner.state.borrow_mut().flush_after_frame = true;
    }

    pub(crate) fn finish_frame(&self) {
        let pending = self.inner.state.borrow().flush_after_frame;
        if pending {
            self.flush();
        }
    }

    pub(crate) fn flush(&self) {
        {
            let mut state = self.inner.state.borrow_mut();
            state.flush_after_frame = false;
            state.debounce_pending = false;
        }
        self.start_save();
    }

    #[must_use]
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn is_clean(&self) -> bool {
        let state = self.inner.state.borrow();
        !state.dirty && !state.save_in_flight && !state.debounce_pending
    }

    fn start_save(&self) {
        let (snapshot, generation) = {
            let mut state = self.inner.state.borrow_mut();
            if state.flush_after_frame {
                return;
            }
            state.debounce_pending = false;
            if !state.dirty || state.save_in_flight {
                return;
            }
            state.save_in_flight = true;
            state.diagnostics.saves_started += 1;
            (state.snapshot.clone(), state.diagnostics.dirty_generation)
        };
        let Some(scheduler) = self
            .inner
            .scheduler
            .borrow()
            .as_ref()
            .and_then(Weak::upgrade)
        else {
            self.finish_save(
                generation,
                Err(RestorationStoreError::new(
                    "runtime scheduler is unavailable",
                )),
                0,
            );
            return;
        };
        let store = self.inner.config.store.clone();
        let limit = self.inner.config.snapshot_limit;
        let manager = self.clone();
        tasks::TaskScheduler::spawner(&scheduler).spawn_blocking(
            move || {
                let bytes = serde_json::to_vec(&snapshot)
                    .map_err(|error| RestorationStoreError::new(error.to_string()))?;
                if bytes.len() > limit {
                    return Err(RestorationStoreError::new(format!(
                        "restoration snapshot is {} bytes, exceeding configured {limit}-byte limit",
                        bytes.len()
                    )));
                }
                store.save(&bytes)?;
                Ok(bytes.len())
            },
            move |result, _runtime| match result {
                Ok(Ok(bytes)) => manager.finish_save(generation, Ok(()), bytes),
                Ok(Err(error)) => manager.finish_save(generation, Err(error), 0),
                Err(_) => manager.finish_save(
                    generation,
                    Err(RestorationStoreError::new(
                        "restoration save task did not complete",
                    )),
                    0,
                ),
            },
        );
    }

    fn finish_save(
        &self,
        generation: u64,
        result: Result<(), RestorationStoreError>,
        bytes: usize,
    ) {
        let needs_latest;
        {
            let mut state = self.inner.state.borrow_mut();
            state.save_in_flight = false;
            match result {
                Ok(()) => {
                    state.diagnostics.saves_completed += 1;
                    state.diagnostics.last_save_error = None;
                    state.consecutive_save_failures = 0;
                    state.retry_pending = false;
                    state.diagnostics.snapshot_bytes = bytes;
                    state.diagnostics.peak_snapshot_bytes =
                        state.diagnostics.peak_snapshot_bytes.max(bytes);
                    state.diagnostics.persisted_generation = generation;
                    state.dirty = state.diagnostics.dirty_generation != generation;
                    needs_latest = state.dirty;
                }
                Err(error) => {
                    state.diagnostics.save_failures += 1;
                    state.diagnostics.last_save_error = Some(error.to_string());
                    state.dirty = true;
                    // Preserve the last known-good file and retry with bounded
                    // backoff. A tight retry loop would defeat coalescing and
                    // obscure crash-safety diagnostics, so a retry is scheduled
                    // only while the bounded budget remains.
                    state.consecutive_save_failures += 1;
                    needs_latest = state.consecutive_save_failures <= MAX_RESTORATION_SAVE_RETRIES;
                }
            }
        }
        if needs_latest {
            let retry = {
                let mut state = self.inner.state.borrow_mut();
                if !state.dirty || state.debounce_pending || state.save_in_flight {
                    return;
                }
                let failed = state.consecutive_save_failures > 0;
                state.retry_pending = failed;
                failed
            };
            if retry {
                self.schedule_retry();
            } else {
                self.schedule_after_in_flight();
            }
        }
    }

    fn schedule_retry(&self) {
        let attempt = self
            .inner
            .state
            .borrow()
            .consecutive_save_failures
            .clamp(1, MAX_RESTORATION_SAVE_RETRIES);
        let delay = RESTORATION_RETRY_BACKOFF * attempt;
        let Some(scheduler) = self
            .inner
            .scheduler
            .borrow()
            .as_ref()
            .and_then(Weak::upgrade)
        else {
            return;
        };
        let manager = self.clone();
        tasks::TaskScheduler::spawner(&scheduler).spawn_into(
            crate::executor::sleep(delay),
            move |result, _runtime| {
                if result.is_ok() {
                    let mut state = manager.inner.state.borrow_mut();
                    state.retry_pending = false;
                    if state.dirty && !state.save_in_flight && !state.debounce_pending {
                        drop(state);
                        manager.start_save();
                    }
                }
            },
        );
    }

    fn schedule_after_in_flight(&self) {
        let mut state = self.inner.state.borrow_mut();
        if state.debounce_pending || state.save_in_flight {
            return;
        }
        state.debounce_pending = true;
        state.diagnostics.save_coalesced += 1;
        drop(state);
        self.schedule_debounce();
    }

    pub(crate) fn debug_dump(&self) -> String {
        let state = self.inner.state.borrow();
        let diagnostics = &state.diagnostics;
        let mut lines = vec![format!(
            "Restoration generation={} persisted={} bytes={}",
            diagnostics.dirty_generation,
            diagnostics.persisted_generation,
            diagnostics.snapshot_bytes
        )];
        let mut scopes: BTreeMap<String, usize> = BTreeMap::new();
        for key in state.snapshot.state.keys() {
            count_scope(&mut scopes, key);
        }
        for (scope, values) in scopes {
            lines.push(format!("  {scope}/ ({values} values)"));
        }
        lines.join("\n")
    }
}

/// Guard for an implicitly mounted RootRestorationScope. Ordinary tree
/// teardown leaves saved state intact. Only a move can retire an unused
/// empty marker; existing values, other mounts and explicit claims win.
struct MountedNamespace {
    manager: Weak<RestorationManagerInner>,
    path: String,
    retire_empty: bool,
}

impl incular_core::RestorationNamespaceLease for MountedNamespace {
    fn retire_empty(mut self: Box<Self>) {
        self.retire_empty = true;
    }
}

impl Drop for MountedNamespace {
    fn drop(&mut self) {
        let Some(inner) = self.manager.upgrade() else {
            return;
        };
        let mut state = inner.state.borrow_mut();
        decrement_scope(&mut state.mounted_namespaces, &self.path);
        if !self.retire_empty
            || state.mounted_namespaces.contains_key(&self.path)
            || state.active_scope_paths.contains(&self.path)
            || state.pending_scope_handoffs.contains_key(&self.path)
            || state.scope_counts.get(&self.path) != Some(&1)
        {
            return;
        }
        let prefix = format!("{}/", self.path);
        if state
            .scope_counts
            .range(prefix.clone()..)
            .next()
            .is_some_and(|(scope, _)| scope.starts_with(&prefix))
            || !state.snapshot.claimed_scopes.remove(&self.path)
        {
            return;
        }
        decrement_scope(&mut state.scope_counts, &self.path);
        refresh_counts(&mut state);
        drop(state);
        RestorationManager { inner }.mark_dirty();
    }
}

/// Duplicate-sibling guard held by a mounted restoration scope.
pub(crate) struct ScopeLease {
    manager: Weak<RestorationManagerInner>,
    path: String,
}

impl Drop for ScopeLease {
    fn drop(&mut self) {
        if let Some(manager) = self.manager.upgrade() {
            let mut state = manager.state.borrow_mut();
            state.active_scope_paths.remove(&self.path);
            state.scope_debug_owners.remove(&self.path);
        }
    }
}

pub(crate) fn validate_application_id(application_id: &str) -> Result<(), RestorationStoreError> {
    let rejected = application_id.trim().is_empty()
        // Windows allows none of `:*?"<>|` in a file name. They are rejected
        // everywhere, so that the mistake shows on the developer's machine.
        || application_id.contains(['/', '\\', '\0', ':', '*', '?', '"', '<', '>', '|'])
        || application_id.chars().any(char::is_control)
        || application_id
            .split(['/', '\\'])
            .any(|segment| segment == "." || segment == "..");
    if rejected {
        return Err(RestorationStoreError::new(
            "an application id or name must be a stable filesystem-safe identifier",
        ));
    }
    Ok(())
}

fn decode_snapshot(
    config: &RestorationConfig,
    bytes: &[u8],
    diagnostics: &mut RestorationDiagnostics,
) -> Option<SnapshotDocument> {
    let mut value: Value = serde_json::from_slice(bytes).ok()?;
    let document = SnapshotDocument::deserialize(&value).ok()?;
    if document.framework_format_version != FRAMEWORK_RESTORATION_FORMAT_VERSION
        || document.application_id != config.application_id
    {
        return None;
    }
    if document.application_schema_version != config.application_schema_version {
        let migration = config.migration.as_ref()?;
        migration(document.application_schema_version, &mut value).ok()?;
        let mut migrated: SnapshotDocument = serde_json::from_value(value).ok()?;
        migrated.framework_format_version = FRAMEWORK_RESTORATION_FORMAT_VERSION;
        migrated.application_schema_version = config.application_schema_version;
        migrated.application_id = config.application_id.clone();
        diagnostics.restoration_migrations += 1;
        Some(migrated)
    } else {
        Some(document)
    }
}

fn encode_path(path: &[RestorationKey]) -> String {
    let mut out = String::new();
    for (index, segment) in path.iter().enumerate() {
        if index > 0 {
            out.push('/');
        }
        for ch in segment.as_str().chars() {
            match ch {
                '~' => out.push_str("~0"),
                '/' => out.push_str("~1"),
                _ => out.push(ch),
            }
        }
    }
    out
}

/// The scope a key belongs to: everything before its last `/`.
fn scope_of(key: &str) -> &str {
    key.rsplit_once('/')
        .map_or("application", |(scope, _)| scope)
}

fn scope_counts_of(values: &BTreeMap<String, Value>) -> BTreeMap<String, usize> {
    let mut counts = BTreeMap::new();
    for key in values.keys() {
        count_scope(&mut counts, key);
    }
    counts
}

fn remove_snapshot_scope(state: &mut ManagerState, prefix: &str) -> (usize, bool) {
    let descendants = format!("{prefix}/");
    let before = state.snapshot.state.len();
    let scope_counts = &mut state.scope_counts;
    state.snapshot.state.retain(|key, _| {
        // An exact path is a value owned by the parent that shares
        // the child's ID. Only values below the bucket belong to it.
        if key.starts_with(&descendants) {
            uncount_scope(scope_counts, key);
            false
        } else {
            true
        }
    });
    let removed = before - state.snapshot.state.len();
    let scopes_before = state.snapshot.claimed_scopes.len();
    state.snapshot.claimed_scopes.retain(|scope| {
        if scope == prefix || scope.starts_with(&descendants) {
            decrement_scope(scope_counts, scope);
            false
        } else {
            true
        }
    });
    (
        removed,
        removed > 0 || scopes_before != state.snapshot.claimed_scopes.len(),
    )
}

fn count_scope(counts: &mut BTreeMap<String, usize>, key: &str) {
    let scope = scope_of(key);
    if let Some(count) = counts.get_mut(scope) {
        *count += 1;
    } else {
        counts.insert(scope.to_owned(), 1);
    }
}

fn uncount_scope(counts: &mut BTreeMap<String, usize>, key: &str) {
    decrement_scope(counts, scope_of(key));
}

fn decrement_scope(counts: &mut BTreeMap<String, usize>, scope: &str) {
    if let Some(count) = counts.get_mut(scope) {
        *count -= 1;
        if *count == 0 {
            counts.remove(scope);
        }
    }
}

fn refresh_counts(state: &mut ManagerState) {
    state.diagnostics.restoration_values = state.snapshot.state.len();
    state.diagnostics.restoration_scopes = state.scope_counts.len();
}

/// Flutter's `RestorableInt`.
pub type RestorableInt = Restorable<i64>;
/// Flutter's `RestorableIntN`.
pub type RestorableIntN = Restorable<Option<i64>>;
/// Flutter's `RestorableDouble`.
pub type RestorableDouble = Restorable<f64>;
/// Flutter's `RestorableDoubleN`.
pub type RestorableDoubleN = Restorable<Option<f64>>;
/// Flutter's `RestorableBool`.
pub type RestorableBool = Restorable<bool>;
/// Flutter's `RestorableBoolN`.
pub type RestorableBoolN = Restorable<Option<bool>>;
/// Flutter's `RestorableString`.
pub type RestorableString = Restorable<String>;
/// Flutter's `RestorableStringN`.
pub type RestorableStringN = Restorable<Option<String>>;

/// A typed, opt-in persistent value built on the existing local [`Signal`]
/// primitive. Mutations through this wrapper update the snapshot; an ordinary
/// `Signal` stays non-persistent by default.
///
/// Any `Serialize + DeserializeOwned` type is restorable: the primitive
/// aliases above, other numeric types, and enums or structs that derive serde.
/// Use [`RestorableDateTime`] for microsecond dates with millisecond checkpoints,
/// [`RestorableTextEditingController`] for Flutter's text-only editor property
/// and [`Restorable::signal`] to observe ordinary value changes.
#[derive(Clone)]
pub struct Restorable<T> {
    signal: Signal<T>,
    registration: Rc<RestorableSlot>,
}

impl<T> Drop for Restorable<T> {
    fn drop(&mut self) {
        if Rc::strong_count(&self.registration) == 1
            && let Some(registration) = self.registration.binding.borrow().active()
        {
            registration.release_registry(&self.registration);
        }
    }
}

struct RestorableRegistration {
    key: RestorationKey,
    scope: Option<RestorationScope>,
    enabled: bool,
    registry: Option<Weak<properties::RegistryInner>>,
}

impl RestorableRegistration {
    fn release_registry(&self, slot: &Rc<RestorableSlot>) {
        if let Some(owner) = self.registry.as_ref().and_then(Weak::upgrade) {
            owner.release(&self.key, slot);
        }
    }
}

struct RestorableSlot {
    binding: RefCell<RestorableBinding>,
    listeners: std::cell::OnceCell<DependencySource>,
}

impl RestorableSlot {
    fn shared(binding: RestorableBinding) -> Rc<Self> {
        Rc::new(Self {
            binding: RefCell::new(binding),
            listeners: std::cell::OnceCell::new(),
        })
    }
}

enum RestorableBinding {
    Active(RestorableRegistration),
    Unregistered,
    Disposed,
}

impl RestorableBinding {
    fn active(&self) -> Option<&RestorableRegistration> {
        match self {
            Self::Active(registration) => Some(registration),
            _ => None,
        }
    }

    fn active_mut(&mut self) -> Option<&mut RestorableRegistration> {
        match self {
            Self::Active(registration) => Some(registration),
            _ => None,
        }
    }

    fn unregister(&mut self) -> Option<RestorableRegistration> {
        match std::mem::replace(self, Self::Unregistered) {
            Self::Active(registration) => Some(registration),
            inactive => {
                *self = inactive;
                None
            }
        }
    }
}

/// The persistence side of this property has already been disposed.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
#[error("restorable property was already disposed")]
pub struct RestorablePropertyDisposed;

/// Why a registration-checked property read could not use its value.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum RestorableValueAccessError {
    /// A local value exists, but the property has no live registration.
    #[error("the restorable value is not registered")]
    Unregistered,
    /// All aliases have lost the disposed property registration.
    #[error("the restorable property was disposed")]
    Disposed,
}

#[derive(Clone, Copy)]
enum RestorableScopeChange {
    Restore,
    SaveLive,
    FollowMove,
}

#[derive(PartialEq, Eq)]
enum RestorableScopeUpdate {
    Unchanged,
    Rebound,
    Restored,
}

/// A binding's dependency effects can run before a parent's restored value
/// changes which scope is actually inherited by the child. Do not commit
/// a descendant's provisional scope in that interval.
#[derive(Default)]
struct AmbientRestoreOrder {
    parent: RefCell<Option<Weak<Self>>>,
    changes: incular_core::reactivity::DependencySource,
    epoch: Cell<u64>,
    pending: RefCell<Option<AmbientRestoreCandidate>>,
    descendant_waiting: Cell<bool>,
}

struct AmbientRestoreCandidate {
    scope: Option<RestorationScope>,
    ancestors: Vec<(Weak<AmbientRestoreOrder>, u64)>,
}

impl AmbientRestoreOrder {
    fn capture(
        self: &Rc<Self>,
        context: &incular_widgets::BuildContext<'_>,
    ) -> AmbientRestoreCandidate {
        let mut parent = context.depend_on::<Rc<Self>>();
        self.parent.replace(parent.as_ref().map(Rc::downgrade));
        let mut ancestors = Vec::new();
        while let Some(ancestor) = parent {
            let weak = Rc::downgrade(&ancestor);
            if Rc::ptr_eq(self, &ancestor)
                || ancestors.iter().any(|(seen, _)| Weak::ptr_eq(seen, &weak))
            {
                break;
            }
            ancestor.changes.track();
            ancestors.push((weak, ancestor.epoch.get()));
            parent = ancestor.parent.borrow().as_ref().and_then(Weak::upgrade);
        }
        AmbientRestoreCandidate {
            scope: incular_widgets::current_restoration_scope(context),
            ancestors,
        }
    }

    fn finish(&self, changed: bool) {
        let wake_descendants = self.descendant_waiting.replace(false);
        if changed || wake_descendants {
            self.epoch.set(self.epoch.get().wrapping_add(1));
            self.changes.notify();
        }
    }
}

impl AmbientRestoreCandidate {
    fn is_current(&self) -> bool {
        self.ancestors.iter().all(|(ancestor, epoch)| {
            let Some(ancestor) = ancestor.upgrade() else {
                return false;
            };
            if ancestor.epoch.get() != *epoch {
                return false;
            }
            if ancestor.pending.borrow().is_some() {
                // A reordered callback may reach its child first. The parent
                // will wake it even if its stored value ultimately agrees.
                ancestor.descendant_waiting.set(true);
                return false;
            }
            true
        })
    }
}

impl<T> Restorable<T>
where
    T: Clone + PartialEq + Serialize + DeserializeOwned + 'static,
{
    /// Starts with a local value and no persistence scope. Use
    /// [`Self::rebind_scope`] when the enclosing route acquires a scope.
    #[must_use]
    pub fn detached(key: RestorationKey, default: T) -> Self {
        Self {
            signal: Signal::new_framework(default),
            registration: RestorableSlot::shared(RestorableBinding::Active(
                RestorableRegistration {
                    key,
                    scope: None,
                    enabled: true,
                    registry: None,
                },
            )),
        }
    }

    /// Reads `key` before returning the normal reactive signal wrapper.
    /// Missing or corrupt data leaves the value at `default`; malformed
    /// values also contribute to restoration diagnostics.
    #[must_use]
    pub fn from_scope(scope: RestorationScope, key: RestorationKey, default: T) -> Self {
        let initial = Self::read(&scope, &key).unwrap_or(default);
        Self::from_scoped_value(scope, key, initial)
    }

    fn from_scoped_value(scope: RestorationScope, key: RestorationKey, initial: T) -> Self {
        Self {
            signal: Signal::new_framework(initial),
            registration: RestorableSlot::shared(RestorableBinding::Active(
                RestorableRegistration {
                    key,
                    scope: Some(scope),
                    enabled: true,
                    registry: None,
                },
            )),
        }
    }

    /// Moves the live property to a new restoration scope. Saved data in
    /// the new scope takes precedence. If it has no valid value, an enabled
    /// property saves its current value instead. Passing None detaches the
    /// scope without erasing its previous checkpoint. Call from a mount or
    /// dependency effect, not during a pure widget build.
    pub fn rebind_scope(&self, next: Option<RestorationScope>) -> bool {
        self.change_scope(next, RestorableScopeChange::Restore) != RestorableScopeUpdate::Unchanged
    }

    /// Loads a checkpoint into this mounted property, even if its scope
    /// address did not change. A missing or malformed value restores the
    /// supplied default instead of transferring an unsaved live edit.
    /// A malformed entry is reported and left intact. Returns false for a
    /// released property or if the new scope would bypass its registry.
    /// Call outside pure widget builds.
    pub fn restore_checkpoint(&self, scope: RestorationScope, default: T) -> bool {
        let result: Result<_, std::convert::Infallible> =
            self.restore_checkpoint_with(scope, |key, scope| {
                Ok(match scope.get_json(key) {
                    None => (default, true),
                    Some(saved) => match serde_json::from_value(saved) {
                        Ok(value) => (value, false),
                        Err(_) => {
                            scope.note_restoration_outcome(0, 1);
                            (default, false)
                        }
                    },
                })
            });
        match result {
            Ok(restored) => restored,
            Err(never) => match never {},
        }
    }

    fn restore_checkpoint_with<E>(
        &self,
        scope: RestorationScope,
        load: impl FnOnce(&RestorationKey, &RestorationScope) -> Result<(T, bool), E>,
    ) -> Result<bool, E> {
        let can_restore = |binding: &RestorableRegistration| {
            binding.registry.is_none()
                || binding
                    .scope
                    .as_ref()
                    .is_some_and(|owner| owner.same_location(&scope))
        };
        let key = {
            let binding = self.registration.binding.borrow();
            let Some(binding) = binding.active().filter(|binding| can_restore(binding)) else {
                return Ok(false);
            };
            binding.key.clone()
        };
        let (value, missing) = load(&key, &scope)?;
        let (previous, enabled) = {
            let mut registration = self.registration.binding.borrow_mut();
            let Some(binding) = registration
                .active_mut()
                .filter(|binding| binding.key == key && can_restore(binding))
            else {
                return Ok(false);
            };
            (binding.scope.replace(scope.clone()), binding.enabled)
        };
        drop(previous);
        if missing
            && enabled
            && let Ok(default) = serde_json::to_value(&value)
        {
            scope.set_json(&key, default);
        }
        self.signal.set(value);
        Ok(true)
    }

    /// Attaches an already-initialized property to a new scope without
    /// restoring from it. The current live value takes precedence over a
    /// stale checkpoint at the destination; this is appropriate when a
    /// retained owner gains a restoration ID, not when loading saved state.
    /// Passing None detaches without deleting data owned by a scope lease.
    pub fn rebind_live_scope(&self, next: Option<RestorationScope>) -> bool {
        self.change_scope(next, RestorableScopeChange::SaveLive) != RestorableScopeUpdate::Unchanged
    }

    /// Retargets the binding after the owner has atomically moved its scope.
    /// The current local value is retained without reading or writing the
    /// checkpoint, which was already transferred by the scope owner.
    pub fn follow_relocated_scope(&self, next: RestorationScope) -> bool {
        self.change_scope(Some(next), RestorableScopeChange::FollowMove)
            != RestorableScopeUpdate::Unchanged
    }

    fn change_scope(
        &self,
        next: Option<RestorationScope>,
        mode: RestorableScopeChange,
    ) -> RestorableScopeUpdate {
        let (old, key, enabled) = {
            let mut registered = self.registration.binding.borrow_mut();
            let Some(registration) = registered.active_mut() else {
                return RestorableScopeUpdate::Unchanged;
            };
            if registration.registry.is_some() {
                return RestorableScopeUpdate::Unchanged;
            }
            let same = match (&registration.scope, &next) {
                (Some(current), Some(next)) => current.same_location(next),
                (None, None) => true,
                _ => false,
            };
            if same {
                return RestorableScopeUpdate::Unchanged;
            }
            let old = std::mem::replace(&mut registration.scope, next.clone());
            (old, registration.key.clone(), registration.enabled)
        };
        drop(old);
        if !matches!(mode, RestorableScopeChange::FollowMove)
            && let Some(scope) = next
        {
            if matches!(mode, RestorableScopeChange::Restore)
                && let Some(value) = Self::read(&scope, &key)
            {
                return if self.signal.set(value) {
                    RestorableScopeUpdate::Restored
                } else {
                    RestorableScopeUpdate::Rebound
                };
            } else if enabled && let Ok(value) = serde_json::to_value(self.signal.get_untracked()) {
                scope.set_json(&key, value);
            }
        }
        RestorableScopeUpdate::Rebound
    }

    /// Keeps this mounted value attached to the nearest restoration scope.
    ///
    /// Scope changes are applied outside pure builds. If restoring an
    /// ancestor changes its live state, descendants resolve their actual
    /// scope again before loading saved values.
    #[must_use]
    pub fn bind_to_ambient_scope(
        &self,
        child: impl Into<incular_widgets::Widget>,
    ) -> incular_widgets::Widget {
        let value = self.clone();
        let order = Rc::new(AmbientRestoreOrder::default());
        let child = incular_widgets::Widget::environment_scope(order.clone(), child.into());
        incular_widgets::DependencyEffect::new(child, move |context| {
            let candidate = order.capture(context);
            if order.pending.replace(Some(candidate)).is_none() {
                let owner = Rc::downgrade(&order);
                let value = value.clone();
                incular_animation::scheduler::add_post_frame_callback(move |_| {
                    let Some(owner) = owner.upgrade() else {
                        return;
                    };
                    let Some(candidate) = owner.pending.borrow_mut().take() else {
                        return;
                    };
                    let changed = candidate.is_current()
                        && value.change_scope(candidate.scope, RestorableScopeChange::Restore)
                            == RestorableScopeUpdate::Restored;
                    owner.finish(changed);
                });
            }
        })
        .into()
    }

    fn read(scope: &RestorationScope, key: &RestorationKey) -> Option<T> {
        let stored = scope.get_json(key)?;
        match serde_json::from_value(stored) {
            Ok(value) => Some(value),
            Err(_) => {
                scope.note_restoration_outcome(0, 1);
                None
            }
        }
    }

    #[must_use]
    pub fn get(&self) -> T {
        self.signal.get()
    }

    /// Reads the value only while the property has a live registration.
    ///
    /// The value remains reactive after a successful check. Registration
    /// itself is a lifecycle precondition, not a dependency subscription.
    /// Use [Self::get] for explicitly detached local state.
    pub fn get_registered(&self) -> Result<T, RestorableValueAccessError> {
        self.require_registered_value()?;
        Ok(self.get())
    }

    fn require_registered_value(&self) -> Result<(), RestorableValueAccessError> {
        match &*self.registration.binding.borrow() {
            RestorableBinding::Active(binding)
                if binding.registry.as_ref().map_or_else(
                    || binding.scope.is_some(),
                    |owner| owner.strong_count() != 0,
                ) =>
            {
                Ok(())
            }
            RestorableBinding::Disposed => Err(RestorableValueAccessError::Disposed),
            _ => Err(RestorableValueAccessError::Unregistered),
        }
    }

    /// Observes changed assignments synchronously after the new value is
    /// saved. Initialization, rebinding and checkpoint loads are silent.
    /// Dropping the token removes the listener; disposal also stops it.
    pub fn observe(&self, listener: impl Fn() + 'static) -> Subscription {
        let owner = Rc::downgrade(&self.registration);
        self.registration
            .listeners
            .get_or_init(DependencySource::default)
            .subscribe((), move || {
                if owner.upgrade().is_some_and(|owner| {
                    !matches!(*owner.binding.borrow(), RestorableBinding::Disposed)
                }) {
                    listener();
                }
            })
    }

    pub fn set(&self, value: T) -> bool {
        self.assign(value, || {})
    }

    /// Assigns a new value and calls a custom hook with the previous value
    /// before notifying observers. Equal values do not invoke the hook.
    pub fn set_with_previous(&self, value: T, on_change: impl FnOnce(T)) -> bool {
        let previous = self.signal.get_untracked();
        self.assign(value, || on_change(previous))
    }

    fn assign(&self, value: T, on_change: impl FnOnce()) -> bool {
        if !self.signal.set(value.clone()) {
            return false;
        }
        let destination = self
            .registration
            .binding
            .borrow()
            .active()
            .and_then(|registration| {
                if !registration.enabled {
                    return None;
                }
                Some((registration.scope.clone()?, registration.key.clone()))
            });
        if let Some((scope, key)) = destination
            && let Ok(value) = serde_json::to_value(value)
        {
            scope.set_json(&key, value);
        }
        on_change();
        if let Some(listeners) = self.registration.listeners.get() {
            listeners.notify();
        }
        true
    }

    pub fn update(&self, update: impl FnOnce(&mut T)) {
        let mut value = self.signal.get();
        update(&mut value);
        let _ = self.set(value);
    }

    /// Whether the live property currently permits persistence. This
    /// can be true while no restoration scope is attached.
    #[must_use]
    pub fn is_enabled(&self) -> bool {
        self.registration
            .binding
            .borrow()
            .active()
            .is_some_and(|entry| entry.enabled)
    }

    /// Enables or disables persistence without changing the local value.
    /// Disabling removes the stored entry; reenabling saves the current
    /// value, including edits made while disabled. Returns false if the
    /// setting did not change or the property was unregistered.
    pub fn set_enabled(&self, enabled: bool) -> bool {
        let destination = {
            let mut current = self.registration.binding.borrow_mut();
            let Some(registration) = current.active_mut() else {
                return false;
            };
            if registration.enabled == enabled {
                return false;
            }
            registration.enabled = enabled;
            registration
                .scope
                .clone()
                .map(|scope| (scope, registration.key.clone()))
        };
        if let Some((scope, key)) = destination {
            if !enabled {
                scope.remove(&key);
            } else if let Ok(value) = serde_json::to_value(self.get()) {
                scope.set_json(&key, value);
            }
        }
        true
    }

    /// Unregisters persistence for every clone and removes the stored
    /// entry once. Later edits still update the live signal locally.
    pub fn remove(&self) {
        let registration = self.registration.binding.borrow_mut().unregister();
        if let Some(registration) = registration {
            registration.release_registry(&self.registration);
            if let Some(scope) = registration.scope {
                scope.remove(&registration.key);
            }
        }
    }

    /// Releases this property's persistence binding without removing its
    /// saved value. All clones stop persisting; the underlying local signal
    /// still exists and can be read by a mounted control.
    ///
    /// # Errors
    /// Returns [`RestorablePropertyDisposed`] if this property (or any of
    /// its clones) was already disposed.
    pub fn dispose(&self) -> Result<(), RestorablePropertyDisposed> {
        let released = {
            let mut binding = self.registration.binding.borrow_mut();
            if matches!(*binding, RestorableBinding::Disposed) {
                return Err(RestorablePropertyDisposed);
            }
            std::mem::replace(&mut *binding, RestorableBinding::Disposed)
        };
        if let RestorableBinding::Active(registration) = &released {
            registration.release_registry(&self.registration);
        }
        drop(released);
        Ok(())
    }

    /// Exposes the reactive read primitive. Write through `Restorable::set`
    /// or `update` so persistence remains opt-in and observable.
    #[must_use]
    pub fn signal(&self) -> Signal<T> {
        self.signal.clone()
    }
}

impl RestorationBackend for RestorationManager {
    fn read_value(&self, path: &[RestorationKey]) -> Option<Value> {
        self.read(path)
    }

    fn write_value(&self, path: &[RestorationKey], value: Value) {
        self.write(path, value);
    }

    fn remove_value(&self, path: &[RestorationKey]) {
        let _ = self.take(path);
    }

    fn remember_scope(&self, path: &[RestorationKey]) {
        self.remember_encoded_scope(&encode_path(path));
    }

    fn mount_namespace(
        &self,
        path: &[RestorationKey],
    ) -> Option<Box<dyn incular_core::RestorationNamespaceLease>> {
        let path = encode_path(path);
        if path.is_empty() {
            return None;
        }
        self.remember_encoded_scope(&path);
        *self
            .inner
            .state
            .borrow_mut()
            .mounted_namespaces
            .entry(path.clone())
            .or_default() += 1;
        Some(Box::new(MountedNamespace {
            manager: Rc::downgrade(&self.inner),
            path,
            retire_empty: false,
        }))
    }

    fn remove_scope(&self, path: &[RestorationKey]) -> usize {
        RestorationManager::remove_scope(self, path)
    }

    fn take_value(&self, path: &[RestorationKey]) -> Option<Value> {
        self.take(path)
    }

    fn note_restoration_outcome(&self, restored: u64, invalid: u64) {
        self.record_restoration_outcome(restored, invalid);
    }
}
