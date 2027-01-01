use crate::reactive::{self, ReactiveBinding, RunningBuilder};
use crate::scheduler_counters;
use incular_config::RuntimeEnvironment;
use incular_core::fast_hash::{FastHashMap, FastHashSet, remove_rare};
use incular_core::{ConsumerId, IdGenerator};
use incular_widgets::internal::ElementId;
#[cfg(feature = "devtools")]
use incular_widgets::internal::InvalidationCause;
use incular_widgets::{FocusScopeNode, FocusScopeSubscription};
use smallvec::SmallVec;
#[cfg(feature = "devtools")]
use std::any::{Any, TypeId};
#[cfg(feature = "devtools")]
use std::cell::Cell;
use std::{
    cell::{Ref, RefCell},
    collections::VecDeque,
    rc::{Rc, Weak},
    sync::atomic::Ordering,
};

/// Truncates a Debug rendering to keep DevTools payloads bounded.
#[cfg(feature = "devtools")]
pub(crate) fn truncate_debug<T: std::fmt::Debug>(value: &T) -> String {
    let rendered = format!("{value:?}");
    if rendered.chars().count() <= 80 {
        rendered
    } else {
        let mut out: String = rendered.chars().take(77).collect();
        out.push('…');
        out
    }
}

bitflags::bitflags! {
    /// The runtime environment fields a build may depend on, and the fields a
    /// platform update changed.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub(crate) struct EnvironmentFields: u16 {
        const VIEWPORT = 1 << 0;
        const SCALE = 1 << 1;
        const BRIGHTNESS = 1 << 2;
        const TEXT_SCALE = 1 << 3;
        const SAFE_INSETS = 1 << 4;
        const VIEW_PADDING = 1 << 5;
        const VIEW_INSETS = 1 << 6;
        const LOCALE = 1 << 7;
        const DIRECTION = 1 << 8;
        /// Reduced motion or disabled animations.
        const REDUCED_MOTION = 1 << 9;
        const INPUT = 1 << 10;
        const WINDOW_FOCUS = 1 << 11;
        const HIGH_CONTRAST = 1 << 12;
        const WINDOW_OCCLUSION = 1 << 13;
        /// The remaining `MediaQueryData` accessibility and text values.
        const ACCESSIBILITY = 1 << 14;
        const SYSTEM_GESTURE_INSETS = 1 << 15;
    }
}

pub(crate) fn environment_change_mask(
    previous: &RuntimeEnvironment,
    next: &RuntimeEnvironment,
) -> EnvironmentFields {
    let mut mask = EnvironmentFields::empty();
    // Display features are view geometry and change with it.
    if previous.viewport != next.viewport
        || previous.physical_width != next.physical_width
        || previous.physical_height != next.physical_height
        || previous.display_features != next.display_features
    {
        mask |= EnvironmentFields::VIEWPORT;
    }
    if previous.scale_factor != next.scale_factor {
        mask |= EnvironmentFields::SCALE;
    }
    if previous.brightness != next.brightness {
        mask |= EnvironmentFields::BRIGHTNESS;
    }
    if previous.text_scale != next.text_scale {
        mask |= EnvironmentFields::TEXT_SCALE;
    }
    if previous.safe_insets != next.safe_insets {
        mask |= EnvironmentFields::SAFE_INSETS;
    }
    if previous.view_padding != next.view_padding {
        mask |= EnvironmentFields::VIEW_PADDING;
    }
    if previous.view_insets != next.view_insets {
        mask |= EnvironmentFields::VIEW_INSETS;
    }
    if previous.locales != next.locales {
        mask |= EnvironmentFields::LOCALE;
    }
    if previous.text_direction != next.text_direction {
        mask |= EnvironmentFields::DIRECTION;
    }
    if previous.reduced_motion != next.reduced_motion
        || previous.animations_disabled() != next.animations_disabled()
    {
        mask |= EnvironmentFields::REDUCED_MOTION;
    }
    if previous.input != next.input {
        mask |= EnvironmentFields::INPUT;
    }
    if previous.window_focused != next.window_focused {
        mask |= EnvironmentFields::WINDOW_FOCUS;
    }
    if previous.high_contrast != next.high_contrast {
        mask |= EnvironmentFields::HIGH_CONTRAST;
    }
    if previous.window_occluded != next.window_occluded {
        mask |= EnvironmentFields::WINDOW_OCCLUSION;
    }
    if previous.always_use_24_hour_format != next.always_use_24_hour_format
        || previous.accessible_navigation != next.accessible_navigation
        || previous.invert_colors != next.invert_colors
        || previous.on_off_switch_labels != next.on_off_switch_labels
        || previous.bold_text != next.bold_text
        || previous.supports_announce != next.supports_announce
        || previous.navigation_mode != next.navigation_mode
        || previous.supports_showing_system_context_menu
            != next.supports_showing_system_context_menu
        || previous.line_height_scale_factor_override != next.line_height_scale_factor_override
        || previous.letter_spacing_override != next.letter_spacing_override
        || previous.word_spacing_override != next.word_spacing_override
        || previous.paragraph_spacing_override != next.paragraph_spacing_override
    {
        mask |= EnvironmentFields::ACCESSIBILITY;
    }
    if previous.system_gesture_insets != next.system_gesture_insets {
        mask |= EnvironmentFields::SYSTEM_GESTURE_INSETS;
    }
    mask
}

