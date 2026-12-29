//! The value of one key: loading, retrying and changing it.

use std::{
    any::{Any, type_name},
    cell::{Cell, RefCell},
    fmt,
    future::Future,
    rc::{Rc, Weak},
};

use incular_core::{ConsumerId, reactivity::DependencySource, time::SystemTime};

use super::{LoadFuture, Merge, Query, QueryCache, QueryError, QueryState, cache::CacheInner};
use crate::tasks::{MaybeSend, TaskFailure, TaskHandle};

/// What the cache asks of entries of every type.
pub(super) trait AnyEntry: Any {
    fn key(&self) -> &str;
    fn is_watched(&self) -> bool;
    /// Whether nobody used the data for as long as it is to be kept. Time
    /// counts from the first call that finds it unused.
    fn is_expired(&self, now: SystemTime) -> bool;
    fn invalidate(self: Rc<Self>);
    fn resume(self: Rc<Self>);
    fn reset(self: Rc<Self>);
    /// Gives up a load that will never report back.
    fn abandon(&self);
}

type Edit<T> = Rc<dyn Fn(&T) -> T>;

pub(super) struct Entry<T, E> {
    cache: Weak<CacheInner>,
    key: String,
    /// From the latest builder, whose loader may have captured newer values.
    query: RefCell<Query<T, E>>,
    data: RefCell<Data<T, E>>,
    fetching: Cell<bool>,
    /// Tells the current load from ones that were replaced.
    generation: Cell<u64>,
    task: RefCell<Option<TaskHandle>>,
    /// Load again even if the data is not old.
    invalid: Cell<bool>,
    /// The end of the last load. Wall-clock time, as the monotonic clock
    /// stands still on some systems while the device sleeps.
    settled_at: Cell<Option<SystemTime>>,
    unused_since: Cell<Option<SystemTime>>,
    /// Notifies readers of [`QueryHandle::state`].
    state_changed: DependencySource,
    /// Notifies readers of the error and of whether the query loads.
    activity_changed: DependencySource,
    /// Never notifies. Its subscribers are the builders that watch.
    watchers: DependencySource,
}

struct Data<T, E> {
    /// What the server sent last.
    loaded: Option<Rc<T>>,
    /// Changes that are still being saved, oldest first.
    edits: Vec<(u64, Edit<T>)>,
    /// `loaded` with the edits.
    shown: Option<Rc<T>>,
    /// The data of another key, shown until there is some for this one.
    previous: Option<Rc<T>>,
    error: Option<QueryError<E>>,
}

impl<T, E> Clone for Data<T, E> {
    fn clone(&self) -> Self {
        Self {
            loaded: self.loaded.clone(),
            edits: self.edits.clone(),
            shown: self.shown.clone(),
            previous: self.previous.clone(),
            error: self.error.clone(),
        }
    }
}

fn same<T: ?Sized>(left: Option<&Rc<T>>, right: Option<&Rc<T>>) -> bool {
    match (left, right) {
        (Some(left), Some(right)) => Rc::ptr_eq(left, right),
        (None, None) => true,
        _ => false,
    }
}

/// Tells readers about a change. Watching can start a load, and builders must
/// not invalidate others while they run, so those hear of it in the next frame.
fn announce(source: &DependencySource) {
    if source.subscriber_count() == 0 {
        return;
    }
    if crate::reactive::is_building() {
        let source = source.clone();
        crate::environment::defer_invalidation(move || source.notify());
    } else {
        source.notify();
    }
}

impl<T: PartialEq + 'static, E: Send + 'static> Entry<T, E> {
    pub(super) fn new(query: Query<T, E>, cache: Weak<CacheInner>) -> Self {
        Self {
            cache,
            key: query.key.clone(),
            query: RefCell::new(query),
            data: RefCell::new(Data {
                loaded: None,
                edits: Vec::new(),
                shown: None,
                previous: None,
                error: None,
            }),
            fetching: Cell::new(false),
            generation: Cell::new(0),
            task: RefCell::default(),
            invalid: Cell::new(false),
            settled_at: Cell::new(None),
            unused_since: Cell::new(None),
            state_changed: DependencySource::default(),
            activity_changed: DependencySource::default(),
            watchers: DependencySource::default(),
        }
    }

