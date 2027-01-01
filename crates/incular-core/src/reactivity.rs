//! Scheduler-independent dependency sources and owned subscriptions.
//!
//! Hosts supply stable metadata and invalidation callbacks. Core never knows
//! about windows, elements, phases or executors. Dropping a subscription removes
//! its edge immediately, including during notification.
use crate::IdGenerator;
use crate::context::{Consumer, TrackerInner};
use std::{
    any::Any,
    cell::{BorrowError, Cell, OnceCell, Ref, RefCell, RefMut},
    marker::PhantomData,
    panic::{AssertUnwindSafe, catch_unwind, resume_unwind},
    rc::{Rc, Weak},
};

static NEXT_ID: IdGenerator = IdGenerator::new();
fn next_id() -> u64 {
    NEXT_ID.next()
}

/// The consumer side of one edge. The host's metadata and callback are
/// stored inline behind this trait, so an edge is a single allocation; a
/// retained tree holds several per element.
trait Observe {
    /// The notifications this observer is told about are numbered above
    /// this; `u64::MAX` once it is gone.
    fn since(&self) -> &Cell<u64>;
    fn metadata(&self) -> &dyn Any;
    /// `source` is the notifying source's [`DependencySource::address`].
    fn invalidate(&self, source: usize);
}
struct Observer<M, F> {
    since: Cell<u64>,
    metadata: M,
    invalidate: F,
}
impl<M: Any, F: Fn(usize)> Observe for Observer<M, F> {
    fn since(&self) -> &Cell<u64> {
        &self.since
    }
    fn metadata(&self) -> &dyn Any {
        &self.metadata
    }
    fn invalidate(&self, source: usize) {
        (self.invalidate)(source);
    }
}

thread_local! {
    /// The number of the latest notification on this thread.
    static NOTIFICATIONS: Cell<u64> = const { Cell::new(0) };
}

struct SourceInner {
    id: u64,
    observers: RefCell<Observers>,
}

// Only allocate an ordered index and dispatch storage for multiple consumers.
// Indexed(None) represents the empty registry without a third discriminant,
// keeping the enum the size of the inline registration.
enum Observers {
    One(u64, Weak<dyn Observe>),
    Indexed(Option<Box<ObserverGroup>>),
}

/// A registration id and its observer, until that is removed.
type ObserverEntry = (u64, Option<Weak<dyn Observe>>);

/// Registration ids only grow, so appending keeps `entries` in order and a
/// removal finds its entry by binary search. A removed entry keeps its id
/// until the dead ones outnumber the live ones.
///
/// Most sources that get a second observer get a third, and those a few
/// consumers share stay in the group's own allocation.
struct ObserverGroup {
    entries: smallvec::SmallVec<[ObserverEntry; 4]>,
    live: usize,
    spare: Vec<Rc<dyn Observe>>,
}

impl ObserverGroup {
    fn push(&mut self, id: u64, observer: Weak<dyn Observe>) {
        debug_assert!(self.entries.last().is_none_or(|(last, _)| *last < id));
        // A source every element reads (a theme, the text direction) keeps
        // its list for as long as the window lives. Doubling would leave up
        // to half of it empty.
        let capacity = self.entries.capacity();
        if self.entries.len() == capacity && capacity >= 64 {
            self.entries.reserve_exact(capacity / 4);
        }
        self.entries.push((id, Some(observer)));
        self.live += 1;
    }

    fn remove(&mut self, id: u64) {
        let Ok(index) = self.entries.binary_search_by_key(&id, |(id, _)| *id) else {
            return;
        };
        if self.entries[index].1.take().is_none() {
            return;
        }
        self.live -= 1;
        if self.entries.len() > self.live * 2 {
            self.entries.retain(|(_, observer)| observer.is_some());
            if self.entries.capacity() / 4 > self.live {
                self.entries.shrink_to_fit();
            }
        }
        if self.spare.capacity() / 4 > self.live {
            self.spare = Vec::new();
        }
    }
}

impl Observers {
    fn insert(&mut self, id: u64, observer: Weak<dyn Observe>) {
        match self {
            Self::Indexed(None) => *self = Self::One(id, observer),
            Self::One(first, previous) => {
                let mut entries = smallvec::SmallVec::new();
                entries.push((*first, Some(previous.clone())));
                entries.push((id, Some(observer)));
                *self = Self::Indexed(Some(Box::new(ObserverGroup {
                    entries,
                    live: 2,
                    spare: Vec::new(),
                })));
            }
            Self::Indexed(Some(group)) => {
                group.push(id, observer);
            }
        }
    }

