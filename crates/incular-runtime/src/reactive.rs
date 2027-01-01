//! Additional reactive primitives built on top of the runtime's retained
//! element dependency queue.
//!
//! `Signal` remains the inexpensive direct `Signal -> Element` path.  The
//! primitives in this module add graph nodes only when an application opts in
//! to derived values or external work:
//!
//! * [`Memo`] caches an expensive derived value and only propagates changes in
//!   its result.
//! * [`Effect`] runs an owner-mounted side effect after a reactive dependency
//!   changes.
//! * [`Action`] owns an explicitly dispatched asynchronous operation and its
//!   UI-observable state.

use std::{
    any::Any,
    cell::{Cell, RefCell},
    future::Future,
    panic::{AssertUnwindSafe, Location, catch_unwind},
    rc::{Rc, Weak},
};

use incular_core::ConsumerId;
use incular_widgets::internal::ElementId;
use smallvec::SmallVec;

use super::tasks::{BoxFuture, MaybeSend};
use super::{
    BuildScope, Dependency, OwnerElements, ReactiveNode, ReactiveNodeId, ReactiveQueue,
    ReactiveRootId, Signal, TaskFailure, TaskHandle, TrackedDependency,
};

/// How code that runs for one root reaches its runtime. The runtime makes one
/// for all its builders and installs it in the widget tree, so that builders
/// below the registered ones reach the reactive graph too. Every memo and
/// effect keeps it, so it is shared: a copy of the task handles would count
/// references that other threads count too.
pub(crate) struct ReactiveBinding {
    pub(crate) root: ReactiveRootId,
    pub(crate) queue: Weak<RefCell<ReactiveQueue>>,
    spawner: super::tasks::RuntimeSpawner,
    owner_scope: super::tasks::TaskScope,
}

impl ReactiveBinding {
    pub(crate) fn new(
        queue: &Rc<RefCell<ReactiveQueue>>,
        spawner: super::tasks::RuntimeSpawner,
        owner_scope: super::tasks::TaskScope,
    ) -> Rc<Self> {
        Rc::new(Self {
            root: queue.borrow().root,
            queue: Rc::downgrade(queue),
            spawner,
            owner_scope,
        })
    }
}

fn nested_binding() -> Option<Rc<ReactiveBinding>> {
    let (_, host) = incular_core::active_build()?;
    host?.downcast().ok()
}

struct TrackingScope {
    binding: Rc<ReactiveBinding>,
    node: Rc<dyn ReactiveNode>,
}

thread_local! {
    static TRACKING_STACK: RefCell<Vec<TrackingScope>> = const { RefCell::new(Vec::new()) };
    /// Advances when a source that a memo or effect read changes, and with
    /// each flush. A memo checked at the current number is up to date, however
    /// deep the chain of memos below it.
    static SOURCE_CHANGES: Cell<u64> = const { Cell::new(1) };
    /// The number of the latest flush.
    static FLUSH: Cell<u64> = const { Cell::new(0) };
    /// A change runs in [`untracked`].
    static UNTRACKED: Cell<bool> = const { Cell::new(false) };
}

/// Starts a pass over the queued nodes of one root.
pub(super) fn begin_flush() {
    FLUSH.set(FLUSH.get() + 1);
    SOURCE_CHANGES.set(SOURCE_CHANGES.get() + 1);
}

fn current_binding() -> Option<Rc<ReactiveBinding>> {
    TRACKING_STACK
        .with(|stack| stack.borrow().last().map(|scope| scope.binding.clone()))
        .or_else(|| {
            super::BUILD_SCOPE
                .with(|scope| scope.borrow().as_ref().map(|scope| scope.binding.clone()))
        })
        .or_else(nested_binding)
}

/// The spawner of the runtime whose builder or effect runs.
pub(super) fn current_spawner() -> Option<super::tasks::RuntimeSpawner> {
    Some(current_binding()?.spawner.clone())
}

/// Whether a builder runs, registered or nested.
pub(super) fn is_building() -> bool {
    super::BUILD_SCOPE.with(|scope| scope.borrow().is_some())
        || incular_core::active_build().is_some()
}

/// The builder a write comes from.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum RunningBuilder {
    /// The first build of an application root, which has no element yet.
    ApplicationRoot,
    Element(ElementId),
}

/// The builder that runs, registered or nested, unless a memo it reads or a
/// painter's callback does.
pub(super) fn running_builder() -> Option<RunningBuilder> {
    if current_node().is_some() {
        return None;
    }
    if super::BUILD_SCOPE.with(|scope| scope.borrow().is_some()) {
        return Some(
            current_element().map_or(RunningBuilder::ApplicationRoot, RunningBuilder::Element),
        );
    }
    building_element().map(RunningBuilder::Element)
}

/// Where a builder that runs now starts the work it owns.
pub(crate) fn current_task_owner() -> Option<(
    ReactiveRootId,
    super::tasks::RuntimeSpawner,
    super::tasks::TaskScope,
)> {
    let binding = current_binding()?;
    Some((
        binding.root,
        binding.spawner.clone(),
        binding.owner_scope.clone(),
    ))
}

/// Debug-only identity of an actual builder evaluation, excluding dependency
/// effects, painter callbacks, and memo/effect computations.
#[cfg(debug_assertions)]
pub(super) fn signal_creation_scope()
-> Option<(Rc<ReactiveBinding>, super::build_warnings::Owner, u64)> {
    use super::build_warnings::{Owner, registered_build};
    if TRACKING_STACK
        .try_with(|stack| {
            stack
                .try_borrow()
                .ok()
                .is_none_or(|stack| !stack.is_empty())
        })
        .ok()?
        || UNTRACKED.try_with(Cell::get).ok()?
    {
        return None;
    }
    let registered = registered_build().and_then(|epoch| {
        super::BUILD_SCOPE
            .try_with(|scope| {
                let scope = scope.try_borrow().ok()?;
                let scope = scope.as_ref()?;
                Some((
                    scope.binding.clone(),
                    scope.element.map_or(Owner::InitialRoot, Owner::Registered),
                    epoch,
                ))
            })
            .ok()
            .flatten()
    });
    if let Some((consumer, host)) = incular_core::active_build() {
        let nested = host.and_then(|host| host.downcast::<ReactiveBinding>().ok());
        // An independently constructed application can run its root while
        // an outer application's widget context is active.
        if registered.as_ref().is_some_and(|(binding, _, _)| {
            nested
                .as_ref()
                .is_none_or(|inner| inner.root != binding.root)
        }) {
            return registered;
        }
        let (element, epoch) = incular_widgets::internal::building_epoch(consumer)?;
        return Some((nested?, Owner::Nested(element), epoch));
    }
    registered
}

