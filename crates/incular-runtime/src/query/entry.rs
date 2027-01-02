//! The value of one key: loading, retrying and changing it.

use std::{
    any::{Any, type_name},
    cell::{Cell, RefCell},
    fmt,
    future::Future,
    panic::{AssertUnwindSafe, catch_unwind},
    rc::{Rc, Weak},
    time::Duration,
};

use incular_core::{
    ConsumerId, ErrorDescription, FlutterError, FlutterErrorDetails, reactivity::DependencySource,
    time::SystemTime,
};

use super::{LoadFuture, Merge, Query, QueryCache, QueryError, QueryState, cache::CacheInner};
use crate::tasks::{MaybeSend, TaskFailure, TaskHandle};

/// What the cache asks of entries of every type.
pub(super) trait AnyEntry: Any {
    fn key(&self) -> &str;
    fn is_watched(&self) -> bool;
    /// Whether `consumer` watches, in its running build or the one before.
    fn is_watched_by(&self, consumer: ConsumerId) -> bool;
    /// Whether the running build watches already.
    fn is_watched_now(&self) -> bool;
    /// Whether nobody used the data for as long as it is to be kept. Time
    /// counts from the first call that finds it unused.
    fn is_expired(&self, now: SystemTime) -> bool;
    fn invalidate(self: Rc<Self>);
    fn resume(self: Rc<Self>);
    /// Lets a failed load be tried again at once: its cause may be gone.
    fn forgive(&self);
    fn reset(self: Rc<Self>);
    /// Gives up the load and the saves of an application that is gone. They
    /// will never report back.
    fn abandon(&self);
}

type Edit<T> = Rc<dyn Fn(&T) -> T>;

/// What a load brings.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    /// The data, or every page so far.
    All,
    /// The page after the ones that are there.
    More,
}

pub(super) struct Entry<T, E> {
    cache: Weak<CacheInner>,
    key: String,
    /// From the latest builder that watches, whose loader may have captured
    /// newer values. Without one, from the latest caller.
    query: RefCell<Query<T, E>>,
    data: RefCell<Data<T, E>>,
    loading: Cell<Option<Part>>,
    /// Load another page once the running load of all the data ends.
    wants_more: Cell<bool>,
    /// Tells the current load from ones that were replaced.
    generation: Cell<u64>,
    task: RefCell<Option<TaskHandle>>,
    /// Load again even if the data is not old.
    invalid: Cell<bool>,
    /// When all the data was last loaded or set. Wall-clock time, as the
    /// monotonic clock stands still on some systems while the device sleeps.
    loaded_at: Cell<Option<SystemTime>>,
    /// When the last load of all the data failed, until the next one starts.
    failed_at: Cell<Option<SystemTime>>,
    unused_since: Cell<Option<SystemTime>>,
    /// Notifies readers of [`QueryHandle::state`].
    state_changed: DependencySource,
    /// Notifies readers of the error and of whether the query loads.
    activity_changed: DependencySource,
    /// Its subscribers are the builders that watch. Notifies them only when
    /// they have to load again, with the loaders of their next builds.
    watchers: DependencySource,
    /// Whether [`Entry::hint_to_watch`] did.
    hinted: Cell<bool>,
}

struct Data<T, E> {
    /// What the server sent last, with the changes it accepted since.
    loaded: Option<Rc<T>>,
    /// The other changes, oldest first.
    edits: Vec<PendingEdit<T>>,
    /// `loaded` with the edits.
    shown: Option<Rc<T>>,
    /// Why the last load of all the data failed.
    error: Option<QueryError<E>>,
    /// Why the last load of a further page failed.
    more_error: Option<QueryError<E>>,
}

struct PendingEdit<T> {
    id: u64,
    /// `None` once it panicked.
    edit: Option<Edit<T>>,
    /// Saved, but an older edit is not.
    accepted: bool,
}

