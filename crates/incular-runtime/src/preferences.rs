//! Settings that outlive the process: a [`Store`] loaded from the platform's
//! app storage, whose changes are written back in the background.

use std::{
    any::type_name,
    cell::RefCell,
    fmt,
    ops::Deref,
    rc::Rc,
    sync::{Arc, Mutex, MutexGuard, PoisonError, Weak},
};

use incular_core::reactivity::Subscription;
use incular_widgets::{BuildContext, Widget};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Map, Value};

use crate::{
    RestorationStore, RestorationStoreError, Store, StoreState,
    restoration::{preferences_store, validate_application_id},
};

/// How long changes wait for more before they are written, so that dragging a
/// slider does not write a file for every step.
#[cfg(not(target_arch = "wasm32"))]
const SAVE_DELAY: std::time::Duration = std::time::Duration::from_millis(250);

/// Why settings were not loaded or saved. The app keeps working with the
/// values it has.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum PreferencesError {
    /// The saved settings, or the fields the message names, could not be
    /// used. Their defaults apply.
    #[error("saved settings could not be loaded: {0}")]
    Load(String),
    /// Changes are not saved yet. The next change or flush tries again.
    #[error("settings could not be saved: {0}")]
    Save(String),
}

/// Settings that are saved when they change and are back on the next start.
///
/// This is a [`Store`] with storage: it dereferences to one, so
/// `settings.volume.get()` and `settings.volume.set(0.5)` read, rebuild and
/// save. There is no separate save call.
///
/// [`Preferences::open`] reads the saved values before it returns, so the
/// first frame already shows them. It never fails: whatever cannot be loaded
/// has its value from `T::default()`, and [`Preferences::error`] says why.
///
/// Storage is a JSON file in the app's data directory on Android, iOS,
/// Windows, Linux and macOS, and `localStorage` in browsers. It is not
/// encrypted, so keep passwords and tokens out of it.
///
/// Clones are cheap and share the settings.
pub struct Preferences<T: StoreState>(Rc<Inner<T>>);

struct Inner<T: StoreState> {
    store: Store<T>,
    writer: Arc<Writer>,
    _changes: Vec<Subscription>,
}

impl<T: StoreState> Drop for Inner<T> {
    fn drop(&mut self) {
        // A failure is reported by the writer.
        let _ = self.writer.flush();
    }
}

impl<T: StoreState + Default + Serialize + DeserializeOwned> Preferences<T> {
    /// Loads the settings of an application. Do this once, before
    /// `Application::new`.
    ///
    /// `application_id` names the storage and must stay the same between
    /// versions; use the `id` from `Incular.toml`.
    #[must_use]
    pub fn open(application_id: &str) -> Self {
        Self::load(preferences_store(application_id, None))
    }

    /// Like [`Preferences::open`], for an application that keeps several sets
    /// of settings, each a type of its own with its own `name`.
    #[must_use]
    pub fn open_named(application_id: &str, name: &str) -> Self {
        Self::load(
            validate_application_id(name)
                .and_then(|()| preferences_store(application_id, Some(name))),
        )
    }

    /// Loads the settings from a storage of your own. Tests can pass an
    /// [`InMemoryRestorationStore`](crate::InMemoryRestorationStore).
    #[must_use]
    pub fn with_storage(storage: Arc<dyn RestorationStore>) -> Self {
        Self::load(Ok(storage))
    }

    fn load(storage: Result<Arc<dyn RestorationStore>, RestorationStoreError>) -> Self {
        let (state, problem) = match storage.as_ref().map_err(Clone::clone).and_then(read_fields) {
            Ok(saved) => restore(saved),
            Err(error) => (T::default(), Some(error.to_string())),
        };
        let writer = Arc::new(Writer {
            storage,
            pending: Mutex::default(),
            error: Mutex::default(),
        });
        if let Some(problem) = problem {
            writer.report(PreferencesError::Load(problem));
        }
        locked(&WRITERS).push(Arc::downgrade(&writer));

        let store = Store::new(state);
        let (saved, sources) = crate::reactive::collect_sources(|| fields_of(&store.get()));
        // A type that is no map of fields is reported with its first change.
        let saved = Rc::new(RefCell::new(saved.unwrap_or_default()));
        let changes = sources
            .into_iter()
            .map(|source| {
                let (store, saved, writer) = (store.clone(), saved.clone(), writer.clone());
                source.subscribe((), move || {
                    // Reads for saving are not reads of the effect that writes.
                    let (current, _) = crate::reactive::collect_sources(|| store.get());
                    match fields_of(&current) {
                        Ok(current) => {
                            let previous = saved.replace(current.clone());
                            writer.queue(changed_fields(previous, current));
                        }
                        Err(error) => writer.report(PreferencesError::Save(error)),
                    }
                })
            })
            .collect();
        Self(Rc::new(Inner {
            store,
            writer,
            _changes: changes,
        }))
    }
}