fn current_element() -> Option<ElementId> {
    super::BUILD_SCOPE.with(|scope| scope.borrow().as_ref().and_then(|scope| scope.element))
}

/// The element whose builder runs, registered or nested.
fn building_element() -> Option<ElementId> {
    if super::BUILD_SCOPE.with(|scope| scope.borrow().is_some()) {
        return current_element();
    }
    let (consumer, _) = incular_core::active_build()?;
    incular_widgets::internal::building_element(consumer)
}

/// Whether the running builder or reactive computation observes `source`.
/// False while the thread's storage is being destroyed.
fn observed_by_current(source: &incular_core::reactivity::DependencySource) -> bool {
    let node = TRACKING_STACK.try_with(|stack| {
        let stack = stack.borrow();
        stack
            .last()
            .map(|scope| (scope.binding.root, scope.node.id()))
    });
    match node {
        Err(_) => return false,
        Ok(Some(node)) => {
            return source
                .subscribers::<(ReactiveRootId, ReactiveNodeId)>()
                .contains(&node);
        }
        Ok(None) => {}
    }
    let scope = super::BUILD_SCOPE.try_with(|scope| {
        let scope = scope.borrow();
        scope
            .as_ref()
            .map(|scope| (scope.binding.root, scope.element))
    });
    match scope {
        Err(_) => false,
        Ok(Some((root, Some(element)))) => source
            .subscribers::<(ReactiveRootId, ElementId)>()
            .contains(&(root, element)),
        // The first build of a root keeps what it reads until it is mounted.
        Ok(Some((_, None))) => false,
        Ok(None) => incular_core::active_build()
            .is_some_and(|(consumer, _)| source.subscribers::<ConsumerId>().contains(&consumer)),
    }
}

fn current_node() -> Option<ReactiveNodeId> {
    TRACKING_STACK.with(|stack| stack.borrow().last().map(|scope| scope.node.id()))
}

/// Runs a change that reads reactive values on its way, so that an effect or
/// a build that makes the change does not depend on them. Whatever collects
/// its own reads inside, such as a memo, still does.
pub(super) fn untracked<R>(change: impl FnOnce() -> R) -> R {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            UNTRACKED.set(self.0);
        }
    }
    let _restore = Restore(UNTRACKED.replace(true));
    let _sources = incular_core::reactivity::TrackingGuard::untracked();
    change()
}

/// Records a source read against either the currently computing graph node or
/// the current retained element. This is the common hook used by `Signal` and
/// all derived reactive values.
pub(super) fn track_dependency(dependency: Rc<dyn Dependency>) {
    if UNTRACKED.get() && incular_core::reactivity::TrackingGuard::is_untracked() {
        return;
    }
    let tracking = TRACKING_STACK.with(|stack| {
        stack.borrow().last().map(|scope| {
            (
                scope.binding.root,
                scope.binding.queue.clone(),
                scope.node.clone(),
            )
        })
    });
    if let Some((root, queue, node)) = tracking {
        let id = node.id();
        let tracked = subscribe_node(dependency, root, id, Rc::downgrade(&node), queue);
        node.record_dependency(root, tracked);
        return;
    }

    super::BUILD_SCOPE.with(|scope| {
        let current = scope.borrow();
        let Some(scope) = current.as_ref() else {
            dependency.source().track();
            return;
        };
        if let Some(element) = scope.element {
            let binding = &scope.binding;
            let Some(queue) = binding.queue.upgrade() else {
                return;
            };
            if queue.borrow().follows(element, dependency.source().id()) {
                return;
            }
            let tracked =
                subscribe_element(dependency, binding.root, element, binding.queue.clone());
            queue.borrow_mut().record(element, tracked);
        } else if let Some(initial_dependencies) = &scope.initial_dependencies {
            initial_dependencies.borrow_mut().record_signal(dependency);
        }
    });
}

/// Runs `read` outside any build, memo or effect, and returns the sources it
/// read. A signal read in it does not subscribe the code that is running.
pub(super) fn collect_sources<R>(
    read: impl FnOnce() -> R,
) -> (R, Vec<incular_core::reactivity::DependencySource>) {
    struct Restore(Option<BuildScope>, Vec<TrackingScope>);
    impl Drop for Restore {
        fn drop(&mut self) {
            super::BUILD_SCOPE.set(self.0.take());
            TRACKING_STACK.set(std::mem::take(&mut self.1));
        }
    }
    let _restore = Restore(super::BUILD_SCOPE.take(), TRACKING_STACK.take());
    let sources = Rc::new(RefCell::new(Vec::new()));
    let collected = sources.clone();
    let _tracking = incular_core::reactivity::TrackingGuard::enter(move |source| {
        collected.borrow_mut().push(source);
    });
    let result = read();
    let sources = sources.take();
    (result, sources)
}

/// Records a read when dropped. A memo brings itself up to date before its
/// reader subscribes: the change it announces while doing so is the one being
/// read, and must not invalidate that reader again. The read still counts if
/// the computation panics, so an error widget recovers with the next change.
struct TrackOnDrop(Option<Rc<dyn Dependency>>);

impl Drop for TrackOnDrop {
    fn drop(&mut self) {
        if let Some(dependency) = self.0.take() {
            track_dependency(dependency);
        }
    }
}

struct TrackingGuard;

impl Drop for TrackingGuard {
    fn drop(&mut self) {
        TRACKING_STACK.with(|stack| {
            stack.borrow_mut().pop();
        });
    }
}

fn with_tracking<R>(
    binding: Rc<ReactiveBinding>,
    node: Rc<dyn ReactiveNode>,
    compute: impl FnOnce() -> R,
) -> R {
    TRACKING_STACK.with(|stack| {
        stack.borrow_mut().push(TrackingScope { binding, node });
    });
    let guard = TrackingGuard;
    let _sources = incular_core::reactivity::TrackingGuard::enter(track_source);
    let result = compute();
    drop(guard);
    result
}

/// One value for each root that uses a node. Almost every node has a single
/// root, which is kept in place.
struct RootMap<V>(SmallVec<[(ReactiveRootId, V); 1]>);

impl<V> Default for RootMap<V> {
    fn default() -> Self {
        Self(SmallVec::new())
    }
}

impl<V> RootMap<V> {
    fn get(&self, root: &ReactiveRootId) -> Option<&V> {
        let entry = self.0.iter().find(|(known, _)| known == root);
        entry.map(|(_, value)| value)
    }