impl<T> PendingEdit<T> {
    /// An edit written for older data can panic on newer data. The change is
    /// then no longer shown, and the load after its save brings it back.
    fn apply(&mut self, data: &Rc<T>) -> Rc<T> {
        let Some(edit) = &self.edit else {
            return data.clone();
        };
        if let Some(edited) = catch(|| edit(data)) {
            Rc::new(edited)
        } else {
            self.edit = None;
            data.clone()
        }
    }
}

impl<T, E> Data<T, E> {
    const fn new() -> Self {
        Self {
            loaded: None,
            edits: Vec::new(),
            shown: None,
            error: None,
            more_error: None,
        }
    }

    /// Computes what to show. Edits apply in the order they were made, so an
    /// accepted one joins the loaded data only after all older ones.
    fn apply_edits(&mut self) {
        let accepted = self.edits.iter().take_while(|edit| edit.accepted).count();
        for mut edit in self.edits.drain(..accepted) {
            self.loaded = self.loaded.as_ref().map(|loaded| edit.apply(loaded));
        }
        self.shown = self.loaded.clone().map(|loaded| {
            let edits = self.edits.iter_mut();
            edits.fold(loaded, |shown, edit| edit.apply(&shown))
        });
    }
}

impl<T> Clone for PendingEdit<T> {
    fn clone(&self) -> Self {
        Self {
            id: self.id,
            edit: self.edit.clone(),
            accepted: self.accepted,
        }
    }
}

impl<T, E> Clone for Data<T, E> {
    fn clone(&self) -> Self {
        Self {
            loaded: self.loaded.clone(),
            edits: self.edits.clone(),
            shown: self.shown.clone(),
            error: self.error.clone(),
            more_error: self.more_error.clone(),
        }
    }
}

/// Runs code of the application whose panic must not leave an entry half
/// changed. The panic hook has reported the panic when this returns `None`.
fn catch<R>(run: impl FnOnce() -> R) -> Option<R> {
    catch_unwind(AssertUnwindSafe(run)).ok()
}

/// Whether `time` was at least `age` ago, or never.
fn is_past(time: Option<SystemTime>, age: Duration) -> bool {
    // A clock that was set back says nothing about the age.
    time.is_none_or(|time| time.elapsed().map_or(true, |elapsed| elapsed >= age))
}

fn same<T: ?Sized>(left: Option<&Rc<T>>, right: Option<&Rc<T>>) -> bool {
    match (left, right) {
        (Some(left), Some(right)) => Rc::ptr_eq(left, right),
        (None, None) => true,
        _ => false,
    }
}