pub(crate) type ReactiveRootId = u64;
pub(crate) type ReactiveNodeId = u64;
pub(crate) struct TrackedDependency {
    pub(crate) source_id: u64,
    pub(crate) source: incular_core::reactivity::DependencySource,
    pub(crate) dependency: Weak<dyn Dependency>,
    pub(crate) _subscription: incular_core::reactivity::Subscription,
}

pub(crate) static NEXT_REACTIVE_ROOT: IdGenerator = IdGenerator::new();
pub(crate) static NEXT_REACTIVE_NODE: IdGenerator = IdGenerator::new();

/// Elements that mounted one effect. Nearly every effect has one owner, and
/// that one needs no allocation.
pub(crate) type OwnerElements = SmallVec<[ElementId; 1]>;

pub(crate) trait ReactiveNode {
    fn id(&self) -> ReactiveNodeId;
    fn mark_dirty(&self);
    /// Brings the node up to date in the flush of `root`. `is_dirty` tells
    /// whether a build that is already due reads everything again anyway.
    fn run(&self, root: ReactiveRootId, is_dirty: &dyn Fn(ConsumerId) -> bool);
    fn record_dependency(&self, root: ReactiveRootId, dependency: TrackedDependency);
    fn dispose(&self, root: ReactiveRootId);
    /// The elements in `root` that keep this node mounted, if any do.
    fn owner_elements(&self, _root: ReactiveRootId) -> Option<OwnerElements> {
        None
    }
    /// Ends the ownership of an element that left the tree. True if it was
    /// the last owner, so that the caller disposes the node.
    fn release_owner(&self, _root: ReactiveRootId, _element: ElementId) -> bool {
        false
    }
}

pub(crate) trait Dependency {
    fn skips_current_consumer(&self) -> bool {
        false
    }
    fn source(&self) -> &incular_core::reactivity::DependencySource;
    /// Recomputes a derived value whose own sources changed.
    fn refresh(&self) {}
    /// Follows the sources of a derived value for another root too, so that
    /// it stays current when the first one closes.
    fn follow_in(&self, _binding: &Rc<ReactiveBinding>) {}
    fn prepare_subscription(&self, _queue: &Rc<RefCell<ReactiveQueue>>) {}
    fn is_signal(&self) -> bool {
        false
    }
    #[cfg(feature = "devtools")]
    fn cause(&self) -> Option<InvalidationCause> {
        None
    }
}

pub(crate) struct ReactiveQueue {
    pub(crate) root: ReactiveRootId,
    #[cfg(debug_assertions)]
    pub(super) build_warnings: super::build_warnings::Warnings,
    pub(crate) queued: FastHashSet<ElementId>,
    pub(crate) order: VecDeque<ElementId>,
    pub(crate) queued_nodes: FastHashSet<ReactiveNodeId>,
    pub(crate) node_order: VecDeque<ReactiveNodeId>,
    nodes: FastHashMap<ReactiveNodeId, Weak<dyn ReactiveNode>>,
    /// How many nodes there may be before the dropped ones are swept out.
    sweep_nodes_at: usize,
    /// The effects each element mounted. An effect knows its live owners, so
    /// an entry can outlast its effect. Memos can be shared across elements
    /// and do not participate in this index.
    owned_nodes: FastHashMap<ElementId, SmallVec<[ReactiveNodeId; 1]>>,
    /// Asks the host for a frame.
    wake: Option<Rc<dyn Fn()>>,
    pub(crate) dependencies: FastHashMap<ElementId, Vec<TrackedDependency>>,
    /// Focus-scope subscriptions registered by builders. Keeping the token in
    /// the same lifetime bucket as signal dependencies makes unmount and
    /// rebuild cleanup deterministic rather than leaking callbacks into a
    /// long-lived scope node.
    pub(crate) focus_scopes: FastHashMap<ElementId, Vec<FocusScopeSubscription>>,
    #[cfg(feature = "devtools")]
    pub(crate) causes: FastHashMap<ElementId, Vec<InvalidationCause>>,
}
impl Drop for ReactiveQueue {
    fn drop(&mut self) {
        self.clear();
    }
}

impl ReactiveQueue {
    const MIN_SWEPT_NODES: usize = 64;

    pub(crate) fn new() -> Rc<RefCell<Self>> {
        Rc::new(RefCell::new(Self {
            root: NEXT_REACTIVE_ROOT.next(),
            #[cfg(debug_assertions)]
            build_warnings: Default::default(),
            queued: FastHashSet::default(),
            order: VecDeque::new(),
            queued_nodes: FastHashSet::default(),
            node_order: VecDeque::new(),
            nodes: FastHashMap::default(),
            sweep_nodes_at: Self::MIN_SWEPT_NODES,
            owned_nodes: FastHashMap::default(),
            wake: None,
            dependencies: FastHashMap::default(),
            focus_scopes: FastHashMap::default(),
            #[cfg(feature = "devtools")]
            causes: FastHashMap::default(),
        }))
    }