    fn get_mut(&mut self, root: &ReactiveRootId) -> Option<&mut V> {
        let entry = self.0.iter_mut().find(|(known, _)| known == root);
        entry.map(|(_, value)| value)
    }

    fn get_or_default(&mut self, root: ReactiveRootId) -> &mut V
    where
        V: Default,
    {
        let index = self.0.iter().position(|(known, _)| *known == root);
        let index = index.unwrap_or_else(|| {
            self.0.push((root, V::default()));
            self.0.len() - 1
        });
        &mut self.0[index].1
    }

    fn contains_key(&self, root: &ReactiveRootId) -> bool {
        self.get(root).is_some()
    }

    fn insert(&mut self, root: ReactiveRootId, value: V) {
        if let Some(known) = self.get_mut(&root) {
            *known = value;
        } else {
            self.0.push((root, value));
        }
    }

    fn remove(&mut self, root: &ReactiveRootId) -> Option<V> {
        let index = self.0.iter().position(|(known, _)| known == root)?;
        Some(self.0.remove(index).1)
    }

    fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    fn keys(&self) -> impl Iterator<Item = &ReactiveRootId> {
        self.0.iter().map(|(root, _)| root)
    }

    fn values(&self) -> impl Iterator<Item = &V> {
        self.0.iter().map(|(_, value)| value)
    }

    fn values_mut(&mut self) -> impl Iterator<Item = &mut V> {
        self.0.iter_mut().map(|(_, value)| value)
    }
}

/// What a memo or effect read last, in order. Every root that keeps the node
/// has subscriptions of its own, so it stays current when another one closes.
#[derive(Default)]
struct Sources(RefCell<RootMap<Vec<TrackedDependency>>>);

impl Sources {
    fn record(&self, root: ReactiveRootId, dependency: TrackedDependency) {
        let mut roots = self.0.borrow_mut();
        let entries = roots.get_or_default(root);
        if !entries
            .iter()
            .any(|known| known.source_id == dependency.source_id)
        {
            entries.push(dependency);
        }
    }

    /// Drops a root's subscriptions but keeps its buffer for the next run.
    fn clear(&self, root: ReactiveRootId) {
        if let Some(entries) = self.0.borrow_mut().get_mut(&root) {
            entries.clear();
        }
    }

    fn clear_all(&self) {
        self.0.borrow_mut().values_mut().for_each(Vec::clear);
    }

    fn remove(&self, root: ReactiveRootId) {
        self.0.borrow_mut().remove(&root);
    }

    /// Subscribes the root of `to` to what `from` follows, for `node`.
    fn follow(
        &self,
        from: ReactiveRootId,
        to: &Rc<ReactiveBinding>,
        id: ReactiveNodeId,
        node: &Weak<dyn ReactiveNode>,
    ) {
        let dependencies: Vec<_> = self
            .0
            .borrow()
            .get(&from)
            .map(|entries| entries.iter().map(TrackedDependency::dependency).collect())
            .unwrap_or_default();
        let entries = dependencies
            .into_iter()
            .map(|dependency| {
                dependency.follow_in(to);
                subscribe_node(dependency, to.root, id, node.clone(), to.queue.clone())
            })
            .collect();
        self.0.borrow_mut().insert(to.root, entries);
    }

    /// Brings the memos read in `root` up to date, in the order they were read
    /// and only until one changed: a later one may be read no more. A memo that
    /// changes marks its reader through `dirty`, which is the answer.
    fn refresh(&self, root: ReactiveRootId, dirty: &Cell<bool>) -> bool {
        let mut index = 0;
        while !dirty.get() {
            let Some(source) = self
                .0
                .borrow()
                .get(&root)
                .and_then(|entries| entries.get(index))
                .map(|entry| entry.dependency.clone())
            else {
                return false;
            };
            if let Some(source) = source.upgrade() {
                source.refresh();
            }
            index += 1;
        }
        true
    }
}

impl TrackedDependency {
    /// What this subscribes to, or just its source if the value is gone.
    fn dependency(&self) -> Rc<dyn Dependency> {
        self.dependency
            .upgrade()
            .unwrap_or_else(|| Rc::new(SourceDependency(self.source.clone())))
    }
}

struct SourceDependency(incular_core::reactivity::DependencySource);
impl Dependency for SourceDependency {
    fn source(&self) -> &incular_core::reactivity::DependencySource {
        &self.0
    }
}
pub(super) fn track_source(source: incular_core::reactivity::DependencySource) {
    track_dependency(Rc::new(SourceDependency(source)));
}

pub(super) fn subscribe_element(
    dependency: Rc<dyn Dependency>,
    root: ReactiveRootId,
    element: ElementId,
    queue: Weak<RefCell<ReactiveQueue>>,
) -> TrackedDependency {
    if let Some(queue) = queue.upgrade() {
        dependency.prepare_subscription(&queue);
    }
    #[cfg(feature = "devtools")]
    let weak = Rc::downgrade(&dependency);
    let source = dependency.source().clone();
    #[cfg(feature = "devtools")]
    let callback_source = weak.clone();
    let is_signal = dependency.is_signal();
    let skips_current = dependency.skips_current_consumer();
    let subscription = source.subscribe((root, element), move || {
        if skips_current
            && current_element() == Some(element)
            && current_binding().is_some_and(|binding| binding.root == root)
        {
            return;
        }
        if let Some(queue) = queue.upgrade() {
            let mut queue = queue.borrow_mut();
            let newly_queued = queue.enqueue(element);
            if is_signal && newly_queued {
                super::scheduler_counters::DEPENDENTS_ENQUEUED
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }
            #[cfg(feature = "devtools")]
            {
                if super::environment::DEV_TASK_COMPLETION.with(Cell::get) {
                    queue.note_cause(
                        element,
                        incular_widgets::internal::InvalidationCause::TaskCompletion,
                    );
                }
                if let Some(cause) = callback_source
                    .upgrade()
                    .and_then(|dependency| dependency.cause())
                {
                    queue.note_cause(element, cause);
                }
            }
        }
    });
    TrackedDependency {
        source_id: dependency.source().id(),
        source: dependency.source().clone(),
        dependency: Rc::downgrade(&dependency),
        _subscription: subscription,
    }
}

