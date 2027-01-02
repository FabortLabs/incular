//! The data of queries, shared by everything below its provider.

use std::{
    any::{Any, TypeId},
    cell::RefCell,
    collections::HashMap,
    fmt,
    rc::{Rc, Weak},
};

use incular_core::{ConsumerId, time::SystemTime};
use incular_platform::{
    device::DeviceEvents,
    network::{self, Status},
};
use incular_widgets::{BuildContext, Widget};
use serde::Serialize;

use super::{
    Query, QueryHandle,
    entry::{AnyEntry, Entry},
    key_starts_with, key_text,
};
use crate::tasks::{RuntimeSpawner, TaskScope};

/// The loaded data of every [`Query`], one value per key.
///
/// Create one for the app and put it above everything with
/// [`QueryCache::provide`]. Builders reach it through [`Query::watch`].
/// Callbacks have no context: move a clone into them, or what
/// [`QueryCache::of`] returned in the builder.
///
/// Clones are cheap and share the data. Loads in progress end with the last
/// clone, handle and provider. The cache stays on the UI thread.
#[derive(Clone)]
pub struct QueryCache(Rc<CacheInner>);

/// Work that needs the task executor of the application.
type Job = Box<dyn FnOnce(&RuntimeSpawner, &TaskScope)>;

/// What a builder watched with `keep_previous` from one function, in order.
#[derive(Default)]
struct Turns {
    /// In the build before the latest.
    before: Vec<Turn>,
    /// In the latest build, which may still run.
    now: Vec<Turn>,
}

struct Turn {
    entry: Weak<dyn AnyEntry>,
    /// The data of an earlier key, while there is none for this one.
    stand_in: Option<Rc<dyn Any>>,
}

type EntriesByKey = HashMap<String, Rc<dyn AnyEntry>>;

#[derive(Default)]
pub(super) struct CacheInner {
    /// By the type of the entry, then by key.
    entries: RefCell<HashMap<TypeId, EntriesByKey>>,
    /// By builder and by the type of the loader.
    turns: RefCell<HashMap<(ConsumerId, TypeId), Turns>>,
    /// Known once a builder used the cache.
    executor: RefCell<Option<(RuntimeSpawner, TaskScope)>>,
    waiting: RefCell<Vec<Job>>,
}

thread_local! {
    static CACHES: RefCell<Vec<Weak<CacheInner>>> = const { RefCell::new(Vec::new()) };
}

/// Loads stale data on screen again, now that the user is back.
pub(crate) fn resume_all() {
    let caches = CACHES.with(|caches| {
        let mut caches = caches.borrow_mut();
        caches.retain(|cache| cache.strong_count() > 0);
        caches.clone()
    });
    for cache in caches.iter().filter_map(Weak::upgrade) {
        cache.resume();
    }
}

/// Waits until there is a network again after there was none. `None` where the
/// system does not tell.
async fn network_is_back(mut changes: DeviceEvents<Status>) -> Option<DeviceEvents<Status>> {
    let mut was_online = true;
    while let Ok(Some(status)) = changes.try_next().await {
        if status.online && !was_online {
            return Some(changes);
        }
        was_online = status.online;
    }
    None
}

impl QueryCache {
    pub(super) fn inner(&self) -> &CacheInner {
        &self.0
    }

    /// Creates an empty cache. Do this once, outside the builders that use it.
    #[must_use]
    pub fn new() -> Self {
        let cache = Rc::new(CacheInner::default());
        CACHES.with(|caches| caches.borrow_mut().push(Rc::downgrade(&cache)));
        Self(cache)
    }

    /// Makes the cache available to every builder in `child`. Another window
    /// needs its own call, with a clone.
    #[must_use]
    pub fn provide(&self, child: impl Into<Widget>) -> Widget {
        incular_widgets::internal::shared_environment_scope(self.0.clone(), child.into())
    }

    /// The nearest cache above this builder. This subscribes to no data.
    ///
    /// # Panics
    ///
    /// Panics if no ancestor provides one. Use [`QueryCache::maybe_of`] where
    /// it is optional.
    #[must_use]
    #[track_caller]
    pub fn of(context: &BuildContext<'_>) -> Self {
        Self::maybe_of(context).unwrap_or_else(|| {
            panic!(
                "no QueryCache above this builder: wrap an ancestor in \
                 `cache.provide(child)`, outside the navigator if several routes use it"
            )
        })
    }