    pub(crate) fn enqueue(&mut self, id: ElementId) -> bool {
        if self.queued.insert(id) {
            self.order.push_back(id);
            true
        } else {
            false
        }
    }
    pub(crate) fn install_wake(&mut self, wake: impl Fn() + 'static) {
        self.wake = Some(Rc::new(wake));
    }
    /// Queues a node, and wakes the host if no other node waited. A queued
    /// element says nothing about the host: it may not have been told.
    pub(crate) fn enqueue_node(
        queue: &Rc<RefCell<Self>>,
        id: ReactiveNodeId,
        node: Weak<dyn ReactiveNode>,
    ) {
        let wake = {
            let mut queue = queue.borrow_mut();
            let idle = queue.queued_nodes.is_empty();
            queue.register_node(id, node);
            queue.queue_node(id);
            queue.wake.clone().filter(|_| idle)
        };
        if let Some(wake) = wake {
            wake();
        }
    }
    /// Queues a registered node without waking the host.
    pub(crate) fn queue_node(&mut self, id: ReactiveNodeId) {
        if self.queued_nodes.insert(id) {
            self.node_order.push_back(id);
        }
    }
    pub(crate) fn register_node(&mut self, id: ReactiveNodeId, node: Weak<dyn ReactiveNode>) {
        self.nodes.insert(id, node);
        // A builder can create a memo each time it runs.
        if self.nodes.len() > self.sweep_nodes_at {
            self.nodes.retain(|_, node| node.strong_count() > 0);
            self.sweep_nodes_at = (self.nodes.len() * 2).max(Self::MIN_SWEPT_NODES);
        }
    }
    /// Notes that `element` keeps the effect `id` mounted.
    pub(crate) fn own_node(&mut self, element: ElementId, id: ReactiveNodeId) {
        let owned = self.owned_nodes.entry(element).or_default();
        if !owned.contains(&id) {
            owned.push(id);
        }
    }
    #[cfg(feature = "devtools")]
    pub(crate) fn note_cause(&mut self, id: ElementId, cause: InvalidationCause) {
        const MAX_CAUSES: usize = 8;
        let causes = self.causes.entry(id).or_default();
        if causes.len() == MAX_CAUSES {
            causes.remove(0);
        }
        causes.push(cause);
    }
    #[cfg(feature = "devtools")]
    pub(crate) fn take_causes(&mut self, id: ElementId) -> Vec<InvalidationCause> {
        self.causes.remove(&id).unwrap_or_default()
    }
    pub(crate) fn take(&mut self) -> Option<ElementId> {
        let id = self.order.pop_front()?;
        self.queued.remove(&id);
        Some(id)
    }
    pub(crate) fn take_node(&mut self) -> Option<(ReactiveRootId, Rc<dyn ReactiveNode>)> {
        while let Some(id) = self.node_order.pop_front() {
            self.queued_nodes.remove(&id);
            if let Some(node) = self.nodes.get(&id).and_then(Weak::upgrade) {
                return Some((self.root, node));
            }
        }
        None
    }
    pub(crate) fn has_work(&self) -> bool {
        !self.queued.is_empty() || !self.queued_nodes.is_empty()
    }
    pub(crate) fn refresh(&mut self, id: ElementId) {
        remove_rare(&mut self.dependencies, &id);
        remove_rare(&mut self.focus_scopes, &id);
    }
    /// Keeps the subscription to a source that `id` does not follow yet.
    pub(crate) fn record(&mut self, id: ElementId, dep: TrackedDependency) {
        self.dependencies.entry(id).or_default().push(dep);
    }

    /// Whether `id` follows the source already, so that reading it once more
    /// needs no subscription.
    pub(crate) fn follows(&self, id: ElementId, source_id: u64) -> bool {
        self.dependencies
            .get(&id)
            .is_some_and(|entries| entries.iter().any(|known| known.source_id == source_id))
    }

    pub(crate) fn watch_focus_scope(
        &mut self,
        id: ElementId,
        subscription: FocusScopeSubscription,
    ) {
        self.focus_scopes.entry(id).or_default().push(subscription);
    }
    pub(crate) fn forget(&mut self, id: ElementId) {
        #[cfg(debug_assertions)]
        self.build_warnings.forget(id);
        self.refresh(id);
        if let Some(owned) = remove_rare(&mut self.owned_nodes, &id) {
            for node_id in owned {
                // The effect may have been dropped, disposed or mounted in
                // another runtime since.
                if let Some(node) = self.nodes.get(&node_id).and_then(Weak::upgrade)
                    && node.release_owner(self.root, id)
                {
                    node.dispose(self.root);
                    self.nodes.remove(&node_id);
                    if self.queued_nodes.remove(&node_id) {
                        self.node_order.retain(|queued| *queued != node_id);
                    }
                }
            }
        }
        if !self.queued.is_empty() {
            self.queued.remove(&id);
        }
        #[cfg(feature = "devtools")]
        remove_rare(&mut self.causes, &id);
    }