impl<T: StoreState> Preferences<T> {
    /// Makes the settings available to every builder in `child`, through
    /// [`Preferences::of`].
    #[must_use]
    pub fn provide(&self, child: impl Into<Widget>) -> Widget {
        incular_widgets::internal::shared_environment_scope(self.0.clone(), child.into())
    }

    /// The nearest settings of type `T` above this builder. Only the fields
    /// that the builder reads rebuild it.
    ///
    /// # Panics
    ///
    /// Panics if no ancestor provides them. Use [`Preferences::maybe_of`]
    /// where they are optional.
    #[must_use]
    #[track_caller]
    pub fn of(context: &BuildContext<'_>) -> Self {
        Self::maybe_of(context).unwrap_or_else(|| {
            let state = type_name::<T>();
            panic!(
                "no Preferences<{state}> above this builder: wrap an ancestor in \
                 `preferences.provide(child)`, outside the navigator if several routes use it"
            )
        })
    }

    /// [`Preferences::of`], or `None` if no ancestor provides them.
    #[must_use]
    pub fn maybe_of(context: &BuildContext<'_>) -> Option<Self> {
        context.depend_on_shared::<Inner<T>>().map(Self)
    }

    /// Writes unsaved changes now, on this thread. Changes save themselves
    /// soon after they are made, when the app goes to the background and when
    /// it closes, so this is for code that ends the process itself, or that
    /// must know the result.
    ///
    /// # Errors
    ///
    /// [`PreferencesError::Save`] if they could not be written.
    pub fn flush(&self) -> Result<(), PreferencesError> {
        self.0.writer.flush()
    }

    /// The latest problem with loading or saving, until a save succeeds. It
    /// is also logged. Reading it does not subscribe the running build.
    #[must_use]
    pub fn error(&self) -> Option<PreferencesError> {
        locked(&self.0.writer.error).clone()
    }
}

impl<T: StoreState> Clone for Preferences<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T: StoreState> Deref for Preferences<T> {
    type Target = Store<T>;

    fn deref(&self) -> &Self::Target {
        &self.0.store
    }
}

impl<T: StoreState> fmt::Debug for Preferences<T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "Preferences<{}>", type_name::<T>())
    }
}

type Fields = Map<String, Value>;

fn fields_of(state: &impl Serialize) -> Result<Fields, String> {
    match serde_json::to_value(state) {
        Ok(Value::Object(fields)) => Ok(fields),
        Ok(_) => Err("the settings type must serialize as a struct with named fields".into()),
        Err(error) => Err(error.to_string()),
    }
}

/// The fields to write, `None` for those that are no longer serialized.
fn changed_fields(previous: Fields, current: Fields) -> Vec<(String, Option<Value>)> {
    let removed = previous
        .keys()
        .filter(|name| !current.contains_key(*name))
        .map(|name| (name.clone(), None))
        .collect::<Vec<_>>();
    current
        .into_iter()
        .filter(|(name, value)| previous.get(name) != Some(value))
        .map(|(name, value)| (name, Some(value)))
        .chain(removed)
        .collect()
}

fn read_fields(storage: &Arc<dyn RestorationStore>) -> Result<Fields, RestorationStoreError> {
    let Some(bytes) = storage.load()? else {
        return Ok(Fields::new());
    };
    serde_json::from_slice(&bytes).map_err(|error| RestorationStoreError::new(error.to_string()))
}

/// The saved fields over the defaults, so a field added in this version has
/// its default. A field whose saved value no longer fits keeps its default
/// too, and the message names it.
fn restore<T: Default + Serialize + DeserializeOwned>(saved: Fields) -> (T, Option<String>) {
    fn parse<T: DeserializeOwned>(fields: &Fields) -> Option<T> {
        serde_json::from_value(Value::Object(fields.clone())).ok()
    }

    if saved.is_empty() {
        return (T::default(), None);
    }
    let defaults = match fields_of(&T::default()) {
        Ok(defaults) => defaults,
        Err(error) => return (T::default(), Some(error)),
    };
    let mut fields = defaults.clone();
    fields.extend(saved.clone());
    if let Some(state) = parse(&fields) {
        return (state, None);
    }

    let mut fields = defaults.clone();
    let mut rejected = Vec::new();
    for (name, value) in &saved {
        let previous = fields.insert(name.clone(), value.clone());
        if parse::<T>(&fields).is_some() {
            continue;
        }
        fields.remove(name);
        if let Some(previous) = previous {
            fields.insert(name.clone(), previous);
            rejected.push(format!("`{name}`"));
            continue;
        }
        // The old name of a renamed field (`#[serde(alias)]`) clashes with
        // the default under the new one. Anything else is a field that
        // another version of the app saved.
        let renamed = defaults
            .keys()
            .filter(|new| !saved.contains_key(*new) && fields.contains_key(*new))
            .find_map(|new| {
                let mut fields = fields.clone();
                fields.remove(new);
                fields.insert(name.clone(), value.clone());
                parse::<T>(&fields).map(|_| fields)
            });
        if let Some(renamed) = renamed {
            fields = renamed;
        }
    }
    let problem =
        (!rejected.is_empty()).then(|| format!("no valid value for {}", rejected.join(", ")));
    (parse(&fields).unwrap_or_default(), problem)
}