fn subscribe_node(
    dependency: Rc<dyn Dependency>,
    root: ReactiveRootId,
    id: ReactiveNodeId,
    node: Weak<dyn ReactiveNode>,
    queue: Weak<RefCell<ReactiveQueue>>,
) -> TrackedDependency {
    if let Some(queue) = queue.upgrade() {
        dependency.prepare_subscription(&queue);
        queue.borrow_mut().register_node(id, node.clone());
    }
    let skips_current = dependency.skips_current_consumer();
    let subscription = dependency.source().subscribe((root, id), move || {
        if skips_current && current_node() == Some(id) {
            return;
        }
        if let (Some(queue), Some(live)) = (queue.upgrade(), node.upgrade()) {
            // A memo's change follows from one that was counted already.
            if !skips_current {
                SOURCE_CHANGES.set(SOURCE_CHANGES.get() + 1);
            }
            live.mark_dirty();
            ReactiveQueue::enqueue_node(&queue, id, node.clone());
        }
    });
    TrackedDependency {
        source_id: dependency.source().id(),
        source: dependency.source().clone(),
        dependency: Rc::downgrade(&dependency),
        _subscription: subscription,
    }
}

/// A [`Memo`] was read while its own computation was running, so it depends
/// on itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MemoCycleError;

impl std::fmt::Display for MemoCycleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("reactive memo dependency cycle")
    }
}

impl std::error::Error for MemoCycleError {}

struct BoolGuard<'a>(&'a Cell<bool>);

impl Drop for BoolGuard<'_> {
    fn drop(&mut self) {
        self.0.set(false);
    }
}

struct MemoInner<T> {
    id: ReactiveNodeId,
    value: RefCell<Option<T>>,
    compute: RefCell<Box<dyn FnMut() -> T>>,
    dirty: Cell<bool>,
    evaluating: Cell<bool>,
    /// The [`SOURCE_CHANGES`] at which the value was last known to be current.
    verified: Cell<u64>,
    /// The [`SOURCE_CHANGES`] at which the readers were last asked to check
    /// this memo.
    forwarded: Cell<u64>,
    runtime: RefCell<RootMap<Rc<ReactiveBinding>>>,
    sources: Sources,
    self_ref: RefCell<Weak<MemoInner<T>>>,
    source: incular_core::reactivity::DependencySource,
}

impl<T> Drop for MemoInner<T> {
    /// A builder can create a memo, read it and drop it. The builder then
    /// depends on what the memo read, as nothing else would tell it.
    fn drop(&mut self) {
        let sources = std::mem::take(self.sources.0.get_mut());
        if sources.is_empty() || !observed_by_current(&self.source) {
            return;
        }
        for tracked in sources.values().flatten() {
            track_dependency(tracked.dependency());
        }
    }
}

/// Marks a memo as being brought up to date, so that a read of itself is
/// found. If the computation unwinds, the old value goes too: readers failed
/// in its place, and must hear of the next value even if that is equal.
struct Evaluation<'a, T> {
    memo: &'a MemoInner<T>,
    finished: bool,
}

impl<'a, T> Evaluation<'a, T> {
    fn begin(memo: &'a MemoInner<T>) -> Result<Self, MemoCycleError> {
        // An outer evaluation already owns the flag, so it stays set on error.
        if memo.evaluating.replace(true) {
            return Err(MemoCycleError);
        }
        Ok(Self {
            memo,
            finished: false,
        })
    }

    fn finish(mut self) {
        self.finished = true;
    }
}

impl<T> Drop for Evaluation<'_, T> {
    fn drop(&mut self) {
        self.memo.evaluating.set(false);
        if !self.finished {
            self.memo.dirty.set(true);
            if let Ok(mut value) = self.memo.value.try_borrow_mut() {
                *value = None;
            }
        }
    }
}

impl<T> MemoInner<T>
where
    T: PartialEq + 'static,
{
    fn new(compute: impl FnMut() -> T + 'static) -> Rc<Self> {
        let inner = Rc::new(Self {
            id: super::NEXT_REACTIVE_NODE.next(),
            value: RefCell::new(None),
            compute: RefCell::new(Box::new(compute)),
            dirty: Cell::new(true),
            evaluating: Cell::new(false),
            verified: Cell::new(0),
            forwarded: Cell::new(0),
            runtime: RefCell::default(),
            sources: Sources::default(),
            self_ref: RefCell::new(Weak::new()),
            source: incular_core::reactivity::DependencySource::default(),
        });
        *inner.self_ref.borrow_mut() = Rc::downgrade(&inner);
        inner
    }

    fn ensure_fresh(self: &Rc<Self>) -> Result<(), MemoCycleError> {
        self.ensure_fresh_in(current_binding())
    }

    /// Recomputes the value if one of its sources changed. A memo among them
    /// is brought up to date first, as it hears of a write before its readers.
    fn ensure_fresh_in(
        self: &Rc<Self>,
        current: Option<Rc<ReactiveBinding>>,
    ) -> Result<(), MemoCycleError> {
        let bound = match &current {
            Some(binding) => self.follow(binding).then_some(binding.root),
            None => self.runtime.borrow().keys().next().copied(),
        };
        let changes = SOURCE_CHANGES.get();
        if bound.is_some() && !self.dirty.get() && self.verified.get() == changes {
            return Ok(());
        }
        let evaluation = Evaluation::begin(self)?;
        // Nothing would tell an unbound memo that its value is old.
        let stale = bound.is_none_or(|root| self.sources.refresh(root, &self.dirty));
        let changed = stale && self.recompute(current);
        self.verified.set(changes);
        evaluation.finish();
        if changed {
            self.notify_dependents();
        }
        Ok(())
    }

    /// Computes the value and tells whether it changed.
    fn recompute(self: &Rc<Self>, current: Option<Rc<ReactiveBinding>>) -> bool {
        let _read_only = incular_core::reactivity::ReadOnlyGuard::enter();
        let previous = self.value.take();
        // Until there is a value again, a read of this memo is a cycle.
        self.dirty.set(true);
        let binding = current.or_else(|| self.runtime.borrow().values().next().cloned());
        let value = if let Some(binding) = &binding {
            self.sources.clear(binding.root);
            // Bound before it computes: if that fails, a change of what it
            // read until then tries again.
            self.runtime
                .borrow_mut()
                .insert(binding.root, binding.clone());
            let node: Rc<dyn ReactiveNode> = self.clone();
            with_tracking(binding.clone(), node, || (self.compute.borrow_mut())())
        } else {
            (self.compute.borrow_mut())()
        };
        let changed = previous.as_ref() != Some(&value);
        self.value.replace(Some(value));
        self.dirty.set(false);
        if let Some(binding) = binding {
            // A shared memo has one value, so every root must observe the same
            // newly selected branch. Refresh other roots without recomputing.
            let others: Vec<_> = self
                .runtime
                .borrow()
                .values()
                .filter(|other| other.root != binding.root)
                .cloned()
                .collect();
            for other in &others {
                self.sources
                    .follow(binding.root, other, self.id, &self.node());
            }
        }
        changed
    }

    fn notify_dependents(&self) {
        self.source.notify();
    }

    fn read<R>(&self, read: impl FnOnce(&T) -> R) -> R {
        let value = self.value.borrow();
        read(
            value
                .as_ref()
                .expect("memo value initialized after evaluation"),
        )
    }

    fn node(&self) -> Weak<dyn ReactiveNode> {
        self.self_ref.borrow().clone()
    }

    /// Whether the memo is bound to the root of `binding`, which it becomes
    /// here if another root has its value and sources already.
    fn follow(&self, binding: &Rc<ReactiveBinding>) -> bool {
        let from = {
            let mut runtime = self.runtime.borrow_mut();
            if runtime.contains_key(&binding.root) {
                return true;
            }
            let Some(&from) = runtime.keys().next() else {
                return false;
            };
            runtime.insert(binding.root, binding.clone());
            from
        };
        self.sources.follow(from, binding, self.id, &self.node());
        true
    }

    fn dispose_root(&self, root: ReactiveRootId) {
        self.sources.remove(root);
        self.runtime.borrow_mut().remove(&root);
        if self.runtime.borrow().is_empty() {
            self.dirty.set(true);
        }
    }

    /// Whether a reader can learn only from the value whether it is due. The
    /// readers that are due anyway read the memo themselves, or no longer do:
    /// a builder that guards the read with the same signal must not have the
    /// memo computed behind the guard's back. Memos and effects in `root` are
    /// queued to decide for themselves.
    fn is_awaited(&self, binding: &ReactiveBinding, is_dirty: &dyn Fn(ConsumerId) -> bool) -> bool {
        let Some(queue) = binding.queue.upgrade() else {
            return false;
        };
        // Once per change is enough, and ends at a cycle.
        let changes = SOURCE_CHANGES.get();
        let forward = self.forwarded.replace(changes) != changes;
        let mut awaited = false;
        self.source.visit_subscribers(|reader: &dyn Any| {
            if let Some((root, id)) = reader.downcast_ref::<(ReactiveRootId, ReactiveNodeId)>() {
                // The queue of another root has this memo too.
                if forward && *root == binding.root {
                    queue.borrow_mut().queue_node(*id);
                }
            } else if let Some((root, element)) =
                reader.downcast_ref::<(ReactiveRootId, ElementId)>()
            {
                awaited |= *root != binding.root || !queue.borrow().queued.contains(element);
            } else if let Some(consumer) = reader.downcast_ref::<ConsumerId>() {
                awaited |= !is_dirty(*consumer);
            } else {
                awaited = true;
            }
        });
        awaited
    }
}