    /// [`QueryCache::of`], or `None` if no ancestor provides a cache.
    #[must_use]
    pub fn maybe_of(context: &BuildContext<'_>) -> Option<Self> {
        let cache = Self(context.depend_on_shared::<CacheInner>()?);
        cache.0.bind();
        Some(cache)
    }

    /// The data of `query`, to load, read or change it from a callback or a
    /// test. This loads nothing by itself: builders use [`Query::watch`].
    ///
    /// Loads that the handle starts use the loader and settings of the builder
    /// that watches this key. Only if there is none do they use those of
    /// `query`.
    #[must_use]
    pub fn entry<T: PartialEq + 'static, E: Send + 'static>(
        &self,
        query: &Query<T, E>,
    ) -> QueryHandle<T, E> {
        let known = self.0.find::<T, E>(&query.key);
        if let Some(entry) = known.as_ref().filter(|entry| !entry.is_watched()) {
            entry.describe(query);
        }
        let entry = known.unwrap_or_else(|| {
            self.0.sweep();
            let entry = Rc::new(Entry::new(query.clone(), Rc::downgrade(&self.0)));
            self.0
                .entries
                .borrow_mut()
                .entry(TypeId::of::<Entry<T, E>>())
                .or_default()
                .insert(query.key.clone(), entry.clone());
            entry
        });
        QueryHandle::new(entry, self.clone())
    }

    /// Marks data as out of date, for example after changing it on the
    /// server. What builders watch loads again now, the rest when it is next
    /// watched. A load in progress starts over.
    ///
    /// `key` also stands for every longer key that starts with it: `"todos"`
    /// includes `("todos", 1)`.
    ///
    /// # Panics
    ///
    /// Panics if the key cannot be written as JSON, as [`Query::new`] does.
    #[track_caller]
    pub fn invalidate(&self, key: impl Serialize) {
        let prefix = key_text(&key);
        for entry in self.0.all() {
            if key_starts_with(entry.key(), &prefix) {
                entry.invalidate();
            }
        }
    }

    /// Forgets all data, for example when the user signs out. Loads in progress
    /// end. What is still watched in the next frame then loads from nothing,
    /// with the loaders of that build.
    pub fn clear(&self) {
        let turns = self.0.turns.take();
        drop(turns);
        for entry in self.0.all() {
            entry.reset();
        }
        self.0.remove(|entry| !entry.is_watched());
    }
}

impl CacheInner {
    fn all(&self) -> Vec<Rc<dyn AnyEntry>> {
        let entries = self.entries.borrow();
        entries
            .values()
            .flat_map(HashMap::values)
            .cloned()
            .collect()
    }

    /// Loads what is on screen again where it is stale or failed.
    fn resume(&self) {
        self.sweep();
        for entry in self.all() {
            entry.resume();
        }
    }

    /// Resumes each time the device is connected again.
    fn follow_network(
        self: Rc<Self>,
        spawner: &RuntimeSpawner,
        scope: &TaskScope,
        changes: DeviceEvents<Status>,
    ) {
        let (cache, again) = (Rc::downgrade(&self), spawner.clone());
        let _task = spawner.spawn_into_in(scope, network_is_back(changes), move |changes, _| {
            let (Some(cache), Ok(Some(changes))) = (cache.upgrade(), changes) else {
                return;
            };
            for entry in cache.all() {
                entry.forgive();
            }
            cache.resume();
            let executor = cache.executor.borrow().clone();
            if let Some((_, scope)) = executor {
                cache.follow_network(&again, &scope, changes);
            }
        });
    }

    fn find<T: PartialEq + 'static, E: Send + 'static>(
        &self,
        key: &str,
    ) -> Option<Rc<Entry<T, E>>> {
        let entries = self.entries.borrow();
        let entry = entries.get(&TypeId::of::<Entry<T, E>>())?.get(key)?;
        downcast(entry.clone())
    }