/// Every open set of settings, for [`flush_all`].
static WRITERS: Mutex<Vec<Weak<Writer>>> = Mutex::new(Vec::new());

/// Held from reading the stored fields to writing them back, as two sets of
/// settings may share a storage.
static STORAGE: Mutex<()> = Mutex::new(());

/// The state behind these locks stays valid if a holder panics.
fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Saves what is still waiting, before the system may end the process.
pub(crate) fn flush_all() {
    let writers = {
        let mut writers = locked(&WRITERS);
        writers.retain(|writer| writer.strong_count() > 0);
        writers.clone()
    };
    for writer in writers.iter().filter_map(Weak::upgrade) {
        let _ = writer.flush();
    }
}

struct Writer {
    storage: Result<Arc<dyn RestorationStore>, RestorationStoreError>,
    pending: Mutex<Pending>,
    error: Mutex<Option<PreferencesError>>,
}

#[derive(Default)]
struct Pending {
    fields: Map<String, Value>,
    removed: Vec<String>,
    /// Whether a save is on its way.
    scheduled: bool,
}

impl Pending {
    fn is_empty(&self) -> bool {
        self.fields.is_empty() && self.removed.is_empty()
    }

    fn set(&mut self, name: String, value: Option<Value>) {
        self.removed.retain(|removed| *removed != name);
        if let Some(value) = value {
            self.fields.insert(name, value);
        } else {
            self.fields.remove(&name);
            self.removed.push(name);
        }
    }
}

impl Writer {
    fn queue(self: &Arc<Self>, changes: Vec<(String, Option<Value>)>) {
        if changes.is_empty() {
            return;
        }
        let mut pending = locked(&self.pending);
        for (name, value) in changes {
            pending.set(name, value);
        }
        if std::mem::replace(&mut pending.scheduled, true) {
            return;
        }
        drop(pending);
        self.schedule();
    }

    /// A thread for each burst of changes: an idle app keeps none, and this
    /// works before the application runs. If none can be started, the changes
    /// wait for the next flush.
    #[cfg(not(target_arch = "wasm32"))]
    fn schedule(self: &Arc<Self>) {
        let writer = self.clone();
        let started = std::thread::Builder::new()
            .name("incular-preferences".into())
            .spawn(move || {
                std::thread::sleep(SAVE_DELAY);
                let _ = writer.flush();
            });
        if started.is_err() {
            locked(&self.pending).scheduled = false;
        }
    }

    /// `localStorage` is quick, and a closing page runs no later turn, so
    /// changes are written as soon as the current code returns.
    #[cfg(target_arch = "wasm32")]
    fn schedule(self: &Arc<Self>) {
        let writer = self.clone();
        wasm_bindgen_futures::spawn_local(async move {
            let _ = writer.flush();
        });
    }

    fn flush(&self) -> Result<(), PreferencesError> {
        // Also waits for a save that another thread has started.
        let _storage = locked(&STORAGE);
        let mut changes = std::mem::take(&mut *locked(&self.pending));
        if changes.is_empty() {
            return Ok(());
        }
        match self.write(&changes) {
            Ok(()) => {
                *locked(&self.error) = None;
                Ok(())
            }
            Err(error) => {
                // Changes made in the meantime are newer.
                let mut pending = locked(&self.pending);
                let newer = std::mem::take(&mut *pending);
                changes.scheduled = newer.scheduled;
                for name in newer.removed {
                    changes.set(name, None);
                }
                for (name, value) in newer.fields {
                    changes.set(name, Some(value));
                }
                *pending = changes;
                drop(pending);
                let error = PreferencesError::Save(error.to_string());
                self.report(error.clone());
                Err(error)
            }
        }
    }

    /// Changes only the given fields of what is stored now. That keeps what
    /// another process, browser tab or version of the app saved.
    fn write(&self, changes: &Pending) -> Result<(), RestorationStoreError> {
        let storage = self.storage.as_ref().map_err(Clone::clone)?;
        let stored = storage.load()?;
        // What is not JSON was reported when loading, and is replaced.
        let mut fields: Fields = stored
            .as_deref()
            .and_then(|bytes| serde_json::from_slice(bytes).ok())
            .unwrap_or_default();
        for name in &changes.removed {
            fields.remove(name);
        }
        fields.extend(changes.fields.clone());
        let bytes = serde_json::to_vec_pretty(&fields)
            .map_err(|error| RestorationStoreError::new(error.to_string()))?;
        if stored.as_ref() == Some(&bytes) {
            return Ok(());
        }
        storage.save(&bytes)
    }

    fn report(&self, error: PreferencesError) {
        let mut latest = locked(&self.error);
        if latest.as_ref() != Some(&error) {
            incular_core::console_error!("Incular error: {error}");
            *latest = Some(error);
        }
    }
}