fn same_error<E>(left: Option<&QueryError<E>>, right: Option<&QueryError<E>>) -> bool {
    match (left, right) {
        (None, None) | (Some(QueryError::Panicked), Some(QueryError::Panicked)) => true,
        (Some(QueryError::Failed(left)), Some(QueryError::Failed(right))) => {
            Rc::ptr_eq(left, right)
        }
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
            data: RefCell::new(Data::new()),
            loading: Cell::new(None),
            wants_more: Cell::new(false),
            generation: Cell::new(0),
            task: RefCell::default(),
            invalid: Cell::new(false),
            loaded_at: Cell::new(None),
            failed_at: Cell::new(None),
            unused_since: Cell::new(None),
            state_changed: DependencySource::default(),
            activity_changed: DependencySource::default(),
            watchers: DependencySource::default(),
            hinted: Cell::new(false),
        }
    }

    /// Takes the loader and settings of `query`, which has this key.
    pub(super) fn describe(&self, query: &Query<T, E>) {
        let replaced = self.query.replace(query.clone());
        drop(replaced);
    }

    pub(super) fn shown(&self) -> Option<Rc<T>> {
        self.data.borrow().shown.clone()
    }

    /// Whether there is data or an error to show.
    pub(super) fn is_settled(&self) -> bool {
        let data = self.data.borrow();
        data.shown.is_some() || data.error.is_some()
    }

    /// Loads if that is needed and not under way. `is_asked` is false for a
    /// builder that builds again: only missing and invalid data concern it.
    fn load_if_needed(self: &Rc<Self>, is_asked: bool) {
        if self.loading.get() == Some(Part::All) {
            return;
        }
        let (is_missing, has_failed) = {
            let data = self.data.borrow();
            (data.loaded.is_none(), data.error.is_some())
        };
        let (stale_after, retry_delay) = {
            let policy = &self.query.borrow().policy;
            (policy.stale_after, policy.retry_delay)
        };
        let is_needed = if has_failed {
            // The builder that shows an error can be the one that asks. It
            // would start a load that fails and shows it again, without end.
            is_asked && is_past(self.failed_at.get(), retry_delay)
        } else {
            is_missing
                || self.invalid.get()
                || (is_asked && is_past(self.loaded_at.get(), stale_after))
        };
        if is_needed {
            self.fetch(0);
        }
    }

    /// In a builder, reading what nothing loads is almost always a mistake.
    fn hint_to_watch(&self) {
        if self.hinted.get()
            || !crate::reactive::is_building()
            || self.is_watched()
            || self.is_settled()
            || self.loading.get().is_some()
        {
            return;
        }
        self.hinted.set(true);
        let key = &self.key;
        FlutterError::report_error(
            &FlutterErrorDetails::new(format!(
                "a builder shows the query [{key}], which no builder watches: it stays \
                 `Loading`. Use `query.watch(context)` in builders; `cache.entry(&query)` \
                 loads nothing by itself"
            ))
            .library("incular runtime")
            .context(ErrorDescription::new("while reading the state of a query")),
        );
    }

    /// Changes the data and tells those who see a difference. Compares,
    /// edits and drops values only while nothing is borrowed.
    fn change(&self, change: impl FnOnce(&mut Data<T, E>)) {
        let before = self.data.borrow().clone();
        let mut after = before.clone();
        change(&mut after);
        after.apply_edits();
        if let (Some(old), Some(new)) = (&before.shown, &after.shown)
            && (Rc::ptr_eq(old, new) || old == new)
        {
            after.shown = Some(old.clone());
            if after.edits.is_empty() {
                after.loaded = Some(old.clone());
            }
        }
        let same_error_shown = same_error(before.error.as_ref(), after.error.as_ref());
        let same_state = same(before.shown.as_ref(), after.shown.as_ref())
            && (after.shown.is_some() || same_error_shown);
        let same_activity =
            same_error_shown && same_error(before.more_error.as_ref(), after.more_error.as_ref());
        let replaced = self.data.replace(after);
        drop(replaced);
        if !same_state {
            announce(&self.state_changed);
        }
        if !same_activity {
            announce(&self.activity_changed);
        }
    }

    fn set_loading(&self, part: Option<Part>) {
        if self.loading.replace(part) != part {
            announce(&self.activity_changed);
        }
    }

    fn next_generation(&self) -> u64 {
        self.generation.set(self.generation.get() + 1);
        self.generation.get()
    }

    /// Ends the load in progress. A page that was on its way stays wanted.
    fn cancel(&self) {
        self.next_generation();
        if let Some(task) = self.task.take() {
            task.cancel();
        }
        if self.loading.get() == Some(Part::More) {
            self.wants_more.set(true);
        }
        self.set_loading(None);
    }

    fn mark_invalid(&self) {
        self.invalid.set(true);
        self.failed_at.set(None);
    }

    /// Gives up the load in progress. The data has to be loaded again.
    fn stop(&self) {
        if self.loading.get().is_some() {
            self.cancel();
            self.mark_invalid();
        }
    }

    /// Loads all the data, in place of a load in progress.
    fn fetch(self: &Rc<Self>, attempt: u32) {
        let loaded = self.data.borrow().loaded.clone();
        if loaded.is_some() && !self.data.borrow().edits.is_empty() {
            // The server may not have the changes yet. The last one to be
            // saved starts the load.
            self.invalid.set(true);
            return;
        }
        if self.loading.get() == Some(Part::More) {
            self.wants_more.set(true);
        }
        self.failed_at.set(None);
        let load = self.query.borrow().load.clone();
        // What the loader reads does not concern the builder that watches.
        let started = catch(|| crate::reactive::collect_sources(|| load(loaded.as_deref())));
        if loaded.is_none() {
            self.change(|data| data.error = None);
        }
        if let Some((future, _)) = started {
            self.start(future, attempt, Part::All);
        } else {
            self.cancel();
            self.fail(Part::All, QueryError::Panicked);
        }
    }

    /// Loads the next page, if there is one, while nothing else loads.
    fn fetch_more(self: &Rc<Self>, attempt: u32) {
        self.wants_more.set(false);
        let more = self.query.borrow().more.clone();
        let loaded = self.data.borrow().loaded.clone();
        let Some((more, loaded)) = more.zip(loaded) else {
            self.set_loading(None);
            return;
        };
        match catch(|| crate::reactive::collect_sources(|| more(&loaded))) {
            Some((Some(future), _)) => self.start(future, attempt, Part::More),
            Some((None, _)) => self.set_loading(None),
            None => self.fail(Part::More, QueryError::Panicked),
        }
    }

    fn fetch_wanted_page(self: &Rc<Self>) {
        if self.wants_more.take() {
            self.fetch_more(0);
        }
    }

    fn start(self: &Rc<Self>, future: LoadFuture<T, E>, attempt: u32, part: Part) {
        self.spawn(part, future, move |entry, result| {
            entry.settle(result, attempt, part);
        });
    }

    /// Runs `future` in place of the current load and hands its result to
    /// `complete`, unless something replaces it in turn.
    fn spawn<O: Send + 'static>(
        self: &Rc<Self>,
        part: Part,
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
        self.set_loading(Some(part));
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
        part: Part,
    ) {
        let error = match result {
            Ok(Ok(merge)) => {
                let loaded = self.data.borrow().loaded.clone();
                let loaded = Rc::new(merge(loaded.as_deref()));
                self.finish(part, loaded);
                return;
            }
            Ok(Err(error)) => {
                let policy = self.query.borrow().policy.clone();
                let delay = catch(|| policy.retry(attempt, &error)).flatten();
                if let Some(delay) = delay {
                    self.spawn(part, crate::sleep(delay), move |entry, _| match part {
                        Part::All => entry.fetch(attempt + 1),
                        Part::More => entry.fetch_more(attempt + 1),
                    });
                    return;
                }
                QueryError::Failed(Rc::new(error))
            }
            Err(TaskFailure::Panicked) => QueryError::Panicked,
            Err(TaskFailure::Cancelled | TaskFailure::RuntimeStopped) => {
                self.stop();
                return;
            }
        };
        self.fail(part, error);
    }

    fn fail(self: &Rc<Self>, part: Part, error: QueryError<E>) {
        if part == Part::All {
            self.failed_at.set(Some(SystemTime::now()));
        }
        self.set_loading(None);
        self.change(|data| match part {
            Part::All => data.error = Some(error),
            Part::More => data.more_error = Some(error),
        });
        self.fetch_wanted_page();
    }

    fn finish(self: &Rc<Self>, part: Part, loaded: Rc<T>) {
        if part == Part::All {
            self.loaded_at.set(Some(SystemTime::now()));
            self.invalid.set(false);
        }
        self.set_loading(None);
        self.change(|data| {
            data.loaded = Some(loaded);
            data.more_error = None;
            if part == Part::All {
                data.error = None;
            }
        });
        self.fetch_wanted_page();
    }

    /// Ends the save of the edit `id`, which the server has now accepted or
    /// refused.
    fn saved(self: &Rc<Self>, id: u64, accepted: bool) {
        let mut is_known = false;
        self.change(|data| {
            // It is gone if the cache was cleared meanwhile.
            let Some(index) = data.edits.iter().position(|edit| edit.id == id) else {
                return;
            };
            is_known = true;
            if accepted {
                data.edits[index].accepted = true;
            } else {
                data.edits.remove(index);
            }
        });
        if is_known && self.data.borrow().edits.is_empty() {
            self.clone().invalidate();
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

    fn is_watched_by(&self, consumer: ConsumerId) -> bool {
        self.watchers.subscribers().contains(&consumer)
    }

    fn is_watched_now(&self) -> bool {
        incular_core::active_build_reads(&self.watchers)
    }

    fn is_expired(&self, now: SystemTime) -> bool {
        if self.is_watched() || self.loading.get().is_some() || !self.data.borrow().edits.is_empty()
        {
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
            self.wants_more.set(false);
            self.mark_invalid();
        }
    }

    fn resume(self: Rc<Self>) {
        if self.is_watched() {
            self.load_if_needed(true);
        }
    }

    fn forgive(&self) {
        self.failed_at.set(None);
    }

    fn reset(self: Rc<Self>) {
        self.cancel();
        self.wants_more.set(false);
        self.invalid.set(false);
        self.loaded_at.set(None);
        self.failed_at.set(None);
        self.change(|data| *data = Data::new());
        // Builders that are still there in the next frame load again. Loading
        // now would use the loader of a user who signed out, and would do so
        // for screens that are about to go.
        announce(&self.watchers);
    }

    fn abandon(&self) {
        self.stop();
        if !self.data.borrow().edits.is_empty() {
            self.change(|data| data.edits.clear());
            self.mark_invalid();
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
    /// The data of another key, for the builder that asked for it with
    /// [`Query::keep_previous`]. It stands in until this key has data or an
    /// error.
    previous: Option<Rc<T>>,
}

impl<T: PartialEq + 'static, E: Send + 'static> QueryHandle<T, E> {
    pub(super) const fn new(entry: Rc<Entry<T, E>>, cache: QueryCache) -> Self {
        Self {
            entry,
            cache,
            previous: None,
        }
    }

    pub(super) fn watch(mut self, query: &Query<T, E>) -> Self {
        let entry = &self.entry;
        entry.describe(query);
        // A build keeps the subscriptions of the one before it until it ends.
        let consumer = incular_core::active_build().map(|(consumer, _)| consumer);
        let is_new = consumer.is_none_or(|consumer| !entry.is_watched_by(consumer));
        let previous = consumer
            .filter(|_| query.policy.keep_previous)
            .and_then(|consumer| self.cache.inner().stand_in(entry, query.origin, consumer));
        entry.watchers.track();
        entry.unused_since.set(None);
        entry.load_if_needed(is_new);
        self.previous = previous;
        self
    }

    pub(super) fn start_load_more(&self) {
        let entry = &self.entry;
        let (is_loaded, has_failed) = {
            let data = entry.data.borrow();
            (data.loaded.is_some(), data.more_error.is_some())
        };
        match entry.loading.get() {
            // The end of the list may not come into view a second time.
            Some(Part::All) if is_loaded => entry.wants_more.set(true),
            // The row that asks may be built again because of the failure, and
            // would try without end.
            None if !has_failed => entry.fetch_more(0),
            _ => {}
        }
    }

    pub(super) fn retry_failed(&self) {
        let entry = &self.entry;
        if entry.loading.get().is_some() {
            return;
        }
        let (all_failed, more_failed) = {
            let data = entry.data.borrow();
            (data.error.is_some(), data.more_error.is_some())
        };
        if more_failed && !all_failed {
            entry.fetch_more(0);
        } else {
            entry.wants_more.set(more_failed);
            entry.fetch(0);
        }
    }

    pub(super) fn is_loading_page(&self) -> bool {
        self.entry.activity_changed.track();
        self.entry.loading.get() == Some(Part::More)
    }

    pub(super) fn page_error(&self) -> Option<QueryError<E>> {
        self.entry.activity_changed.track();
        self.entry.data.borrow().more_error.clone()
    }

    /// What is shown for this handle, without subscribing to it.
    fn visible(&self) -> Option<Rc<T>> {
        let data = self.entry.data.borrow();
        let previous = self.previous.as_ref().filter(|_| data.error.is_none());
        data.shown.as_ref().or(previous).cloned()
    }

    /// The data, or why there is none.
    ///
    /// Data that is there stays while it is loaded again, and if that fails.
    /// Loading the same data again does not rebuild its readers.
    #[must_use]
    pub fn state(&self) -> QueryState<T, E> {
        self.entry.state_changed.track();
        if let Some(data) = self.visible() {
            return QueryState::Ready(data);
        }
        if cfg!(debug_assertions) {
            self.entry.hint_to_watch();
        }
        match &self.entry.data.borrow().error {
            Some(error) => QueryState::Error(error.clone()),
            None => QueryState::Loading,
        }
    }

    /// The data, if there is any.
    #[must_use]
    pub fn data(&self) -> Option<Rc<T>> {
        self.entry.state_changed.track();
        self.visible()
    }

    /// Why the last load failed, also when older data is still shown. For a
    /// paged list this includes a page that did not load.
    #[must_use]
    pub fn error(&self) -> Option<QueryError<E>> {
        self.entry.activity_changed.track();
        let data = self.entry.data.borrow();
        data.error.as_ref().or(data.more_error.as_ref()).cloned()
    }

    /// Whether the data or a further page is being loaded, for the first time
    /// or again.
    #[must_use]
    pub fn is_fetching(&self) -> bool {
        self.entry.activity_changed.track();
        self.entry.loading.get().is_some()
    }

    /// Whether the data belongs to the key watched before; see
    /// [`Query::keep_previous`]. Only the handle that `watch` returned, and its
    /// clones, show such data.
    #[must_use]
    pub fn is_previous(&self) -> bool {
        self.entry.state_changed.track();
        self.previous.is_some() && !self.entry.is_settled()
    }

    /// Loads the data if there is none or it is stale, for example when the
    /// pointer enters a link to it. After a failure this tries again, though
    /// not within [`Query::retry_delay`]. Before the first builder uses the
    /// cache, the load waits for that.
    pub fn load(&self) {
        self.entry.load_if_needed(true);
    }

    /// Loads the data again, for a refresh or retry button. A load in progress
    /// starts over. While an [`optimistic`](Self::optimistic) change is being
    /// saved, the load waits for that.
    pub fn refetch(&self) {
        self.entry.fetch(0);
    }

    /// Replaces the data with what the server sent in another way, such as the
    /// answer to a change. It counts as just loaded.
    pub fn set(&self, data: T) {
        self.entry.cancel();
        self.entry.finish(Part::All, Rc::new(data));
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
        if self.entry.loading.get() == Some(Part::All) {
            self.entry.fetch(0);
        }
        true
    }

    /// Shows a change at once while `save` sends it to the server.
    ///
    /// If `save` fails, the change disappears again; other changes stay. Either
    /// way the data then loads again, once nothing else is being saved. `done`
    /// gets the result on the UI thread, to report an error for example.
    /// Changes apply in the order of these calls, whichever is saved first.
    /// Before the data is there, a change shows once it arrives.
    ///
    /// `edit` may run several times, on newer data too: look for an item by its
    /// id, not by its index. If it panics, the change is not shown until the
    /// data loads again, but `save` goes on. `save` also goes on if every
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
        // An answer the server gave before the change would undo it. The first
        // one has nothing to undo.
        let is_loaded = self.entry.data.borrow().loaded.is_some();
        if is_loaded && self.entry.loading.get() == Some(Part::All) {
            self.entry.stop();
        }
        let id = NEXT_EDIT.next();
        let edit: Edit<T> = Rc::new(move |data| {
            let mut data = data.clone();
            edit(&mut data);
            data
        });
        self.entry.change(|data| {
            data.edits.push(PendingEdit {
                id,
                edit: Some(edit),
                accepted: false,
            });
        });
        let handle = self.clone();
        self.cache.inner().run(move |spawner, _| {
            spawner.spawn_into(save, move |result, _| {
                let result = match result {
                    Ok(result) => result.map_err(|error| QueryError::Failed(Rc::new(error))),
                    Err(TaskFailure::Panicked) => Err(QueryError::Panicked),
                    Err(TaskFailure::Cancelled | TaskFailure::RuntimeStopped) => return,
                };
                handle.entry.saved(id, result.is_ok());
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
            previous: self.previous.clone(),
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
