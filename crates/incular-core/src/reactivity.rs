//! Scheduler-independent dependency sources and owned subscriptions.
//!
//! Hosts supply stable metadata and invalidation callbacks. Core never knows
//! about windows, elements, phases or executors. Dropping a subscription removes
//! its edge immediately, including during notification.
use crate::IdGenerator;
use std::{
    any::Any,
    cell::{Cell, Ref, RefCell, RefMut},
    collections::BTreeMap,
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
    fn active(&self) -> &Cell<bool>;
    fn metadata(&self) -> &dyn Any;
    fn invalidate(&self);
}
struct Observer<M, F> {
    active: Cell<bool>,
    metadata: M,
    invalidate: F,
}
impl<M: Any, F: Fn()> Observe for Observer<M, F> {
    fn active(&self) -> &Cell<bool> {
        &self.active
    }
    fn metadata(&self) -> &dyn Any {
        &self.metadata
    }
    fn invalidate(&self) {
        (self.invalidate)();
    }
}
struct SourceInner {
    id: u64,
    observers: RefCell<BTreeMap<u64, Weak<dyn Observe>>>,
}

/// A dependency identity with no scheduling policy of its own.
#[derive(Clone)]
pub struct DependencySource(Rc<SourceInner>);
impl Default for DependencySource {
    fn default() -> Self {
        Self(Rc::new(SourceInner {
            id: next_id(),
            observers: RefCell::new(BTreeMap::new()),
        }))
    }
}
impl DependencySource {
    #[must_use]
    pub fn id(&self) -> u64 {
        self.0.id
    }

    /// The returned token owns the edge. Metadata is diagnostic identity only.
    pub fn subscribe(&self, metadata: impl Any, invalidate: impl Fn() + 'static) -> Subscription {
        let observer = SubscriptionObserver::new(metadata, invalidate);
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
        let observers: Vec<_> = self
            .0
            .observers
            .borrow()
            .values()
            .filter_map(Weak::upgrade)
            .collect();
        let mut failures = Vec::new();
        for observer in observers {
            if observer.active().get()
                && let Err(panic) = catch_unwind(AssertUnwindSafe(|| observer.invalidate()))
            {
                failures.push(panic);
            }
        }
        failures
    }

    pub fn subscriber_count(&self) -> usize {
        self.0.observers.borrow().len()
    }

    /// Returns only live subscriber metadata of the requested host-owned type.
    pub fn subscribers<T: Any + Clone>(&self) -> Vec<T> {
        let observers: Vec<_> = self
            .0
            .observers
            .borrow()
            .values()
            .filter_map(Weak::upgrade)
            .collect();
        observers
            .into_iter()
            .filter(|observer| observer.active().get())
            .filter_map(|observer| observer.metadata().downcast_ref::<T>().cloned())
            .collect()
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
    pub(crate) fn new(metadata: impl Any, invalidate: impl Fn() + 'static) -> Self {
        Self(Rc::new(Observer {
            active: Cell::new(true),
            metadata,
            invalidate,
        }))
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
        self.0.active().set(false);
    }
}
pub(crate) struct SourceRegistration {
    id: u64,
    source: Weak<SourceInner>,
}
impl Drop for SourceRegistration {
    fn drop(&mut self) {
        if let Some(source) = self.source.upgrade() {
            source.observers.borrow_mut().remove(&self.id);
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
    Context(Rc<crate::context::TrackerInner>, crate::context::ConsumerId),
    Callback(Rc<dyn Fn(DependencySource)>),
}
impl Collector {
    fn collect(&self, source: DependencySource) {
        match self {
            Self::Ignore => {}
            Self::Context(tracker, consumer) => tracker.record_source(*consumer, source),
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

    /// Records reads as dependencies of `consumer` in `tracker`.
    pub(crate) fn enter_context(
        tracker: Rc<crate::context::TrackerInner>,
        consumer: crate::context::ConsumerId,
    ) -> Self {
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
    source: DependencySource,
}
impl<T> ReactiveCell<T> {
    pub fn new(value: T) -> Self {
        Self {
            value: RefCell::new(value),
            source: DependencySource::default(),
        }
    }
    pub fn borrow(&self) -> Ref<'_, T> {
        self.value.borrow()
    }
    pub fn borrow_mut(&self) -> RefMut<'_, T> {
        self.value.borrow_mut()
    }
    pub fn source(&self) -> &DependencySource {
        &self.source
    }
}