    pub(super) fn is_like(&self, other: &Self) -> bool {
        self.query.borrow().origin == other.query.borrow().origin
    }

    pub(super) fn is_watched_by(&self, consumer: ConsumerId) -> bool {
        self.watchers.subscribers().contains(&consumer)
    }

    pub(super) fn visible(&self) -> Option<Rc<T>> {
        let data = self.data.borrow();
        data.shown.clone().or_else(|| data.previous.clone())
    }

    fn is_missing(&self) -> bool {
        let data = self.data.borrow();
        data.loaded.is_none() && data.error.is_none()
    }

    fn is_stale(&self) -> bool {
        let stale_after = self.query.borrow().policy.stale_after;
        self.settled_at.get().is_none_or(|settled| {
            // A clock that was set back says nothing about the age.
            settled.elapsed().map_or(true, |age| age >= stale_after)
        })
    }

    /// Changes the data and tells those who see a difference. Compares,
    /// edits and drops values only while nothing is borrowed.
    fn change(&self, change: impl FnOnce(&mut Data<T, E>)) {
        let before = self.data.borrow().clone();
        let mut after = before.clone();
        change(&mut after);
        after.shown = after.loaded.clone().map(|loaded| {
            let edits = after.edits.iter();
            edits.fold(loaded, |value, (_, edit)| Rc::new(edit(&value)))
        });
        if let (Some(old), Some(new)) = (&before.shown, &after.shown)
            && (Rc::ptr_eq(old, new) || old == new)
        {
            after.shown = Some(old.clone());
            if after.edits.is_empty() {
                after.loaded = Some(old.clone());
            }
        }
        let same_error = match (&before.error, &after.error) {
            (None, None) => true,
            (Some(QueryError::Failed(old)), Some(QueryError::Failed(new))) => Rc::ptr_eq(old, new),
            (Some(QueryError::Panicked), Some(QueryError::Panicked)) => true,
            _ => false,
        };
        let same_state = same(before.shown.as_ref(), after.shown.as_ref())
            && (after.shown.is_some()
                || (same_error && same(before.previous.as_ref(), after.previous.as_ref())));
        let replaced = self.data.replace(after);
        drop(replaced);
        if !same_state {
            announce(&self.state_changed);
        }
        if !same_error {
            announce(&self.activity_changed);
        }
    }

    fn set_fetching(&self, fetching: bool) {
        if self.fetching.replace(fetching) != fetching {
            announce(&self.activity_changed);
        }
    }

    fn next_generation(&self) -> u64 {
        self.generation.set(self.generation.get() + 1);
        self.generation.get()
    }

    fn cancel(&self) {
        self.next_generation();
        if let Some(task) = self.task.take() {
            task.cancel();
        }
        self.set_fetching(false);
    }

    /// Loads all the data, in place of a load in progress.
    fn fetch(self: &Rc<Self>, attempt: u32) {
        if !self.data.borrow().edits.is_empty() {
            // The server may not have the changes yet. The last one to be
            // saved starts the load.
            self.invalid.set(true);
            return;
        }
        let load = self.query.borrow().load.clone();
        let loaded = self.data.borrow().loaded.clone();
        // What the loader reads does not concern the builder that watches.
        let (future, _) = crate::reactive::collect_sources(|| load(loaded.as_deref()));
        self.invalid.set(false);
        if loaded.is_none() {
            self.change(|data| data.error = None);
        }
        self.start(future, attempt, Self::fetch);
    }

    fn fetch_more(self: &Rc<Self>, attempt: u32) {
        let more = self.query.borrow().more.clone();
        let loaded = self.data.borrow().loaded.clone();
        let future = more.zip(loaded).and_then(|(more, loaded)| {
            let (future, _) = crate::reactive::collect_sources(|| more(&loaded));
            future
        });
        match future {
            Some(future) => self.start(future, attempt, Self::fetch_more),
            None => self.set_fetching(false),
        }
    }

