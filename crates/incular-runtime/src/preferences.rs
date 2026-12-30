//! Settings that outlive the process: a [`Store`] loaded from the platform's
//! app storage, whose changes are written back in the background.

use std::{
    any::type_name,
    cell::RefCell,
    collections::BTreeMap,
    fmt,
    ops::Deref,
    rc::Rc,
    sync::{Arc, Mutex, MutexGuard, PoisonError, Weak},
};

use incular_widgets::{BuildContext, Widget};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;

use crate::{
    RestorationStore, RestorationStoreError, Store, StoreState,
    restoration::{preferences_store, validate_application_id},
};

mod json;
use json::{Fields, Serialized};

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
    /// Changes are not saved yet. The next change or flush tries again. The
    /// message names a field whose value cannot be written as JSON; the
    /// others are saved.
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
/// has its value from `T::default()`, and [`Preferences::last_error`] says why.
///
/// Storage is a JSON file in the app's data directory on Android, iOS,
/// Windows, Linux and macOS, and `localStorage` in browsers. It is not
/// encrypted, so keep passwords and tokens out of it.
///
/// Clones are cheap and share the settings. Changes made through a clone of a
/// single field's [`Signal`](crate::Signal) or of the store are saved too,
/// also after the last `Preferences` is gone: opened settings stay in memory
/// until the app ends.
pub struct Preferences<T: StoreState>(Rc<Inner<T>>);

struct Inner<T: StoreState> {
    store: Store<T>,
    writer: Arc<Writer>,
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
            Ok(saved) => json::restore(&saved),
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

        // `restore` has reported a type that is no struct with named fields.
        let defaults = Rc::new(Serialized::of(&T::default()).unwrap_or_default().values);
        let store = Store::new(state);
        let (saved, sources) = crate::reactive::collect_sources(|| Serialized::of(&store.get()));
        let saved = Rc::new(RefCell::new(saved.unwrap_or_default().values));
        let changes = sources
            .into_iter()
            .map(|source| {
                let (store, writer) = (store.clone(), writer.clone());
                let (saved, defaults) = (saved.clone(), defaults.clone());
                source.subscribe((), move || {
                    // Reads for saving are not reads of the effect that writes.
                    let (current, _) = crate::reactive::collect_sources(|| store.get());
                    match Serialized::of(&current) {
                        Ok(current) => {
                            let unsaved = current.problem();
                            let changes =
                                json::take_changes(&mut saved.borrow_mut(), current, &defaults);
                            writer.queue(changes, unsaved);
                        }
                        Err(error) => writer.queue(BTreeMap::new(), Some(error)),
                    }
                })
            })
            .collect::<Vec<_>>();
        // A signal can outlive every `Preferences`, and in browsers and on
        // Android `main` returns while the app runs. Saving must not end then.
        std::mem::forget(changes);
        Self(Rc::new(Inner { store, writer }))
    }
}

impl<T: StoreState> Preferences<T> {
    /// Makes the settings available to every builder in `child`, through
    /// [`Preferences::of`], and through [`Store::of`] for widgets that work
    /// with any store of `T`.
    #[must_use]
    pub fn provide(&self, child: impl Into<Widget>) -> Widget {
        let child = self.0.store.provide(child);
        incular_widgets::internal::shared_environment_scope(self.0.clone(), child)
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
    /// [`PreferencesError::Save`] if any could not be written. The others are.
    pub fn flush(&self) -> Result<(), PreferencesError> {
        self.0.writer.flush()
    }

    /// The latest problem with loading or saving, until every change is saved.
    /// It is also logged. This is for callbacks: a builder that reads it is
    /// not rebuilt when it changes.
    #[must_use]
    pub fn last_error(&self) -> Option<PreferencesError> {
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

fn read_fields(storage: &Arc<dyn RestorationStore>) -> Result<Fields, RestorationStoreError> {
    let Some(bytes) = storage.load()? else {
        return Ok(Fields::new());
    };
    serde_json::from_slice(&bytes).map_err(|error| RestorationStoreError::new(error.to_string()))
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
    /// `None` removes a field.
    changes: BTreeMap<String, Option<Value>>,
    /// The changed fields that cannot be written, and why.
    unsaved: Option<String>,
    /// Whether a save is on its way.
    scheduled: bool,
}

impl Writer {
    /// Saves `changes` soon. `unsaved` says which fields have a value that
    /// cannot be written now, and replaces what was said before.
    fn queue(self: &Arc<Self>, changes: BTreeMap<String, Option<Value>>, unsaved: Option<String>) {
        let mut pending = locked(&self.pending);
        if changes.is_empty() && pending.unsaved == unsaved {
            return;
        }
        pending.changes.extend(changes);
        pending.unsaved.clone_from(&unsaved);
        let scheduled = std::mem::replace(&mut pending.scheduled, true);
        drop(pending);
        if let Some(problem) = unsaved {
            self.report(PreferencesError::Save(problem));
        }
        if !scheduled {
            self.schedule();
        }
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
        let (mut changes, unsaved) = {
            let mut pending = locked(&self.pending);
            pending.scheduled = false;
            (
                std::mem::take(&mut pending.changes),
                pending.unsaved.clone(),
            )
        };
        let written = !changes.is_empty();
        if written && let Err(error) = self.write(&changes) {
            let mut pending = locked(&self.pending);
            // Changes made in the meantime are newer.
            changes.append(&mut pending.changes);
            pending.changes = changes;
            drop(pending);
            return Err(self.fail(error.to_string()));
        }
        if let Some(problem) = unsaved {
            return Err(self.fail(problem));
        }
        let mut latest = locked(&self.error);
        if written || matches!(*latest, Some(PreferencesError::Save(_))) {
            *latest = None;
        }
        Ok(())
    }

    /// Changes only the given fields of what is stored now. That keeps what
    /// another process, browser tab or version of the app saved.
    fn write(
        &self,
        changes: &BTreeMap<String, Option<Value>>,
    ) -> Result<(), RestorationStoreError> {
        let storage = self.storage.as_ref().map_err(Clone::clone)?;
        storage.exclusively(&mut || {
            let stored = storage.load()?;
            let mut fields = match stored.as_deref() {
                None => Fields::new(),
                Some(bytes) => match serde_json::from_slice(bytes) {
                    Ok(fields) => fields,
                    // Reported when loading. The values may still be of use
                    // to someone who opens the file.
                    Err(_) => {
                        storage.keep_damaged(bytes)?;
                        Fields::new()
                    }
                },
            };
            for (name, value) in changes {
                if let Some(value) = value {
                    fields.insert(name.clone(), value.clone());
                } else {
                    fields.remove(name);
                }
            }
            let bytes = serde_json::to_vec_pretty(&fields)
                .map_err(|error| RestorationStoreError::new(error.to_string()))?;
            if stored.as_ref() == Some(&bytes) {
                return Ok(());
            }
            storage.save(&bytes)
        })
    }

    fn fail(&self, problem: String) -> PreferencesError {
        let error = PreferencesError::Save(problem);
        self.report(error.clone());
        error
    }

    fn report(&self, error: PreferencesError) {
        let mut latest = locked(&self.error);
        if latest.as_ref() != Some(&error) {
            incular_core::console_error!("Incular error: {error}");
            *latest = Some(error);
        }
    }
}