    fn remove(&mut self, id: u64) {
        match self {
            Self::One(first, _) if *first == id => *self = Self::Indexed(None),
            Self::Indexed(Some(group)) => {
                group.remove(id);
                if group.live == 1 {
                    let (first, observer) = group
                        .entries
                        .drain(..)
                        .find_map(|(id, observer)| Some((id, observer?)))
                        .expect("one observer remains");
                    *self = Self::One(first, observer);
                }
            }
            _ => {}
        }
    }
}

/// A dependency identity with no scheduling policy of its own.
#[derive(Clone)]
pub struct DependencySource(Rc<SourceInner>);
impl Default for DependencySource {
    fn default() -> Self {
        Self(Rc::new(SourceInner {
            id: next_id(),
            observers: RefCell::new(Observers::Indexed(None)),
        }))
    }
}
impl DependencySource {
    #[must_use]
    pub fn id(&self) -> u64 {
        self.0.id
    }

    /// The address [`SourceRegistration::address`] reports for this source.
    pub(crate) fn address(&self) -> usize {
        Rc::as_ptr(&self.0).addr()
    }

    /// The returned token owns the edge. Metadata is diagnostic identity only.
    pub fn subscribe(&self, metadata: impl Any, invalidate: impl Fn() + 'static) -> Subscription {
        let observer = SubscriptionObserver::new(metadata, move |_| invalidate());
        let registration = observer.register(self);
        Subscription {
            _observer: observer,
            _registration: registration,
        }
    }

    /// Calls live observers outside registry borrows. New observers wait for
    /// the next notification; observers removed during dispatch are skipped.
    ///
    /// # Panics
    /// In an unwinding build, the first listener panic is resumed after
    /// the other live listeners are called. Use
    /// [`Self::notify_collecting_panics`] to recover and report them.
    pub fn notify(&self) {
        if let Some(panic) = self.notify_collecting_panics().into_iter().next() {
            resume_unwind(panic);
        }
    }

    /// Notifies the same listeners as [`Self::notify`] and returns all
    /// caught panic payloads in listener order without rethrowing them.
    /// This cannot intercept a panic in a panic-abort build.
    #[must_use]
    pub fn notify_collecting_panics(&self) -> Vec<Box<dyn Any + Send + 'static>> {
        let mut failures = Vec::new();
        let source = self.address();
        let number = NOTIFICATIONS.with(|latest| {
            latest.set(latest.get() + 1);
            latest.get()
        });
        self.for_each_active(number, |observer| {
            if let Err(panic) = catch_unwind(AssertUnwindSafe(|| observer.invalidate(source))) {
                failures.push(panic);
            }
        });
        failures
    }

    /// Visits the observers that wait for notification `number`.
    fn for_each_active(&self, number: u64, mut visit: impl FnMut(&dyn Observe)) {
        let mut observers = self.0.observers.borrow_mut();
        let mut snapshot = match &mut *observers {
            Observers::Indexed(None) => return,
            Observers::One(_, weak) => {
                let observer = weak.upgrade();
                drop(observers);
                if let Some(observer) = observer
                    && observer.since().get() < number
                {
                    visit(observer.as_ref());
                }
                return;
            }
            Observers::Indexed(Some(group)) => {
                let mut snapshot = std::mem::take(&mut group.spare);
                snapshot.reserve(group.live);
                let live = group.entries.iter().filter_map(|(_, entry)| entry.as_ref());
                snapshot.extend(live.filter_map(Weak::upgrade));
                snapshot
            }
        };
        // Nested notifications take their own snapshot. Release all strong
        // references before borrowing the registry again, even on removal.
        drop(observers);
        for observer in snapshot.drain(..) {
            if observer.since().get() < number {
                visit(observer.as_ref());
            }
        }
        if let Observers::Indexed(Some(group)) = &mut *self.0.observers.borrow_mut()
            && snapshot.capacity() > group.spare.capacity()
            && snapshot.capacity() / 4 <= group.live
        {
            group.spare = snapshot;
        }
    }

    pub fn subscriber_count(&self) -> usize {
        match &*self.0.observers.borrow() {
            Observers::Indexed(None) => 0,
            Observers::One(..) => 1,
            Observers::Indexed(Some(group)) => group.live,
        }
    }

    /// Returns only live subscriber metadata of the requested host-owned type.
    pub fn subscribers<T: Any + Clone>(&self) -> Vec<T> {
        let mut subscribers = Vec::new();
        self.visit_subscribers(|metadata| {
            if let Some(metadata) = metadata.downcast_ref::<T>() {
                subscribers.push(metadata.clone());
            }
        });
        subscribers
    }

    /// Visits the metadata of every live subscriber, outside registry borrows
    /// and without allocating in the steady state.
    pub fn visit_subscribers(&self, mut visit: impl FnMut(&dyn Any)) {
        self.for_each_active(u64::MAX, |observer| visit(observer.metadata()));
    }

    /// Records this source in the nearest active collection, if any.
    pub fn track(&self) -> bool {
        let collector = TRACKING.with(|stack| stack.borrow().last().cloned());
        if let Some(collector) = collector {
            collector.collect(self.clone());
            true
        } else {
            false
        }
    }
}