    fn start(self: &Rc<Self>, future: LoadFuture<T, E>, attempt: u32, retry: fn(&Rc<Self>, u32)) {
        self.spawn(future, move |entry, result| {
            entry.settle(result, attempt, retry);
        });
    }

    /// Runs `future` in place of the current load and hands its result to
    /// `complete`, unless something replaces it in turn.
    fn spawn<O: Send + 'static>(
        self: &Rc<Self>,
        future: impl Future<Output = O> + MaybeSend + 'static,
        complete: impl FnOnce(&Rc<Self>, Result<O, TaskFailure>) + 'static,
    ) {
        let Some(cache) = self.cache.upgrade() else {
            return;
        };
        let generation = self.next_generation();
        if let Some(task) = self.task.take() {
            task.cancel();
        }
        self.set_fetching(true);
        let entry = Rc::downgrade(self);
        cache.run(move |spawner, scope| {
            let current = move || {
                let entry = entry.upgrade()?;
                (entry.generation.get() == generation).then_some(entry)
            };
            let Some(entry) = current() else {
                return;
            };
            let task = spawner.spawn_into_in(scope, future, move |result, _| {
                if let Some(entry) = current() {
                    entry.task.take();
                    complete(&entry, result);
                }
            });
            entry.task.replace(Some(task));
        });
    }

    fn settle(
        self: &Rc<Self>,
        result: Result<Result<Merge<T>, E>, TaskFailure>,
        attempt: u32,
        retry: fn(&Rc<Self>, u32),
    ) {
        let error = match result {
            Ok(Ok(merge)) => {
                let loaded = self.data.borrow().loaded.clone();
                let loaded = Rc::new(merge(loaded.as_deref()));
                self.finish(loaded);
                return;
            }
            Ok(Err(error)) => {
                let policy = self.query.borrow().policy.clone();
                if let Some(delay) = policy.retry(attempt, &error) {
                    self.spawn(crate::sleep(delay), move |entry, _| {
                        retry(entry, attempt + 1)
                    });
                    return;
                }
                QueryError::Failed(Rc::new(error))
            }
            Err(TaskFailure::Panicked) => QueryError::Panicked,
            Err(TaskFailure::Cancelled | TaskFailure::RuntimeStopped) => {
                self.abandon();
                return;
            }
        };
        self.settled_at.set(Some(SystemTime::now()));
        self.set_fetching(false);
        self.change(|data| {
            data.previous = None;
            data.error = Some(error);
        });
    }

    fn finish(&self, loaded: Rc<T>) {
        self.settled_at.set(Some(SystemTime::now()));
        self.set_fetching(false);
        self.change(|data| {
            data.loaded = Some(loaded);
            data.previous = None;
            data.error = None;
        });
    }

    /// Ends the edit `id`, which the server has now accepted or refused.
    fn saved(self: Rc<Self>, id: u64, accepted: bool) {
        self.change(|data| {
            let Some(index) = data.edits.iter().position(|(edit, _)| *edit == id) else {
                return;
            };
            let (_, edit) = data.edits.remove(index);
            if accepted {
                data.loaded = data.loaded.as_ref().map(|loaded| Rc::new(edit(loaded)));
            }
        });
        if self.data.borrow().edits.is_empty() {
            self.invalidate();
        }
    }
}

impl<T: PartialEq + 'static, E: Send + 'static> AnyEntry for Entry<T, E> {
    fn key(&self) -> &str {
        &self.key
    }

    fn is_watched(&self) -> bool {
        self.watchers.subscriber_count() > 0
    }