    pub(crate) fn clear(&mut self) {
        #[cfg(debug_assertions)]
        self.build_warnings.clear();
        // Clearing both maps wholesale drops every subscription token,
        // including focus-only owners that have no dependency entry.
        self.dependencies.clear();
        self.focus_scopes.clear();
        self.queued.clear();
        self.order.clear();
        let nodes: Vec<_> = self.nodes.values().filter_map(Weak::upgrade).collect();
        self.queued_nodes.clear();
        self.node_order.clear();
        self.nodes.clear();
        self.owned_nodes.clear();
        for node in nodes {
            node.dispose(self.root);
        }
        #[cfg(feature = "devtools")]
        self.causes.clear();
    }
}
pub(crate) fn install_focus_scope_watch(
    queue: &Rc<RefCell<ReactiveQueue>>,
    element: ElementId,
    scope: &FocusScopeNode,
) {
    let weak_queue = Rc::downgrade(queue);
    let subscription = scope.observe(move || {
        if let Some(queue) = weak_queue.upgrade() {
            let mut queue = queue.borrow_mut();
            queue.enqueue(element);
            #[cfg(feature = "devtools")]
            queue.note_cause(element, InvalidationCause::Manual);
        }
    });
    queue.borrow_mut().watch_focus_scope(element, subscription);
}
#[derive(Default)]
pub(crate) struct InitialBuildDependencies {
    pub(crate) signals: Vec<Rc<dyn Dependency>>,
    pub(crate) focus_scopes: Vec<FocusScopeNode>,
}
impl InitialBuildDependencies {
    pub(crate) fn record_signal(&mut self, dependency: Rc<dyn Dependency>) {
        if !self
            .signals
            .iter()
            .any(|current| current.source().id() == dependency.source().id())
        {
            self.signals.push(dependency);
        }
    }
}
pub(crate) struct BuildScope {
    pub(crate) element: Option<ElementId>,
    pub(crate) binding: Rc<ReactiveBinding>,
    pub(crate) initial_dependencies: Option<Rc<RefCell<InitialBuildDependencies>>>,
}
thread_local! { pub(crate) static BUILD_SCOPE: RefCell<Option<BuildScope>> = const { RefCell::new(None) }; }

/// Restores the previous builder scope even when user code panics.
pub(crate) struct BuildScopeGuard {
    previous: Option<BuildScope>,
    #[cfg(debug_assertions)]
    _warning_scope: super::build_warnings::RegisteredBuild,
    _tracking: incular_core::reactivity::TrackingGuard,
}

impl BuildScopeGuard {
    pub(crate) fn enter(next: BuildScope) -> Self {
        let previous = BUILD_SCOPE.with(|scope| scope.replace(Some(next)));
        Self {
            previous,
            #[cfg(debug_assertions)]
            _warning_scope: super::build_warnings::RegisteredBuild::enter(),
            _tracking: incular_core::reactivity::TrackingGuard::enter(reactive::track_source),
        }
    }

    #[cfg(debug_assertions)]
    pub(crate) fn enter_cleanup(next: BuildScope) -> Self {
        let guard = Self::enter(next);
        guard._warning_scope.suppress();
        guard
    }
}

impl Drop for BuildScopeGuard {
    fn drop(&mut self) {
        BUILD_SCOPE.with(|scope| {
            scope.replace(self.previous.take());
        });
    }
}

thread_local! {
    /// Invalidations of signals written while a builder ran, applied at
    /// the start of the next frame.
    static DEFERRED_INVALIDATIONS: RefCell<Vec<Box<dyn FnOnce()>>> = const { RefCell::new(Vec::new()) };
    /// Builders already reported for a write while they ran.
    static REPORTED_BUILD_WRITES: RefCell<std::collections::HashSet<RunningBuilder>> =
        RefCell::new(std::collections::HashSet::new());
}

/// Whether a reactive write happens while a builder runs, the application
/// root's or one nested below it. Builders must stay free of side effects,
/// but like Flutter's `setState` during build, a stray write is reported
/// (once per builder) instead of closing the application, which a panic
/// would do on the web: the value changes at once and its dependents rebuild
/// in the next frame. A write in a memo is rejected.
fn reactive_mutation_in_build() -> bool {
    let Some(builder) = reactive::running_builder() else {
        incular_core::reactivity::assert_mutation_allowed();
        return false;
    };
    if REPORTED_BUILD_WRITES.with(|reported| reported.borrow_mut().insert(builder)) {
        let owner = match builder {
            RunningBuilder::ApplicationRoot => "the application root".to_owned(),
            RunningBuilder::Element(id) => format!("element {id:?}"),
        };
        tracing::error!(owner = %owner, "reactive state was mutated while building");
        incular_core::FlutterError::report_unhandled(
            "incular-runtime",
            format!(
                "Incular error: reactive state was mutated while building {owner}; move the mutation to an event callback, Effect, Action or `scheduler::add_post_frame_callback`. The write applies and its dependents rebuild next frame."
            ),
        );
    }
    true
}