/// An owned invalidation edge. It must live as long as its consumer.
#[must_use = "keep the subscription alive to observe changes"]
pub struct Subscription {
    _registration: SourceRegistration,
    _observer: SubscriptionObserver,
}

/// All registrations of one observation period call the same observer. Dropping
/// this owner disables even notifications already snapshotted by a source.
pub(crate) struct SubscriptionObserver(Rc<dyn Observe>);
impl SubscriptionObserver {
    pub(crate) fn new(metadata: impl Any, invalidate: impl Fn(usize) + 'static) -> Self {
        Self(Rc::new(Observer {
            since: Cell::new(0),
            metadata,
            invalidate,
        }))
    }
    /// Starts another observation period with the same registrations.
    /// Notifications already being delivered belong to the previous one.
    pub(crate) fn renew(&self) {
        self.0.since().set(NOTIFICATIONS.with(Cell::get));
    }

    pub(crate) fn register(&self, source: &DependencySource) -> SourceRegistration {
        let id = next_id();
        source
            .0
            .observers
            .borrow_mut()
            .insert(id, Rc::downgrade(&self.0));
        SourceRegistration {
            id,
            source: Rc::downgrade(&source.0),
        }
    }
}
impl Drop for SubscriptionObserver {
    fn drop(&mut self) {
        self.0.since().set(u64::MAX);
    }
}
pub(crate) struct SourceRegistration {
    id: u64,
    source: Weak<SourceInner>,
}
impl SourceRegistration {
    /// Identifies the registered source. The registration keeps the
    /// address from being reused, even after the source itself is gone.
    pub(crate) fn address(&self) -> usize {
        self.source.as_ptr().addr()
    }
}
impl Drop for SourceRegistration {
    fn drop(&mut self) {
        if let Some(source) = self.source.upgrade() {
            source.observers.borrow_mut().remove(self.id);
        }
    }
}

/// Where reads made while a [`TrackingGuard`] is alive are recorded. The
/// common collectors need no allocation to enter: build scopes enter one
/// per element build.
#[derive(Clone)]
enum Collector {
    /// Reads are not recorded anywhere.
    Ignore,
    /// Reads become dependencies of a build context's consumer.
    Context(Rc<TrackerInner>, Consumer),
    Callback(Rc<dyn Fn(DependencySource)>),
}
impl Collector {
    fn collect(&self, source: DependencySource) {
        match self {
            Self::Ignore => {}
            Self::Context(tracker, consumer) => tracker.record_source(*consumer, &source),
            Self::Callback(callback) => callback(source),
        }
    }
}
thread_local! { static TRACKING: RefCell<Vec<Collector>> = const { RefCell::new(Vec::new()) }; }
thread_local! { static READ_ONLY: Cell<usize> = const { Cell::new(0) }; }