impl<T> ReactiveNode for MemoInner<T>
where
    T: PartialEq + 'static,
{
    fn id(&self) -> ReactiveNodeId {
        self.id
    }

    fn mark_dirty(&self) {
        self.dirty.set(true);
    }

    fn run(&self, root: ReactiveRootId, is_dirty: &dyn Fn(ConsumerId) -> bool) {
        let Some(this) = self.self_ref.borrow().upgrade() else {
            return;
        };
        let Some(binding) = self.runtime.borrow().get(&root).cloned() else {
            return;
        };
        if self.source.subscriber_count() == 0 {
            // The next read binds it again.
            self.dispose_root(root);
            return;
        }
        if !self.is_awaited(&binding, is_dirty) {
            return;
        }
        // No error boundary is around this. If the computation fails, let the
        // readers run into that themselves, within theirs.
        let fresh = catch_unwind(AssertUnwindSafe(|| this.ensure_fresh_in(Some(binding))));
        if !matches!(fresh, Ok(Ok(()))) {
            self.notify_dependents();
        }
    }

    fn record_dependency(&self, root: ReactiveRootId, dependency: TrackedDependency) {
        self.sources.record(root, dependency);
    }

    fn dispose(&self, root: ReactiveRootId) {
        self.dispose_root(root);
    }
}

impl<T: PartialEq + 'static> Dependency for MemoInner<T> {
    fn skips_current_consumer(&self) -> bool {
        true
    }
    fn source(&self) -> &incular_core::reactivity::DependencySource {
        &self.source
    }
    fn refresh(&self) {
        if let Some(this) = self.self_ref.borrow().upgrade() {
            // In a cycle, the computation that closed it handled the error.
            let _ = this.ensure_fresh();
        }
    }
    fn follow_in(&self, binding: &Rc<ReactiveBinding>) {
        self.follow(binding);
    }
    fn prepare_subscription(&self, queue: &Rc<RefCell<ReactiveQueue>>) {
        queue.borrow_mut().register_node(self.id, self.node());
    }
}

/// A lazily evaluated, cached value derived from one or more [`super::Signal`]s
/// or other reactive values.
#[derive(Clone)]
pub struct Memo<T> {
    inner: Rc<MemoInner<T>>,
}

impl<T> Memo<T>
where
    T: PartialEq + 'static,
{
    /// Creates a memo. The function is not evaluated until the memo is read.
    /// Reads outside a runtime evaluate directly until a runtime owns its
    /// subscriptions; this avoids caching a value with no invalidation owner.
    #[must_use]
    pub fn new(compute: impl Fn() -> T + 'static) -> Self {
        Self {
            inner: MemoInner::new(compute),
        }
    }
}