/// Queues a deferred invalidation for the next frame.
pub(crate) fn defer_invalidation(invalidate: impl FnOnce() + 'static) {
    DEFERRED_INVALIDATIONS.with(|queue| queue.borrow_mut().push(Box::new(invalidate)));
}

/// Whether writes made during a build still wait to invalidate their
/// dependents.
pub(crate) fn has_deferred_invalidations() -> bool {
    DEFERRED_INVALIDATIONS
        .try_with(|queue| !queue.borrow().is_empty())
        .unwrap_or(false)
}

/// Applies the invalidations deferred from writes made during a build.
pub(crate) fn flush_deferred_invalidations() {
    let pending = DEFERRED_INVALIDATIONS
        .try_with(|queue| std::mem::take(&mut *queue.borrow_mut()))
        .unwrap_or_default();
    for invalidate in pending {
        invalidate();
    }
}

#[cfg(feature = "devtools")]
thread_local! { pub(crate) static DEV_TASK_COMPLETION: Cell<bool> = const { Cell::new(false) }; }
struct SignalInner<T> {
    value: incular_core::reactivity::ReactiveCell<T>,
    #[cfg(debug_assertions)]
    _creation: Option<super::build_warnings::CreationToken>,
    /// DevTools write counter; always present, only read under the feature.
    dev_write_count: std::cell::Cell<u64>,
    #[cfg(feature = "devtools")]
    dev_signal_id: std::cell::Cell<Option<u64>>,
    #[cfg(feature = "devtools")]
    dev_name: RefCell<Option<String>>,
    #[cfg(feature = "devtools")]
    dev_editable_kind: std::cell::Cell<Option<EditableSignalKind>>,
    #[cfg(feature = "devtools")]
    dev_last_write: RefCell<(Option<String>, Option<String>)>,
    #[cfg(feature = "devtools")]
    dev_summarize: RefCell<Option<DevSummarizer<T>>>,
}
impl<T> Drop for SignalInner<T> {
    fn drop(&mut self) {
        #[cfg(feature = "devtools")]
        if let Some(id) = self.dev_signal_id.get() {
            devtools_registry::unregister(id);
        }
    }
}
impl<T> Dependency for SignalInner<T> {
    fn source(&self) -> &incular_core::reactivity::DependencySource {
        self.value.source()
    }
    fn is_signal(&self) -> bool {
        true
    }
    #[cfg(feature = "devtools")]
    fn cause(&self) -> Option<InvalidationCause> {
        self.dev_signal_id.get().map(|id| {
            let (old, new) = self.dev_last_write.borrow().clone();
            InvalidationCause::Signal {
                id,
                name: self.dev_name.borrow().clone(),
                old,
                new,
            }
        })
    }
}
/// Shared state. A read in a registered builder subscribes that Element.
/// A writable signal cannot be aliased with a less restrictive value type.
///
/// ```compile_fail
/// use incular_runtime::Signal;
///
/// fn shorten<'a>(original: Signal<&'static str>, short: &'a str) {
///     let alias: Signal<&'a str> = original;
///     alias.set(short);
/// }
/// ```
pub struct Signal<T> {
    inner: Rc<SignalInner<T>>,
}

/// Another handle to the same value, which itself need not be `Clone`.
impl<T> Clone for Signal<T> {
    fn clone(&self) -> Self {
        Self {
            inner: self.inner.clone(),
        }
    }
}

#[cfg(feature = "devtools")]
type DevSummarizer<T> = Box<dyn Fn(&T) -> String>;

#[cfg(feature = "devtools")]
fn editable_signal_value<T: 'static>(
    value: &incular_devtools_protocol::EditableValue,
) -> Option<T> {
    fn cast<T: 'static, U: Any>(value: U) -> Option<T> {
        let value: Box<dyn Any> = Box::new(value);
        value.downcast::<T>().ok().map(|value| *value)
    }

    let target = TypeId::of::<T>();
    match value {
        incular_devtools_protocol::EditableValue::Bool(value) if target == TypeId::of::<bool>() => {
            cast(*value)
        }
        incular_devtools_protocol::EditableValue::Int(value) if target == TypeId::of::<i64>() => {
            cast(*value)
        }
        incular_devtools_protocol::EditableValue::Uint(value) if target == TypeId::of::<u64>() => {
            cast(*value)
        }
        incular_devtools_protocol::EditableValue::Float(value) if target == TypeId::of::<f64>() => {
            cast(*value)
        }
        incular_devtools_protocol::EditableValue::Str(value)
            if target == TypeId::of::<String>() =>
        {
            cast(value.clone())
        }
        _ => None,
    }
}