    /// Records that `consumer` turns to `entry`, and returns what to show there
    /// until it has data: what the last build showed in the same place.
    pub(super) fn stand_in<T: PartialEq + 'static, E: Send + 'static>(
        &self,
        entry: &Rc<Entry<T, E>>,
        origin: TypeId,
        consumer: ConsumerId,
    ) -> Option<Rc<T>> {
        let (before, outdated) = {
            let mut turns = self.turns.borrow_mut();
            let turns = turns.entry((consumer, origin)).or_default();
            let first = turns.now.first().and_then(|turn| turn.entry.upgrade());
            let outdated = if first.is_some_and(|first| first.is_watched_now()) {
                Vec::new()
            } else {
                std::mem::replace(&mut turns.before, std::mem::take(&mut turns.now))
            };
            let before = turns.before.get(turns.now.len());
            let before = before.map(|turn| (turn.entry.clone(), turn.stand_in.clone()));
            (before, outdated)
        };
        // Dropping data can run code that uses this cache.
        drop(outdated);
        let stand_in = before
            .filter(|_| !entry.is_settled())
            .and_then(|(before, stand_in)| {
                let before = before.upgrade()?;
                if !before.is_watched_by(consumer) {
                    return None;
                }
                let before = downcast::<Entry<T, E>>(before)?;
                let stand_in = stand_in.and_then(|data| data.downcast::<T>().ok());
                if Rc::ptr_eq(&before, entry) {
                    stand_in
                } else if before.is_watched_now() {
                    // It is on screen next to this one.
                    None
                } else {
                    before.shown().or(stand_in)
                }
            });
        let turn = Turn {
            entry: Rc::downgrade(entry) as Weak<dyn AnyEntry>,
            stand_in: stand_in.clone().map(|data| data as Rc<dyn Any>),
        };
        let mut turns = self.turns.borrow_mut();
        let turns = turns.entry((consumer, origin)).or_default();
        turns.now.push(turn);
        stand_in
    }

    /// Drops what nobody used for as long as its query keeps it.
    fn sweep(&self) {
        let now = SystemTime::now();
        self.remove(|entry| entry.is_expired(now));
        let outdated = {
            let mut turns = self.turns.borrow_mut();
            let gone = turns.extract_if(|(consumer, _), turns| {
                !turns.now.iter().any(|turn| {
                    let entry = turn.entry.upgrade();
                    entry.is_some_and(|entry| entry.is_watched_by(*consumer))
                })
            });
            gone.collect::<Vec<_>>()
        };
        drop(outdated);
    }

    /// Entries that a handle refers to stay, so there is one for each key.
    fn remove(&self, unwanted: impl Fn(&dyn AnyEntry) -> bool) {
        let mut removed = Vec::new();
        for entries in self.entries.borrow_mut().values_mut() {
            entries.retain(|_, entry| {
                let keep = !unwanted(&**entry) || Rc::strong_count(entry) > 1;
                if !keep {
                    removed.push(entry.clone());
                }
                keep
            });
        }
        // Dropping data can run code that uses this cache.
        drop(removed);
    }

    /// Runs `job` now, or as soon as a builder of a running application uses
    /// the cache.
    pub(super) fn run(&self, job: impl FnOnce(&RuntimeSpawner, &TaskScope) + 'static) {
        let executor = self.executor.borrow().clone();
        match executor.filter(|(spawner, _)| spawner.is_running()) {
            Some((spawner, scope)) => job(&spawner, &scope),
            None => self.waiting.borrow_mut().push(Box::new(job)),
        }
    }

    fn bind(self: &Rc<Self>) {
        let bound = self
            .executor
            .borrow()
            .as_ref()
            .map(|(spawner, _)| spawner.is_running());
        if bound == Some(true) {
            return;
        }
        let Some(spawner) = crate::reactive::current_spawner() else {
            return;
        };
        let scope = spawner.scope();
        let previous = self
            .executor
            .replace(Some((spawner.clone(), scope.clone())));
        drop(previous);
        if bound.is_some() {
            // The application that ran these loads and saves is gone.
            for entry in self.all() {
                entry.abandon();
            }
        }
        for job in self.waiting.take() {
            job(&spawner, &scope);
        }
        self.clone()
            .follow_network(&spawner, &scope, network::changes());
    }
}

fn downcast<T: 'static>(entry: Rc<dyn AnyEntry>) -> Option<Rc<T>> {
    let entry: Rc<dyn Any> = entry;
    entry.downcast().ok()
}

impl Default for QueryCache {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for QueryCache {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let count: usize = self.0.entries.borrow().values().map(HashMap::len).sum();
        write!(formatter, "QueryCache({count} entries)")
    }
}