impl<T> Memo<T>
where
    T: Clone + PartialEq + 'static,
{
    /// Reads the current value and subscribes the current builder or reactive
    /// computation to this memo.
    ///
    /// # Panics
    ///
    /// Panics if the memo's computation reads the memo itself (a dependency
    /// cycle); use [`Self::try_get`] to get an error instead.
    pub fn get(&self) -> T {
        self.try_get().unwrap_or_else(|error| panic!("{error}"))
    }

    /// [`Self::get`] returning an error instead of panicking.
    ///
    /// # Errors
    ///
    /// [`MemoCycleError`] if the memo's computation reads the memo itself.
    pub fn try_get(&self) -> Result<T, MemoCycleError> {
        self.try_with(T::clone)
    }

    /// Reads the value without subscribing the current builder. The memo's
    /// own source dependencies remain tracked when it needs evaluation.
    ///
    /// # Panics
    ///
    /// Panics on a dependency cycle, as [`Self::get`]; use
    /// [`Self::try_get_untracked`] to get an error instead.
    pub fn get_untracked(&self) -> T {
        self.try_get_untracked()
            .unwrap_or_else(|error| panic!("{error}"))
    }

    /// [`Self::get_untracked`] returning an error instead of panicking.
    ///
    /// # Errors
    ///
    /// [`MemoCycleError`] if the memo's computation reads the memo itself.
    pub fn try_get_untracked(&self) -> Result<T, MemoCycleError> {
        self.try_with_untracked(T::clone)
    }

    /// Reads by reference after ensuring that the memo is current.
    ///
    /// # Panics
    ///
    /// Panics on a dependency cycle, as [`Self::get`]; use [`Self::try_with`]
    /// to get an error instead.
    pub fn with<R>(&self, read: impl FnOnce(&T) -> R) -> R {
        self.try_with(read)
            .unwrap_or_else(|error| panic!("{error}"))
    }

    /// [`Self::with`] returning an error instead of panicking.
    ///
    /// # Errors
    ///
    /// [`MemoCycleError`] if the memo's computation reads the memo itself.
    pub fn try_with<R>(&self, read: impl FnOnce(&T) -> R) -> Result<R, MemoCycleError> {
        let track = TrackOnDrop(Some(self.inner.clone()));
        let fresh = self.inner.ensure_fresh();
        drop(track);
        fresh?;
        Ok(self.inner.read(read))
    }

    /// Reference-based untracked read.
    ///
    /// # Panics
    ///
    /// Panics on a dependency cycle, as [`Self::get`]; use
    /// [`Self::try_with_untracked`] to get an error instead.
    pub fn with_untracked<R>(&self, read: impl FnOnce(&T) -> R) -> R {
        self.try_with_untracked(read)
            .unwrap_or_else(|error| panic!("{error}"))
    }

    /// [`Self::with_untracked`] returning an error instead of panicking.
    ///
    /// # Errors
    ///
    /// [`MemoCycleError`] if the memo's computation reads the memo itself.
    pub fn try_with_untracked<R>(&self, read: impl FnOnce(&T) -> R) -> Result<R, MemoCycleError> {
        self.inner.ensure_fresh()?;
        Ok(self.inner.read(read))
    }

    #[must_use]
    pub fn dependent_count(&self) -> usize {
        self.inner.source.subscriber_count()
    }
}

/// Who keeps an effect mounted in one root.
struct EffectMount {
    binding: Rc<ReactiveBinding>,
    /// Mounted by code without an element of its own, such as the first build
    /// of an application root: the effect lasts as long as the runtime.
    runtime: bool,
    /// Elements whose builders mounted the effect. It ends with the last one.
    elements: OwnerElements,
}

struct EffectInner {
    id: ReactiveNodeId,
    callback: RefCell<Box<dyn FnMut()>>,
    created: &'static Location<'static>,
    dirty: Cell<bool>,
    running: Cell<bool>,
    /// Whether a mount outside a build was reported.
    reported: Cell<bool>,
    /// The flush that ran the effect last, and how often it did.
    runs: Cell<(u64, u32)>,
    /// Every root that mounted the effect. Each hears of its changes, and the
    /// first one to draw a frame runs it.
    mounts: RefCell<RootMap<EffectMount>>,
    sources: Sources,
    self_ref: RefCell<Weak<EffectInner>>,
}

impl EffectInner {
    /// An effect that writes what it reads settles in a few runs, or never.
    const MAX_RUNS_PER_FLUSH: u32 = 100;

    fn new(callback: impl FnMut() + 'static, created: &'static Location<'static>) -> Rc<Self> {
        let inner = Rc::new(Self {
            id: super::NEXT_REACTIVE_NODE.next(),
            callback: RefCell::new(Box::new(callback)),
            created,
            dirty: Cell::new(false),
            running: Cell::new(false),
            reported: Cell::new(false),
            runs: Cell::new((0, 0)),
            mounts: RefCell::default(),
            sources: Sources::default(),
            self_ref: RefCell::new(Weak::new()),
        });
        *inner.self_ref.borrow_mut() = Rc::downgrade(&inner);
        inner
    }

    fn node(&self) -> Weak<dyn ReactiveNode> {
        self.self_ref.borrow().clone()
    }

    fn mount(&self, binding: Rc<ReactiveBinding>, queue: &Rc<RefCell<ReactiveQueue>>) {
        let root = binding.root;
        let from = {
            let mounts = self.mounts.borrow();
            if mounts.contains_key(&root) {
                return;
            }
            mounts.keys().next().copied()
        };
        if let Some(from) = from {
            self.sources.follow(from, &binding, self.id, &self.node());
        } else {
            self.dirty.set(true);
        }
        self.mounts.borrow_mut().insert(
            root,
            EffectMount {
                binding,
                runtime: false,
                elements: OwnerElements::new(),
            },
        );
        if self.dirty.get() {
            ReactiveQueue::enqueue_node(queue, self.id, self.node());
        } else {
            queue.borrow_mut().register_node(self.id, self.node());
        }
    }

    fn add_owner(
        &self,
        root: ReactiveRootId,
        queue: &RefCell<ReactiveQueue>,
        owner: Option<ElementId>,
    ) {
        let mut mounts = self.mounts.borrow_mut();
        let Some(mount) = mounts.get_mut(&root) else {
            return;
        };
        let Some(element) = owner else {
            mount.runtime = true;
            return;
        };
        if mount.elements.contains(&element) {
            return;
        }
        mount.elements.push(element);
        queue.borrow_mut().own_node(element, self.id);
    }

    /// Counts a run in this flush. An effect that keeps queueing itself is
    /// reported and left alone until something else changes a source.
    fn may_run(&self) -> bool {
        let flush = FLUSH.get();
        let (last, runs) = self.runs.get();
        let runs = if last == flush {
            runs.saturating_add(1)
        } else {
            1
        };
        self.runs.set((flush, runs));
        if runs == Self::MAX_RUNS_PER_FLUSH + 1 {
            incular_core::FlutterError::report_error(
                &incular_core::FlutterErrorDetails::new(format!(
                    "The effect created at {} ran {} times in one frame, because each run \
                     changes a value that the effect reads. It was stopped for this frame. Use \
                     `Signal::set` or `Signal::update_if_changed` to write a value the effect \
                     reads, as `Signal::update` always counts as a change, or read it with \
                     `Signal::get_untracked`.",
                    self.created,
                    Self::MAX_RUNS_PER_FLUSH
                ))
                .library("incular runtime"),
            );
        }
        runs <= Self::MAX_RUNS_PER_FLUSH
    }
}