impl<T: 'static> Signal<T> {
    /// Creates single-threaded application state. It attaches to the runtime
    /// that reads it during a build. Clones may be explicitly shared between
    /// windows or independent applications on the same UI thread.
    /// Keep state outside a repeatedly executing builder or initialize it once
    /// as mounted local state; debug builds warn when retained state is recreated.
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(value: T) -> Self {
        Self::new_inner(
            value,
            #[cfg(debug_assertions)]
            super::build_warnings::signal_created(std::panic::Location::caller()),
        )
    }

    /// Internal state of an abstraction, not an application-authored Signal
    /// declaration. Its owner determines its initialization lifetime.
    #[inline]
    pub(crate) fn new_framework(value: T) -> Self {
        Self::new_inner(
            value,
            #[cfg(debug_assertions)]
            None,
        )
    }

    #[inline]
    fn new_inner(
        value: T,
        #[cfg(debug_assertions)] creation: Option<super::build_warnings::CreationToken>,
    ) -> Self {
        Self {
            inner: Rc::new(SignalInner {
                value: incular_core::reactivity::ReactiveCell::new(value),
                #[cfg(debug_assertions)]
                _creation: creation,
                dev_write_count: std::cell::Cell::new(0),
                #[cfg(feature = "devtools")]
                dev_signal_id: std::cell::Cell::new(None),
                #[cfg(feature = "devtools")]
                dev_name: RefCell::new(None),
                #[cfg(feature = "devtools")]
                dev_editable_kind: std::cell::Cell::new(None),
                #[cfg(feature = "devtools")]
                dev_last_write: RefCell::new((None, None)),
                #[cfg(feature = "devtools")]
                dev_summarize: RefCell::new(None),
            }),
        }
    }

    /// Attaches a DevTools-visible debug name and registers the signal in
    /// the DevTools registry. Requires `T: Debug` for value summaries.
    #[cfg(feature = "devtools")]
    pub fn devtools(self, name: &str) -> Self
    where
        T: std::fmt::Debug + 'static,
    {
        static NEXT_ID: IdGenerator = IdGenerator::new();
        let id = self
            .inner
            .dev_signal_id
            .get()
            .unwrap_or_else(|| NEXT_ID.next());
        self.inner.dev_signal_id.set(Some(id));
        *self.inner.dev_name.borrow_mut() = Some(name.to_owned());
        *self.inner.dev_summarize.borrow_mut() = Some(Box::new(|value: &T| truncate_debug(value)));

        let weak_value = Rc::downgrade(&self.inner);
        let weak_value_count = weak_value.clone();
        let weak_value_subscribers = weak_value.clone();
        let weak_value_subscriber_entries = weak_value.clone();
        let registration = crate::devtools_registry::SignalRegistration {
            name: Some(name.to_owned()),
            type_name: std::any::type_name::<T>(),
            editable_kind: None,
            write_count: Rc::new(move || {
                weak_value_count
                    .upgrade()
                    .map(|inner| inner.dev_write_count.get())
                    .unwrap_or_default()
            }),
            subscriber_count: Rc::new(move || {
                weak_value_subscribers
                    .upgrade()
                    .map(|inner| {
                        inner
                            .source()
                            .subscribers::<(ReactiveRootId, ElementId)>()
                            .len()
                    })
                    .unwrap_or_default()
            }),
            subscribers: Rc::new(move || {
                weak_value_subscriber_entries
                    .upgrade()
                    .map(|inner| inner.source().subscribers::<(ReactiveRootId, ElementId)>())
                    .unwrap_or_default()
            }),
            last_write: Rc::new(move || {
                weak_value.upgrade().map_or((None, None), |inner| {
                    let guard = inner.dev_last_write.borrow();
                    (guard.0.clone(), guard.1.clone())
                })
            }),
            apply_edit: Rc::new(move |_| false),
        };
        crate::devtools_registry::register(id, registration);
        self
    }

    /// Marks this named signal development-editable from DevTools. Only the
    /// supported primitive kinds can round-trip an `EditableValue`.
    #[cfg(feature = "devtools")]
    pub fn devtools_editable(self) -> Self
    where
        T: std::fmt::Debug + PartialEq + 'static,
    {
        let kind = if std::any::TypeId::of::<T>() == std::any::TypeId::of::<bool>() {
            Some(EditableSignalKind::Bool)
        } else if std::any::TypeId::of::<T>() == std::any::TypeId::of::<i64>() {
            Some(EditableSignalKind::Int)
        } else if std::any::TypeId::of::<T>() == std::any::TypeId::of::<u64>() {
            Some(EditableSignalKind::Uint)
        } else if std::any::TypeId::of::<T>() == std::any::TypeId::of::<f64>() {
            Some(EditableSignalKind::Float)
        } else if std::any::TypeId::of::<T>() == std::any::TypeId::of::<String>() {
            Some(EditableSignalKind::Str)
        } else {
            None
        };
        self.inner.dev_editable_kind.set(kind);
        let weak_value = Rc::downgrade(&self.inner);
        // Re-register with an explicit, typed conversion closure. The closure
        // can only create the documented primitive types, then uses Signal's
        // ordinary UI-thread mutation path and dependency invalidation.
        crate::devtools_registry::set_editable(
            self.inner.dev_signal_id.get().unwrap_or_default(),
            kind,
            Rc::new(move |value| {
                let Some(value) = editable_signal_value::<T>(value) else {
                    return false;
                };
                let Some(inner) = weak_value.upgrade() else {
                    return false;
                };
                Signal { inner }.set(value)
            }),
        );
        self
    }

    /// Reads the value and registers a dependency.
    ///
    /// # Panics
    ///
    /// Panics inside this signal's own [`Self::update`] or
    /// [`Self::update_if_changed`].
    #[track_caller]
    pub fn get(&self) -> T
    where
        T: Clone,
    {
        scheduler_counters::SIGNAL_READS.fetch_add(1, Ordering::Relaxed);
        reactive::track_dependency(self.inner.clone());
        self.value().clone()
    }
    /// Reads by reference and registers a dependency, as [`Self::get`] does
    /// without cloning. `read` must not write this signal.
    #[track_caller]
    pub fn with<R>(&self, read: impl FnOnce(&T) -> R) -> R {
        scheduler_counters::SIGNAL_READS.fetch_add(1, Ordering::Relaxed);
        reactive::track_dependency(self.inner.clone());
        read(&self.value())
    }
    #[track_caller]
    fn value(&self) -> Ref<'_, T> {
        match self.inner.value.try_borrow() {
            Ok(value) => value,
            Err(_) => panic!(
                "a signal was read inside its own `update`: read it before, or use the value `update` passes in"
            ),
        }
    }
    /// Replaces the value and invalidates dependents when it changed.
    ///
    /// Change reactive state from an event callback, effect, or action. A
    /// write while a widget builder runs is reported as an error, since
    /// builders must stay free of side effects; the value changes at once
    /// and its dependents rebuild in the next frame.
    ///
    /// # Panics
    ///
    /// Panics in the computation of a [`Memo`](crate::Memo), which may not
    /// change state.
    pub fn set(&self, value: T) -> bool
    where
        T: PartialEq,
    {
        let in_build = reactive_mutation_in_build();
        if *self.inner.value.borrow() == value {
            return false;
        }
        #[cfg(feature = "devtools")]
        let old_summary = self
            .inner
            .dev_summarize
            .borrow()
            .as_ref()
            .map(|format| format(&self.inner.value.borrow()));
        #[cfg(feature = "devtools")]
        let new_summary = self
            .inner
            .dev_summarize
            .borrow()
            .as_ref()
            .map(|format| format(&value));
        *self.inner.value.borrow_mut() = value;
        #[cfg(feature = "devtools")]
        if old_summary.is_some() || new_summary.is_some() {
            *self.inner.dev_last_write.borrow_mut() = (old_summary, new_summary);
        }
        self.invalidate_dependents(in_build);
        true
    }
    pub fn dependent_count(&self) -> usize {
        self.inner.value.subscriber_count()
    }
    /// Reads the value without registering a dependency.
    #[track_caller]
    pub fn get_untracked(&self) -> T
    where
        T: Clone,
    {
        self.value().clone()
    }
    pub(crate) fn with_untracked<R>(&self, read: impl FnOnce(&T) -> R) -> R {
        read(&self.inner.value.borrow())
    }

    /// Mutates the value once and schedules only the Elements that read it.
    ///
    /// `update` must not read this signal, directly or through a memo or
    /// [`Store::get`](crate::Store::get): it already has the value. See
    /// [`Signal::set`] for the builder-side-effect rule.
    pub fn update(&self, update: impl FnOnce(&mut T)) {
        let in_build = reactive_mutation_in_build();
        #[cfg(feature = "devtools")]
        let old_summary = self
            .inner
            .dev_summarize
            .borrow()
            .as_ref()
            .map(|format| format(&self.inner.value.borrow()));
        update(&mut self.inner.value.borrow_mut());
        #[cfg(feature = "devtools")]
        {
            let new_summary = self
                .inner
                .dev_summarize
                .borrow()
                .as_ref()
                .map(|format| format(&self.inner.value.borrow()));
            if old_summary.is_some() || new_summary.is_some() {
                *self.inner.dev_last_write.borrow_mut() = (old_summary, new_summary);
            }
        }
        self.invalidate_dependents(in_build);
    }

    /// Mutates the value and invalidates dependents only when the value
    /// changed. This is the equality-aware counterpart to [`Signal::update`]
    /// for mutable values that implement [`Clone`] and [`PartialEq`]. As there,
    /// `update` must not read this signal.
    pub fn update_if_changed(&self, update: impl FnOnce(&mut T)) -> bool
    where
        T: Clone + PartialEq,
    {
        let in_build = reactive_mutation_in_build();
        let previous = self.inner.value.borrow().clone();
        #[cfg(feature = "devtools")]
        let old_summary = self
            .inner
            .dev_summarize
            .borrow()
            .as_ref()
            .map(|format| format(&previous));
        update(&mut self.inner.value.borrow_mut());
        if *self.inner.value.borrow() == previous {
            return false;
        }
        #[cfg(feature = "devtools")]
        {
            let new_summary = self
                .inner
                .dev_summarize
                .borrow()
                .as_ref()
                .map(|format| format(&self.inner.value.borrow()));
            if old_summary.is_some() || new_summary.is_some() {
                *self.inner.dev_last_write.borrow_mut() = (old_summary, new_summary);
            }
        }
        self.invalidate_dependents(in_build);
        true
    }

    /// Notifies dependents now, or at the next frame for a write made
    /// while building.
    fn invalidate_dependents(&self, in_build: bool) {
        if in_build {
            let signal = Self {
                inner: self.inner.clone(),
            };
            defer_invalidation(move || signal.enqueue_dependents());
        } else {
            self.enqueue_dependents();
        }
    }

    fn enqueue_dependents(&self) {
        self.inner
            .dev_write_count
            .set(self.inner.dev_write_count.get() + 1);
        scheduler_counters::SIGNAL_WRITES.fetch_add(1, Ordering::Relaxed);
        self.inner.value.notify();
    }
}