/// Forbids reactive writes while a pure builder or memo is evaluating.
pub struct ReadOnlyGuard(PhantomData<Rc<()>>);
impl ReadOnlyGuard {
    #[must_use]
    pub fn enter() -> Self {
        READ_ONLY.with(|depth| depth.set(depth.get() + 1));
        Self(PhantomData)
    }
}
impl Drop for ReadOnlyGuard {
    fn drop(&mut self) {
        READ_ONLY.with(|depth| depth.set(depth.get() - 1));
    }
}
/// A reactive write was attempted while a pure builder or memo evaluates.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ReactiveMutationError {
    /// A pure build or memo evaluation is active.
    #[error("reactive mutation during a pure build or memo evaluation")]
    MutationDuringPureEvaluation,
}

/// Checks, before modifying state, that no pure evaluation is active.
///
/// # Errors
///
/// [`ReactiveMutationError::MutationDuringPureEvaluation`] while a pure
/// builder or memo is evaluating.
pub fn try_assert_mutation_allowed() -> Result<(), ReactiveMutationError> {
    if READ_ONLY.with(Cell::get) == 0 {
        Ok(())
    } else {
        Err(ReactiveMutationError::MutationDuringPureEvaluation)
    }
}

/// Panics before modifying state when a pure evaluation is active.
///
/// # Panics
///
/// Panics if a pure builder or memo is evaluating. Writing reactive state
/// there is a programming error; [`try_assert_mutation_allowed`] reports it
/// as an error instead.
pub fn assert_mutation_allowed() {
    try_assert_mutation_allowed().unwrap_or_else(|error| panic!("{error}"));
}

/// Restores the previous collector on normal return or unwinding.
pub struct TrackingGuard(PhantomData<Rc<()>>);
impl TrackingGuard {
    #[must_use]
    pub fn enter(collect: impl Fn(DependencySource) + 'static) -> Self {
        Self::push(Collector::Callback(Rc::new(collect)))
    }

    /// Stops recording reads until the guard drops, as `enter(|_| {})` does,
    /// without allocating.
    #[must_use]
    pub fn untracked() -> Self {
        Self::push(Collector::Ignore)
    }

    /// Whether the innermost guard is one from [`Self::untracked`].
    #[must_use]
    pub fn is_untracked() -> bool {
        TRACKING.with(|stack| matches!(stack.borrow().last(), Some(Collector::Ignore)))
    }

    /// Records reads as dependencies of `consumer` in `tracker`.
    pub(crate) fn enter_context(tracker: Rc<TrackerInner>, consumer: Consumer) -> Self {
        Self::push(Collector::Context(tracker, consumer))
    }

    fn push(collector: Collector) -> Self {
        TRACKING.with(|stack| stack.borrow_mut().push(collector));
        Self(PhantomData)
    }
}
impl Drop for TrackingGuard {
    fn drop(&mut self) {
        TRACKING.with(|stack| {
            stack.borrow_mut().pop();
        });
    }
}

/// Storage for a reactive domain value. The domain API decides equality and
/// validation and calls `source().notify()` after releasing mutable borrows.
/// This is backend infrastructure, not another application signal API.
pub struct ReactiveCell<T> {
    value: RefCell<T>,
    /// Made for the first observer, as most cells of a large store never get
    /// one.
    source: OnceCell<DependencySource>,
}
impl<T> ReactiveCell<T> {
    pub fn new(value: T) -> Self {
        Self {
            value: RefCell::new(value),
            source: OnceCell::new(),
        }
    }
    pub fn borrow(&self) -> Ref<'_, T> {
        self.value.borrow()
    }
    /// [`Self::borrow`] returning an error while the value is being changed.
    ///
    /// # Errors
    ///
    /// [`BorrowError`] while a [`Self::borrow_mut`] guard is alive.
    pub fn try_borrow(&self) -> Result<Ref<'_, T>, BorrowError> {
        self.value.try_borrow()
    }
    pub fn borrow_mut(&self) -> RefMut<'_, T> {
        self.value.borrow_mut()
    }
    pub fn source(&self) -> &DependencySource {
        self.source.get_or_init(DependencySource::default)
    }
    /// [`DependencySource::notify`], if anything asked for the source yet.
    pub fn notify(&self) {
        if let Some(source) = self.source.get() {
            source.notify();
        }
    }
    /// The live observers, as [`DependencySource::subscriber_count`].
    pub fn subscriber_count(&self) -> usize {
        self.source
            .get()
            .map_or(0, DependencySource::subscriber_count)
    }
}