impl ReactiveNode for EffectInner {
    fn owner_elements(&self, root: ReactiveRootId) -> Option<OwnerElements> {
        let mounts = self.mounts.borrow();
        let mount = mounts.get(&root)?;
        (!mount.runtime && !mount.elements.is_empty()).then(|| mount.elements.clone())
    }
    fn release_owner(&self, root: ReactiveRootId, element: ElementId) -> bool {
        let mut mounts = self.mounts.borrow_mut();
        let Some(mount) = mounts.get_mut(&root) else {
            return false;
        };
        let Some(index) = mount.elements.iter().position(|owner| *owner == element) else {
            return false;
        };
        mount.elements.swap_remove(index);
        mount.elements.is_empty() && !mount.runtime
    }
    fn id(&self) -> ReactiveNodeId {
        self.id
    }

    fn mark_dirty(&self) {
        self.dirty.set(true);
    }

    fn run(&self, root: ReactiveRootId, _is_dirty: &dyn Fn(ConsumerId) -> bool) {
        let Some(binding) = self
            .mounts
            .borrow()
            .get(&root)
            .map(|mount| mount.binding.clone())
        else {
            return;
        };
        if self.running.replace(true) {
            return;
        }
        let _running = BoolGuard(&self.running);
        // A memo it read may have changed, or come to the same value.
        if !self.sources.refresh(root, &self.dirty) || !self.may_run() {
            return;
        }
        let Some(node) = self.self_ref.borrow().upgrade() else {
            return;
        };
        self.dirty.set(false);
        self.sources.clear_all();
        with_tracking(binding, node, || (self.callback.borrow_mut())());
        let others: Vec<_> = self
            .mounts
            .borrow()
            .values()
            .filter(|mount| mount.binding.root != root)
            .map(|mount| mount.binding.clone())
            .collect();
        for other in &others {
            self.sources.follow(root, other, self.id, &self.node());
        }
    }

    fn record_dependency(&self, root: ReactiveRootId, dependency: TrackedDependency) {
        // The callback may have disposed the effect.
        if self.mounts.borrow().contains_key(&root) {
            self.sources.record(root, dependency);
        }
    }

    fn dispose(&self, root: ReactiveRootId) {
        self.sources.remove(root);
        let mut mounts = self.mounts.borrow_mut();
        if mounts.remove(&root).is_some() && mounts.is_empty() {
            self.dirty.set(false);
        }
    }
}

/// An owner-mounted side effect. Effects never run as part of a widget build;
/// [`Effect::mount`] queues the initial run for the runtime's reactive phase.
#[derive(Clone)]
pub struct Effect {
    inner: Rc<EffectInner>,
}

impl Effect {
    /// Creates an effect that runs `callback` once it is mounted, and again
    /// after each change of what it read.
    ///
    /// Keep the handle, outside the builder that mounts it: the effect ends
    /// when its last handle is dropped, so one created in a builder never runs.
    ///
    /// The callback may write signals. To write one that it also reads, use
    /// [`Signal::set`] or [`Signal::update_if_changed`], which leave an equal
    /// value alone. An effect that still changes its own sources after 100 runs
    /// in a frame is reported and stopped for that frame.
    #[must_use]
    #[track_caller]
    pub fn new(callback: impl FnMut() + 'static) -> Self {
        Self {
            inner: EffectInner::new(callback, Location::caller()),
        }
    }

    /// Mounts this effect into the currently executing Incular builder, be it
    /// the application root or one nested below it. It is idempotent, so a
    /// stable handle can safely call this from a builder that runs again
    /// without creating duplicate effects.
    ///
    /// The effect ends when the last builder that mounted it leaves the tree,
    /// in every window: closing one of two does not stop it.
    ///
    /// Returns false outside a build, where nothing is mounted. That includes
    /// the item builders of lists and grids, which run during layout: wrap the
    /// item in a [`Builder`](incular_widgets::Builder) and mount the effect
    /// there. Debug builds report it once per effect.
    pub fn mount(&self) -> bool {
        let Some(binding) = current_binding() else {
            if cfg!(debug_assertions) && !self.inner.reported.replace(true) {
                incular_core::FlutterError::report_unhandled(
                    "incular-runtime",
                    format!(
                        "Incular error: the effect created at {} was mounted outside a build and does not run. Mount it in the closure of `Application::new` or in a `Builder`; the item builder of a list runs during layout, so wrap the item in a `Builder`.",
                        self.inner.created
                    ),
                );
            }
            return false;
        };
        let Some(queue) = binding.queue.upgrade() else {
            return false;
        };
        let root = binding.root;
        self.inner.mount(binding, &queue);
        // An effect mounted by another effect ends with that one's owners.
        let enclosing = TRACKING_STACK.with(|stack| {
            let stack = stack.borrow();
            let scope = stack.last()?;
            scope.node.owner_elements(scope.binding.root)
        });
        if let Some(elements) = enclosing {
            for element in elements {
                self.inner.add_owner(root, &queue, Some(element));
            }
        } else {
            self.inner.add_owner(root, &queue, building_element());
        }
        true
    }

    #[must_use]
    pub fn is_mounted(&self) -> bool {
        !self.inner.mounts.borrow().is_empty()
    }

    /// Ends the effect in every window that mounted it.
    pub fn dispose(&self) {
        let roots: Vec<_> = self.inner.mounts.borrow().keys().copied().collect();
        for root in roots {
            self.inner.dispose(root);
        }
    }
}

/// Error returned when an action is dispatched before it has been observed by
/// or mounted into an Incular application.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActionDispatchError {
    NotMounted,
}

/// Failure from an [`Action`] operation or from the Incular task runtime.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ActionError<E> {
    Operation(E),
    Runtime(TaskFailure),
}

/// UI-observable lifecycle state for an [`Action`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ActionState<T, E> {
    Idle,
    Loading,
    Ready(T),
    Error(ActionError<E>),
}

impl<T, E> ActionState<T, E> {
    #[must_use]
    pub const fn is_idle(&self) -> bool {
        matches!(self, Self::Idle)
    }

    #[must_use]
    pub const fn is_loading(&self) -> bool {
        matches!(self, Self::Loading)
    }

    #[must_use]
    pub const fn is_ready(&self) -> bool {
        matches!(self, Self::Ready(_))
    }

    #[must_use]
    pub const fn is_error(&self) -> bool {
        matches!(self, Self::Error(_))
    }
}