    fn is_expired(&self, now: SystemTime) -> bool {
        if self.is_watched() || self.fetching.get() || !self.data.borrow().edits.is_empty() {
            self.unused_since.set(None);
            return false;
        }
        let unused_for = self
            .unused_since
            .get()
            .and_then(|since| now.duration_since(since).ok());
        let Some(unused_for) = unused_for else {
            self.unused_since.set(Some(now));
            return false;
        };
        unused_for >= self.query.borrow().policy.keep_for
    }

    fn invalidate(self: Rc<Self>) {
        if self.is_watched() {
            self.fetch(0);
        } else {
            self.cancel();
            self.invalid.set(true);
        }
    }

    fn resume(self: Rc<Self>) {
        if self.is_watched() && !self.fetching.get() && self.is_stale() {
            self.fetch(0);
        }
    }

    fn reset(self: Rc<Self>) {
        self.cancel();
        self.invalid.set(false);
        self.settled_at.set(None);
        self.change(|data| {
            *data = Data {
                loaded: None,
                edits: Vec::new(),
                shown: None,
                previous: None,
                error: None,
            };
        });
        if self.is_watched() {
            self.fetch(0);
        }
    }

    fn abandon(&self) {
        if self.fetching.get() {
            self.cancel();
            self.invalid.set(true);
        }
    }
}

/// The data of one query, from [`Query::watch`] or [`QueryCache::entry`].
///
/// Clones are cheap and share the data; capture one in a callback to load or
/// change it. Each reading method subscribes the running build only to what it
/// returns.
pub struct QueryHandle<T, E> {
    entry: Rc<Entry<T, E>>,
    /// Keeps the cache alive as long as someone can start a load.
    cache: QueryCache,
}

impl<T: PartialEq + 'static, E: Send + 'static> QueryHandle<T, E> {
    pub(super) const fn new(entry: Rc<Entry<T, E>>, cache: QueryCache) -> Self {
        Self { entry, cache }
    }

    pub(super) fn watch(&self, query: &Query<T, E>) {
        let entry = &self.entry;
        let replaced = entry.query.replace(query.clone());
        drop(replaced);
        // A build keeps the subscriptions of the one before it until it ends.
        let consumer = incular_core::active_build().map(|(consumer, _)| consumer);
        let is_new = consumer.is_none_or(|consumer| !entry.is_watched_by(consumer));
        entry.watchers.track();
        entry.unused_since.set(None);
        if is_new
            && query.policy.keep_previous
            && entry.visible().is_none()
            && let Some(consumer) = consumer
            && let Some(previous) = self.cache.inner().watched_before(entry, consumer)
        {
            entry.change(|data| data.previous = Some(previous));
        }
        if !entry.fetching.get()
            && (entry.is_missing() || entry.invalid.get() || (is_new && entry.is_stale()))
        {
            entry.fetch(0);
        }
    }

    pub(super) fn start_load_more(&self) {
        let entry = &self.entry;
        // A builder that shows the error would otherwise try without end.
        let failed = entry.data.borrow().error.is_some();
        if !entry.fetching.get() && !(failed && crate::reactive::is_building()) {
            entry.fetch_more(0);
        }
    }

    /// The data, or why there is none.
    ///
    /// Data that is there stays while it is loaded again, and if that fails.
    /// Loading the same data again does not rebuild its readers.
    #[must_use]
    pub fn state(&self) -> QueryState<T, E> {
        self.entry.state_changed.track();
        if let Some(data) = self.entry.visible() {
            return QueryState::Ready(data);
        }
        match &self.entry.data.borrow().error {
            Some(error) => QueryState::Failed(error.clone()),
            None => QueryState::Loading,
        }
    }

    /// The data, if there is any.
    #[must_use]
    pub fn data(&self) -> Option<Rc<T>> {
        self.entry.state_changed.track();
        self.entry.visible()
    }

    /// Why the last load failed, also when older data is still shown.
    #[must_use]
    pub fn error(&self) -> Option<QueryError<E>> {
        self.entry.activity_changed.track();
        self.entry.data.borrow().error.clone()
    }

    /// Whether the data is being loaded, for the first time or again.
    #[must_use]
    pub fn is_fetching(&self) -> bool {
        self.entry.activity_changed.track();
        self.entry.fetching.get()
    }