#[cfg(feature = "devtools")]
pub mod devtools_registry {
    pub use super::SignalRegistration;
    use std::{cell::RefCell, collections::BTreeMap, rc::Rc};
    std::thread_local! {
        static SIGNALS: RefCell<BTreeMap<u64, SignalRegistration>> = const { RefCell::new(BTreeMap::new()) };
    }
    pub fn register(id: u64, mut registration: SignalRegistration) {
        SIGNALS.with(|signals| {
            let mut signals = signals.borrow_mut();
            if let Some(previous) = signals.get(&id) {
                registration.editable_kind = previous.editable_kind;
                registration.apply_edit = previous.apply_edit.clone();
            }
            signals.insert(id, registration);
        });
    }
    pub(super) fn unregister(id: u64) {
        let _ = SIGNALS.try_with(|signals| {
            signals.borrow_mut().remove(&id);
        });
    }
    pub fn set_editable(
        id: u64,
        kind: Option<super::EditableSignalKind>,
        apply_edit: Rc<dyn Fn(&incular_devtools_protocol::EditableValue) -> bool>,
    ) {
        SIGNALS.with(|signals| {
            if let Some(registration) = signals.borrow_mut().get_mut(&id) {
                registration.editable_kind = kind;
                registration.apply_edit = apply_edit;
            }
        });
    }
    /// Visits a snapshot outside the registry borrow, permitting signal drop,
    /// rename and edits from the visitor without reentrant RefCell failures.
    pub fn with_all<R>(visit: impl FnOnce(&[(u64, SignalRegistration)]) -> R) -> R {
        let snapshot = SIGNALS.with(|signals| {
            signals
                .borrow()
                .iter()
                .map(|(id, row)| (*id, row.clone()))
                .collect::<Vec<_>>()
        });
        visit(&snapshot)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditableSignalKind {
    Bool,
    Int,
    Uint,
    Float,
    Str,
}

#[cfg_attr(not(feature = "devtools"), allow(dead_code))]
#[derive(Clone)]
pub struct SignalRegistration {
    pub name: Option<String>,
    pub type_name: &'static str,
    pub editable_kind: Option<EditableSignalKind>,
    pub write_count: Rc<dyn Fn() -> u64>,
    pub subscriber_count: Rc<dyn Fn() -> usize>,
    pub subscribers: Rc<dyn Fn() -> Vec<(ReactiveRootId, ElementId)>>,
    pub last_write: Rc<dyn Fn() -> (Option<String>, Option<String>)>,
    #[cfg(feature = "devtools")]
    pub apply_edit: Rc<dyn Fn(&incular_devtools_protocol::EditableValue) -> bool>,
}

/// A `Signal<bool>` as a motion condition: the motion node subscribes to the
/// signal directly, so changes retarget poses without rebuilding.
impl From<&Signal<bool>> for incular_widgets::motion::Cond {
    fn from(signal: &Signal<bool>) -> Self {
        let reader = signal.clone();
        incular_widgets::motion::Cond::live(signal.inner.value.source().clone(), move || {
            reader.get_untracked()
        })
    }
}

impl From<Signal<bool>> for incular_widgets::motion::Cond {
    fn from(signal: Signal<bool>) -> Self {
        Self::from(&signal)
    }
}

/// A `Signal<f32>` as an `.animate()` playhead (0 to 1): the timeline follows
/// the signal without rebuilding.
impl From<&Signal<f32>> for incular_widgets::motion::Progress {
    fn from(signal: &Signal<f32>) -> Self {
        let reader = signal.clone();
        incular_widgets::motion::Progress::live(signal.inner.value.source().clone(), move || {
            reader.get_untracked()
        })
    }
}

impl From<Signal<f32>> for incular_widgets::motion::Progress {
    fn from(signal: Signal<f32>) -> Self {
        Self::from(&signal)
    }
}

impl<T> AsRef<incular_core::reactivity::ReactiveCell<T>> for SignalInner<T> {
    fn as_ref(&self) -> &incular_core::reactivity::ReactiveCell<T> {
        &self.value
    }
}

/// Bind the existing cell. Only mounted render contexts subscribe.
impl<T: Copy + 'static> From<&Signal<T>> for incular_widgets::Property<T> {
    fn from(signal: &Signal<T>) -> Self {
        Self::live(signal.inner.clone())
    }
}

impl<T: Copy + 'static> From<Signal<T>> for incular_widgets::Property<T> {
    fn from(signal: Signal<T>) -> Self {
        Self::live(signal.inner)
    }
}