type ActionFuture<O, E> = BoxFuture<Result<O, E>>;

#[derive(Clone)]
struct ActionBinding {
    root: ReactiveRootId,
    spawner: super::tasks::RuntimeSpawner,
    owner_scope: super::tasks::TaskScope,
}

struct ActionInner<I, O, E> {
    operation: Rc<dyn Fn(I) -> ActionFuture<O, E>>,
    state: Signal<ActionState<O, E>>,
    /// One for each window that shows the action, the oldest first.
    bindings: RefCell<Vec<ActionBinding>>,
    active: RefCell<Option<TaskHandle>>,
    generation: Cell<u64>,
}

impl<I, O, E> ActionInner<I, O, E>
where
    O: Clone + 'static,
    E: Clone + 'static,
{
    /// Shows how the dispatch numbered `generation` ended, unless a later one
    /// or a cancellation replaced it.
    fn settle(&self, generation: u64, state: ActionState<O, E>) {
        if self.generation.get() != generation {
            return;
        }
        self.active.borrow_mut().take();
        self.state.update(|current| *current = state);
    }
}

impl<I, O, E> Drop for ActionInner<I, O, E> {
    fn drop(&mut self) {
        if let Some(active) = self.active.get_mut().take() {
            active.cancel();
        }
    }
}

/// An explicitly dispatched asynchronous operation with reactive lifecycle
/// state. The operation is never started merely because the action is read.
#[derive(Clone)]
pub struct Action<I, O, E> {
    inner: Rc<ActionInner<I, O, E>>,
}

impl<I, O, E> Action<I, O, E>
where
    I: 'static,
    O: Clone + Send + 'static,
    E: Clone + Send + 'static,
{
    /// Creates an action. `operation` is invoked only by [`Self::dispatch`].
    #[must_use]
    pub fn new<F, Fut>(operation: F) -> Self
    where
        F: Fn(I) -> Fut + 'static,
        Fut: Future<Output = Result<O, E>> + MaybeSend + 'static,
    {
        let operation: Rc<dyn Fn(I) -> ActionFuture<O, E>> =
            Rc::new(move |input| Box::pin(operation(input)));
        Self {
            inner: Rc::new(ActionInner {
                operation,
                state: Signal::new_framework(ActionState::Idle),
                bindings: RefCell::default(),
                active: RefCell::new(None),
                generation: Cell::new(0),
            }),
        }
    }

    fn bind_current(&self) {
        let Some(binding) = current_binding() else {
            return;
        };
        let mut bindings = self.inner.bindings.borrow_mut();
        bindings.retain(|binding| !binding.owner_scope.is_cancelled());
        if !bindings.iter().any(|known| known.root == binding.root) {
            bindings.push(ActionBinding {
                root: binding.root,
                spawner: binding.spawner.clone(),
                owner_scope: binding.owner_scope.clone(),
            });
        }
    }

    /// The first window that shows the action and is still open.
    fn open_binding(&self) -> Option<ActionBinding> {
        let mut bindings = self.inner.bindings.borrow_mut();
        bindings.retain(|binding| !binding.owner_scope.is_cancelled());
        bindings.first().cloned()
    }

    /// Mounts the action to the current builder's window without requiring a
    /// `BuildContext` argument. Reading [`Self::state`] also mounts it. An
    /// action that several windows show stays mounted until the last closes.
    ///
    /// Returns whether a window has the action mounted. Outside a build, and
    /// in the item builders of lists and grids, which run during layout, the
    /// call mounts nothing by itself.
    pub fn mount(&self) -> bool {
        self.bind_current();
        self.open_binding().is_some()
    }

    /// Returns the current state and subscribes the current builder to it.
    pub fn state(&self) -> ActionState<O, E> {
        self.bind_current();
        self.inner.state.get()
    }

    /// Returns the underlying state signal for advanced composition.
    pub fn state_signal(&self) -> Signal<ActionState<O, E>> {
        self.bind_current();
        self.inner.state.clone()
    }

    /// Dispatches the operation. A second dispatch cancels the previous
    /// operation logically; a late completion cannot overwrite the latest
    /// result.
    ///
    /// The operation runs in the first window that mounted the action and is
    /// still open. If that window closes before it completes, the state becomes
    /// [`ActionError::Runtime`] with [`TaskFailure::Cancelled`] in the others.
    ///
    /// # Errors
    ///
    /// [`ActionDispatchError::NotMounted`] if no open window has mounted it.
    pub fn dispatch(&self, input: I) -> Result<(), ActionDispatchError> {
        let binding = self.open_binding().ok_or(ActionDispatchError::NotMounted)?;
        if let Some(active) = self.inner.active.borrow_mut().take() {
            active.cancel();
        }
        let generation = self
            .inner
            .generation
            .get()
            .checked_add(1)
            .expect("action generation exhausted");
        self.inner.generation.set(generation);
        self.inner
            .state
            .update(|state| *state = ActionState::Loading);

        let operation = self.inner.operation.clone();
        let completed = Rc::downgrade(&self.inner);
        let discarded = completed.clone();
        let spawner = binding.spawner.clone();
        let handle = binding.spawner.spawn_or_discard_in(
            &binding.owner_scope,
            operation(input),
            move |result, _runtime| {
                if let Some(inner) = completed.upgrade() {
                    let state = match result {
                        Ok(Ok(value)) => ActionState::Ready(value),
                        Ok(Err(error)) => ActionState::Error(ActionError::Operation(error)),
                        Err(error) => ActionState::Error(ActionError::Runtime(error)),
                    };
                    inner.settle(generation, state);
                }
            },
            move || {
                // No builder is left to show it once the application ends.
                if spawner.is_running()
                    && let Some(inner) = discarded.upgrade()
                {
                    let cancelled = ActionError::Runtime(TaskFailure::Cancelled);
                    inner.settle(generation, ActionState::Error(cancelled));
                }
            },
        );
        *self.inner.active.borrow_mut() = Some(handle);
        Ok(())
    }

    /// Cancels the active operation and exposes a runtime cancellation error.
    pub fn cancel(&self) {
        let generation = self
            .inner
            .generation
            .get()
            .checked_add(1)
            .expect("action generation exhausted");
        self.inner.generation.set(generation);
        if let Some(active) = self.inner.active.borrow_mut().take() {
            active.cancel();
            self.inner.state.update(|state| {
                *state = ActionState::Error(ActionError::Runtime(TaskFailure::Cancelled));
            });
        }
    }
}