    /// Whether the data belongs to the key watched before; see
    /// [`Query::keep_previous`].
    #[must_use]
    pub fn is_previous(&self) -> bool {
        self.entry.state_changed.track();
        let data = self.entry.data.borrow();
        data.shown.is_none() && data.previous.is_some()
    }

    /// Loads the data if there is none or it is stale, for example when the
    /// pointer enters a link to it. Before the first builder uses the cache,
    /// the load waits for that.
    pub fn load(&self) {
        let entry = &self.entry;
        if !entry.fetching.get() && (entry.is_missing() || entry.invalid.get() || entry.is_stale())
        {
            entry.fetch(0);
        }
    }

    /// Loads the data again, for a refresh or retry button. A load in progress
    /// starts over.
    pub fn refetch(&self) {
        self.entry.fetch(0);
    }

    /// Replaces the data with what the server sent in another way, such as the
    /// answer to a change. It counts as just loaded.
    pub fn set(&self, data: T) {
        self.entry.cancel();
        self.entry.invalid.set(false);
        self.entry.finish(Rc::new(data));
    }

    /// Changes the data in the cache only, for example when the server reports
    /// a change. The next load replaces it, and a load in progress starts over.
    /// Returns false if no data was loaded yet.
    pub fn update(&self, edit: impl FnOnce(&mut T)) -> bool
    where
        T: Clone,
    {
        let loaded = self.entry.data.borrow().loaded.clone();
        let Some(loaded) = loaded else {
            return false;
        };
        let mut data = T::clone(&loaded);
        edit(&mut data);
        self.entry
            .change(|current| current.loaded = Some(Rc::new(data)));
        if self.entry.fetching.get() {
            self.entry.fetch(0);
        }
        true
    }

    /// Shows a change at once while `save` sends it to the server.
    ///
    /// If `save` fails, the change disappears again; other changes stay. Either
    /// way the data then loads again, once nothing else is being saved. `done`
    /// gets the result on the UI thread, to report an error for example.
    ///
    /// `edit` may run several times, on newer data too. `save` goes on if every
    /// builder and handle is gone; if the application closes, it is cancelled
    /// and `done` does not run.
    pub fn optimistic<O, S>(
        &self,
        edit: impl Fn(&mut T) + 'static,
        save: impl Future<Output = Result<O, S>> + MaybeSend + 'static,
        done: impl FnOnce(Result<O, QueryError<S>>) + 'static,
    ) where
        T: Clone,
        O: Send + 'static,
        S: Send + 'static,
    {
        // An answer the server gave before the change would undo it.
        self.entry.abandon();
        let id = NEXT_EDIT.next();
        let edit: Edit<T> = Rc::new(move |data| {
            let mut data = data.clone();
            edit(&mut data);
            data
        });
        self.entry.change(|data| data.edits.push((id, edit)));
        let handle = self.clone();
        self.cache.inner().run(move |spawner, _| {
            spawner.spawn_into(save, move |result, _| {
                let result = match result {
                    Ok(result) => result.map_err(|error| QueryError::Failed(Rc::new(error))),
                    Err(TaskFailure::Panicked) => Err(QueryError::Panicked),
                    Err(TaskFailure::Cancelled | TaskFailure::RuntimeStopped) => return,
                };
                handle.entry.clone().saved(id, result.is_ok());
                done(result);
            });
        });
    }
}

static NEXT_EDIT: incular_core::IdGenerator = incular_core::IdGenerator::new();

impl<T, E> Clone for QueryHandle<T, E> {
    fn clone(&self) -> Self {
        Self {
            entry: self.entry.clone(),
            cache: self.cache.clone(),
        }
    }
}

impl<T, E> fmt::Debug for QueryHandle<T, E> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Printing the data would subscribe the running build to it.
        write!(
            formatter,
            "QueryHandle<{}>([{}])",
            type_name::<T>(),
            self.entry.key
        )
    }
}
