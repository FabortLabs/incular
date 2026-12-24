//! Draggable sheet extent, nested handoff, snap, and reset state.
//!
//! The sheet model mirrors Flutter's `_DraggableSheetExtent` and its custom
//! inner `ScrollPosition`: while the inner list is at its leading edge, a
//! drag can be converted into fractional sheet extent; once that extent hits
//! a bound, the remaining delta is handed to the inner controller and then to
//! parent controllers exactly once.

use incular_core::compact_sort::CompactSort as _;
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    fmt,
    rc::{Rc, Weak},
    time::Duration,
};

use incular_animation::{Curve, Ticker};
use incular_core::{ChangeNotifier, ChangeNotifierSubscription, time::Instant};
use incular_scroll::{MetricWriteError, ScrollController, ScrollPhysics};

/// A notification emitted whenever a sheet extent changes.
///
/// Notifications are historical committed events delivered FIFO in
/// commit order to every listener through a sheet-owned drain: nested
/// commits enqueue behind in-flight events, so a later payload always
/// supersedes an earlier one and none arrives delayed past newer state.
/// A payload still describes its own commit, not the live state — a
/// reentrant change may already have moved on by delivery time.
/// Listeners needing the latest state read it from
/// [`DraggableScrollableState::extent`]. A panicking listener aborts
/// its event's remaining deliveries without replay; exactly-once holds
/// only for failure-free delivery.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DraggableScrollableNotification {
    /// Configured minimum fractional extent.
    pub min_extent: f32,
    /// Configured maximum fractional extent.
    pub max_extent: f32,
    /// Current fractional extent.
    pub extent: f32,
    /// Initial fractional extent.
    pub initial_extent: f32,
    /// Whether a consumer should close when the sheet reaches its minimum.
    pub should_close_on_min_extent: bool,
    /// Notification depth supplied by the tree adapter.
    pub depth: usize,
}

type ExtentListener = Rc<dyn Fn(DraggableScrollableNotification) -> bool>;

#[derive(Default)]
struct NotificationState {
    listeners: Vec<(u64, ExtentListener)>,
    next_id: u64,
    /// Committed payloads awaiting delivery, in commit order.
    pending: VecDeque<DraggableScrollableNotification>,
}

/// Delivery flag beside the queue. The flag lives in a `Cell`, not in
/// the `RefCell`, so releasing a drain never needs a borrow and cannot
/// fail. Queue borrows stay scoped to enqueue/dequeue/snapshot
/// operations and never span a callback.
#[derive(Default)]
struct NotificationDrain {
    queue: RefCell<NotificationState>,
    active: Cell<bool>,
}

/// Owns an in-progress notification drain and is the sole authority
/// releasing it. Normal completion and unwinding both funnel through
/// `Drop`. The flag release is infallible (`Cell::set`); on unwind the
/// queue is also cleared, discarding superseded sheet payloads. Queue
/// borrows are scoped to non-callback code throughout this module, so
/// no borrow can be live when the clear runs.
struct DrainGuard {
    shared: Rc<NotificationDrain>,
}
impl DrainGuard {
    /// Takes drain ownership unless another drain holds it.
    fn acquire(shared: &Rc<NotificationDrain>) -> Option<Self> {
        if shared.active.get() {
            return None;
        }
        shared.active.set(true);
        Some(Self {
            shared: shared.clone(),
        })
    }
}
impl Drop for DrainGuard {
    fn drop(&mut self) {
        self.shared.active.set(false);
        self.shared.queue.borrow_mut().pending.clear();
    }
}

/// RAII subscription for sheet notifications.
pub struct DraggableNotificationSubscription {
    state: Weak<NotificationDrain>,
    id: u64,
}

impl Drop for DraggableNotificationSubscription {
    fn drop(&mut self) {
        if let Some(state) = self.state.upgrade() {
            state
                .queue
                .borrow_mut()
                .listeners
                .retain(|(id, _)| *id != self.id);
        }
    }
}

/// A read-only and mutable snapshot of the sheet's fractional extent model.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DraggableSheetExtent {
    /// Minimum fractional extent.
    pub min_size: f32,
    /// Maximum fractional extent.
    pub max_size: f32,
    /// Initial fractional extent.
    pub initial_size: f32,
    /// Current fractional extent.
    pub current_size: f32,
    /// Parent pixel height multiplied by `max_size`. Infinite until the
    /// first layout sets it, as in Flutter's `_DraggableSheetExtent`.
    pub available_pixels: f32,
    /// Whether a user drag has changed the extent.
    pub has_dragged: bool,
    /// Whether any update has changed the extent from the initial value.
    pub has_changed: bool,
    /// Whether reaching `min_size` requests descendant closing behavior.
    pub should_close_on_min_extent: bool,
}

/// Why a draggable sheet's fractional extents were rejected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum DraggableExtentError {
    /// An extent was NaN or infinite.
    NotFinite,
    /// The bounds do not satisfy `0.0 <= min <= max <= 1.0`.
    InvalidBounds,
    /// The initial extent lies outside `min..=max`.
    InitialOutOfRange,
    /// The new bounds would invalidate a configured strict snap target.
    InvalidSnap(DraggableSnapError),
}

impl fmt::Display for DraggableExtentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NotFinite => "draggable sheet extents must be finite",
            Self::InvalidBounds => "draggable sheet extents must satisfy 0 <= min <= max <= 1",
            Self::InitialOutOfRange => "draggable sheet initial extent must lie within min..=max",
            Self::InvalidSnap(error) => return fmt::Display::fmt(error, f),
        })
    }
}

impl std::error::Error for DraggableExtentError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::InvalidSnap(error) => Some(error),
            _ => None,
        }
    }
}

/// An invalid entry in a strict draggable-sheet snap list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum DraggableSnapError {
    /// This target is non-finite or outside the configured sheet extent.
    #[error("snap size at index {index} must be between minChildSize and maxChildSize")]
    OutOfRange { index: usize },
    /// A target repeats or precedes the previous target.
    #[error("snap size at index {index} must be greater than the preceding size")]
    NotAscending { index: usize },
}

fn validate_snap_sizes(sizes: &[f32], min: f32, max: f32) -> Result<(), DraggableSnapError> {
    for (index, size) in sizes.iter().copied().enumerate() {
        if !(min..=max).contains(&size) {
            return Err(DraggableSnapError::OutOfRange { index });
        }
        if index > 0 && size <= sizes[index - 1] {
            return Err(DraggableSnapError::NotAscending { index });
        }
    }
    Ok(())
}

impl DraggableSheetExtent {
    /// Creates a validated extent model.
    ///
    /// # Panics
    ///
    /// Panics unless all sizes are finite, `0.0 <= min_size <= max_size <= 1.0`
    /// and `min_size <= initial_size <= max_size`. Use [`Self::try_new`] to
    /// handle invalid configuration.
    #[must_use]
    pub fn new(
        min_size: f32,
        max_size: f32,
        initial_size: f32,
        should_close_on_min_extent: bool,
    ) -> Self {
        Self::try_new(min_size, max_size, initial_size, should_close_on_min_extent)
            .expect("draggable sheet extents must be valid; use try_new to handle errors")
    }

    /// Creates a validated extent model, or reports why the sizes are invalid.
    ///
    /// # Errors
    ///
    /// Returns a [`DraggableExtentError`] when a size is not finite, the
    /// bounds are not `0.0 <= min <= max <= 1.0`, or the initial size lies
    /// outside the bounds.
    pub fn try_new(
        min_size: f32,
        max_size: f32,
        initial_size: f32,
        should_close_on_min_extent: bool,
    ) -> Result<Self, DraggableExtentError> {
        if !(min_size.is_finite() && max_size.is_finite() && initial_size.is_finite()) {
            return Err(DraggableExtentError::NotFinite);
        }
        if !(min_size >= 0.0 && min_size <= max_size && max_size <= 1.0) {
            return Err(DraggableExtentError::InvalidBounds);
        }
        if !(initial_size >= min_size && initial_size <= max_size) {
            return Err(DraggableExtentError::InitialOutOfRange);
        }
        Ok(Self {
            min_size,
            max_size,
            initial_size,
            current_size: initial_size,
            available_pixels: f32::INFINITY,
            has_dragged: false,
            has_changed: false,
            should_close_on_min_extent,
        })
    }

    /// Whether the current extent is at the minimum within float tolerance.
    #[must_use]
    pub fn is_at_min(&self) -> bool {
        (self.current_size - self.min_size).abs() <= 1.0e-6
    }

    /// Whether the current extent is at the maximum within float tolerance.
    #[must_use]
    pub fn is_at_max(&self) -> bool {
        (self.current_size - self.max_size).abs() <= 1.0e-6
    }

    /// Returns the current sheet size in parent pixels.
    #[must_use]
    pub fn current_pixels(&self) -> f32 {
        self.size_to_pixels(self.current_size)
    }

    /// Sets the parent-height-derived pixel conversion scale.
    pub fn set_parent_height(&mut self, parent_height: f32) {
        self.available_pixels = (parent_height.max(0.0) * self.max_size).max(0.0);
    }

    /// Converts sheet pixels into fractional extent using Flutter's
    /// `pixelsToSize` rule.
    #[must_use]
    pub fn pixels_to_size(&self, pixels: f32) -> f32 {
        if self.available_pixels <= 0.0 {
            0.0
        } else {
            pixels / self.available_pixels * self.max_size
        }
    }

    /// Converts a fractional extent into parent pixels.
    #[must_use]
    pub fn size_to_pixels(&self, size: f32) -> f32 {
        if self.max_size <= 0.0 {
            0.0
        } else {
            size / self.max_size * self.available_pixels
        }
    }

    fn with_current_size(mut self, current_size: f32) -> Self {
        self.current_size = current_size.clamp(self.min_size, self.max_size);
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct SheetActivity {
    generation: u64,
}

#[derive(Clone)]
struct ActuatorSubscription {
    state: Weak<RefCell<ActuatorState>>,
    id: u64,
}

impl Drop for ActuatorSubscription {
    fn drop(&mut self) {
        if let Some(state) = self.state.upgrade() {
            state
                .borrow_mut()
                .listeners
                .retain(|(id, _)| *id != self.id);
        }
    }
}

type ActuatorListener = Rc<dyn Fn() -> bool>;

#[derive(Default)]
struct ActuatorState {
    listeners: Vec<(u64, ActuatorListener)>,
    next_id: u64,
}

/// A reset broadcaster for descendant draggable sheets.
#[derive(Clone, Default)]
pub struct DraggableScrollableActuator {
    state: Rc<RefCell<ActuatorState>>,
}

impl std::fmt::Debug for DraggableScrollableActuator {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DraggableScrollableActuator")
            .finish_non_exhaustive()
    }
}

impl PartialEq for DraggableScrollableActuator {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.state, &other.state)
    }
}

impl DraggableScrollableActuator {
    /// Creates an actuator with no descendants attached.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Sends reset to every attached descendant and returns whether any sheet
    /// changed its extent or inner scroll position.
    pub fn reset(&self) -> bool {
        let listeners = self.state.borrow().listeners.clone();
        listeners
            .iter()
            .fold(false, |changed, (_, listener)| listener() || changed)
    }

    /// Attaches a sheet to this actuator.
    pub fn attach(&self, sheet: &DraggableScrollableState) {
        if sheet
            .state
            .borrow()
            .actuator_subscription
            .as_ref()
            .and_then(|subscription| subscription.state.upgrade())
            .is_some_and(|current| Rc::ptr_eq(&current, &self.state))
        {
            return;
        }
        let weak_sheet = Rc::downgrade(&sheet.state);
        let listener: ActuatorListener = Rc::new(move || {
            weak_sheet.upgrade().is_some_and(|state| {
                let sheet = DraggableScrollableState { state };
                sheet.reset()
            })
        });
        let mut actuator = self.state.borrow_mut();
        let id = actuator.next_id;
        actuator.next_id = actuator
            .next_id
            .checked_add(1)
            .expect("draggable actuator listener identity space exhausted");
        actuator.listeners.push((id, listener));
        drop(actuator);
        sheet.state.borrow_mut().actuator_subscription = Some(ActuatorSubscription {
            state: Rc::downgrade(&self.state),
            id,
        });
    }
}

/// The controller already has a different live sheet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("a DraggableScrollableController cannot attach to multiple sheets")]
pub struct DraggableControllerInUse;

/// A controller for a mounted [`DraggableScrollableSheet`].
#[derive(Clone)]
pub struct DraggableScrollableController {
    state: Rc<RefCell<ControllerState>>,
}

struct ControllerState {
    sheet: Option<Weak<RefCell<SheetState>>>,
    size_changes: Option<ChangeNotifier>,
    #[cfg(debug_assertions)]
    _allocation: Option<incular_core::memory::allocations::ObjectLifetime>,
}

impl Default for DraggableScrollableController {
    fn default() -> Self {
        Self {
            state: Rc::new(RefCell::new(ControllerState {
                sheet: None,
                size_changes: None,
                #[cfg(debug_assertions)]
                _allocation: {
                    use incular_core::memory::allocations::{MemoryAllocations, ObjectLifetime};
                    MemoryAllocations::current()
                        .has_listeners()
                        .then(|| ObjectLifetime::new("widgets", "DraggableScrollableController"))
                },
            })),
        }
    }
}

impl DraggableScrollableController {
    /// Creates an unattached controller.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Observes changes to the attached sheet's fractional size.
    ///
    /// This can be registered before attachment. A fresh attachment and
    /// a pixel-only parent resize do not emit notifications. Keep the
    /// returned subscription alive to keep receiving changes.
    pub fn add_listener(&self, listener: impl Fn() + 'static) -> ChangeNotifierSubscription {
        let notifier = self
            .state
            .borrow_mut()
            .size_changes
            .get_or_insert_with(ChangeNotifier::new)
            .clone();
        notifier.add_listener(listener)
    }

    /// Returns whether the controller is attached to a live sheet.
    #[must_use]
    pub fn is_attached(&self) -> bool {
        self.state
            .borrow()
            .sheet
            .as_ref()
            .and_then(Weak::upgrade)
            .is_some()
    }

    /// Returns the attached sheet's current fractional size.
    #[must_use]
    pub fn size(&self) -> Option<f32> {
        self.upgrade_sheet()
            .map(|sheet| sheet.borrow().extent.current_size)
    }

    /// Returns the attached sheet's current pixel height.
    #[must_use]
    pub fn pixels(&self) -> Option<f32> {
        self.upgrade_sheet()
            .map(|sheet| sheet.borrow().extent.current_pixels())
    }

    /// Converts a fraction of the parent height to pixels, when attached.
    #[must_use]
    pub fn size_to_pixels(&self, size: f32) -> Option<f32> {
        self.upgrade_sheet()
            .map(|sheet| sheet.borrow().extent.size_to_pixels(size))
    }

    /// Converts a pixel height to a fraction of the parent height, when attached.
    #[must_use]
    pub fn pixels_to_size(&self, pixels: f32) -> Option<f32> {
        self.upgrade_sheet()
            .map(|sheet| sheet.borrow().extent.pixels_to_size(pixels))
    }

    /// Resets the mounted extent and inner scroll position to their initial state.
    pub fn reset(&self) -> bool {
        self.upgrade_sheet()
            .is_some_and(|sheet| DraggableScrollableState { state: sheet }.reset())
    }

    /// Jumps the attached sheet to a fractional extent without snapping.
    pub fn jump_to(&self, size: f32) -> bool {
        self.upgrade_sheet().is_some_and(|sheet| {
            let state = DraggableScrollableState { state: sheet };
            state.mark_programmatic_change();
            state.set_size(size, false)
        })
    }

    /// Starts an extent animation using the native cubic easing. A mounted
    /// sheet advances automatically at frame time. A caller can take over
    /// that clock by explicitly ticking the returned animation.
    pub fn animate_to(&self, size: f32, duration: Duration) -> Option<DraggableSizeAnimation> {
        self.start_animation(size, duration, None)
    }

    /// Like [Self::animate_to], with an explicit curve over the requested duration.
    pub fn animate_to_with_curve(
        &self,
        size: f32,
        duration: Duration,
        curve: Curve,
    ) -> Option<DraggableSizeAnimation> {
        self.start_animation(size, duration, Some(curve))
    }

    fn start_animation(
        &self,
        size: f32,
        duration: Duration,
        curve: Option<Curve>,
    ) -> Option<DraggableSizeAnimation> {
        let state = DraggableScrollableState {
            state: self.upgrade_sheet()?,
        };
        let extent = state.extent();
        let target = extent.with_current_size(size).current_size;
        state.mark_programmatic_change();
        let generation = state.start_activity();
        let animation = DraggableSizeAnimation::new(
            &state.state,
            extent.current_size,
            target,
            duration,
            generation,
            curve,
        );
        if state.state.borrow().uses_frame_clock {
            animation.schedule();
        }
        Some(animation)
    }

    fn check_attachment(
        &self,
        sheet: Option<&Rc<RefCell<SheetState>>>,
    ) -> Result<(), DraggableControllerInUse> {
        if let Some(attached) = self.upgrade_sheet()
            && !sheet.is_some_and(|sheet| Rc::ptr_eq(&attached, sheet))
        {
            return Err(DraggableControllerInUse);
        }
        Ok(())
    }

    fn attach(&self, sheet: &Rc<RefCell<SheetState>>) -> Result<(), DraggableControllerInUse> {
        {
            let mut owner = self.state.borrow_mut();
            if let Some(attached) = owner.sheet.as_ref().and_then(Weak::upgrade) {
                return if Rc::ptr_eq(&attached, sheet) {
                    Ok(())
                } else {
                    Err(DraggableControllerInUse)
                };
            }
            owner.sheet = Some(Rc::downgrade(sheet));
        }
        sheet.borrow_mut().public_controller = Rc::downgrade(&self.state);
        Ok(())
    }

    fn same_handle(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.state, &other.state)
    }

    fn detach_from(&self, sheet: &Rc<RefCell<SheetState>>) {
        let mut controller = self.state.borrow_mut();
        if controller
            .sheet
            .as_ref()
            .and_then(Weak::upgrade)
            .is_some_and(|attached| Rc::ptr_eq(&attached, sheet))
        {
            controller.sheet = None;
        }
    }

    fn upgrade_sheet(&self) -> Option<Rc<RefCell<SheetState>>> {
        self.state.borrow().sheet.as_ref().and_then(Weak::upgrade)
    }
}

/// Narrow outcome of one animation tick: completion and interruption
/// are distinct results, never a shared boolean. Completion describes
/// this handle's trajectory only — reaching its target — even when a
/// listener started a newer driver during the final notification. The
/// tick path reads generations but never writes them, so completing
/// here can neither clear nor complete another activity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DraggableAnimationStep {
    /// Still running; tick again for the next frame.
    Active,
    /// Reached its target naturally (see above for the reentrancy rule).
    Completed,
    /// Stopped early — superseded by a newer driver, cancelled by reset,
    /// detached, or state gone — without writing.
    Interrupted,
}

/// A frame-driven sheet extent animation with an ease-out curve. Each
/// animation owns the activity generation stamped at creation: only the
/// current generation's ticks write, so a superseded driver stops
/// instead of fighting newer state.
#[derive(Clone)]
pub struct DraggableSizeAnimation {
    state: Weak<RefCell<SheetState>>,
    driver: Rc<DraggableSizeDriver>,
}

struct DraggableSizeDriver {
    from: f32,
    target: f32,
    duration: Duration,
    elapsed: Cell<Duration>,
    generation: u64,
    outcome: Cell<Option<DraggableAnimationStep>>,
    curve: Option<Curve>,
}

impl DraggableSizeAnimation {
    fn new(
        state: &Rc<RefCell<SheetState>>,
        from: f32,
        target: f32,
        duration: Duration,
        generation: u64,
        curve: Option<Curve>,
    ) -> Self {
        Self {
            state: Rc::downgrade(state),
            driver: Rc::new(DraggableSizeDriver {
                from,
                target,
                duration,
                elapsed: Cell::new(Duration::ZERO),
                generation,
                outcome: Cell::new(None),
                curve,
            }),
        }
    }

    fn schedule(&self) {
        let Some(state) = self.current_sheet() else {
            return;
        };
        let handle = self.clone();
        let ticker = Ticker::new(move |elapsed| {
            let delta = elapsed.saturating_sub(handle.driver.elapsed.get());
            if handle.advance(delta) != DraggableAnimationStep::Active {
                handle.stop_frame_ticker();
            }
        });
        ticker.start();
        state.borrow_mut().size_ticker = Some(ticker);
    }

    fn current_sheet(&self) -> Option<Rc<RefCell<SheetState>>> {
        self.state.upgrade().and_then(|state| {
            let owned = state
                .borrow()
                .activity
                .is_some_and(|activity| activity.generation == self.driver.generation);
            owned.then_some(state)
        })
    }

    fn stop_frame_ticker(&self) {
        if let Some(state) = self.current_sheet() {
            let ticker = state.borrow_mut().size_ticker.take();
            drop(ticker);
        }
    }

    /// Takes over the frame clock and advances from the last sampled
    /// extent. A superseded handle reports interruption without writing.
    pub fn tick(&mut self, delta: Duration) -> DraggableAnimationStep {
        self.stop_frame_ticker();
        self.advance(delta)
    }

    fn advance(&self, delta: Duration) -> DraggableAnimationStep {
        let driver = &self.driver;
        if let Some(outcome) = driver.outcome.get() {
            return outcome;
        }
        let Some(state) = self.current_sheet() else {
            driver
                .outcome
                .set(Some(DraggableAnimationStep::Interrupted));
            return DraggableAnimationStep::Interrupted;
        };
        let elapsed = driver.elapsed.get().saturating_add(delta);
        driver.elapsed.set(elapsed);
        let progress = if driver.duration.is_zero() {
            1.0
        } else {
            (elapsed.as_secs_f32() / driver.duration.as_secs_f32()).clamp(0.0, 1.0)
        };
        let value = if progress >= 1.0 {
            driver.target
        } else {
            let eased = driver.curve.as_ref().map_or_else(
                || 1.0 - (1.0 - progress).powi(3),
                |curve| curve.transform(progress),
            );
            driver.from + (driver.target - driver.from) * eased
        };
        // The generation was verified before the write. A listener may
        // take over synchronously; completing must not clear its ticker.
        DraggableScrollableState { state }.set_size_internal(value, false);
        if progress >= 1.0 {
            driver.outcome.set(Some(DraggableAnimationStep::Completed));
            return DraggableAnimationStep::Completed;
        }
        DraggableAnimationStep::Active
    }

    /// Returns the target fractional extent.
    #[must_use]
    pub fn target(&self) -> f32 {
        self.driver.target
    }
}

/// Result of one nested sheet/list/parent delta handoff.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DraggableSheetDelta {
    /// Input logical content-offset delta.
    pub input_delta: f32,
    /// Portion consumed by changing sheet extent, in logical offset sign.
    pub sheet_consumed: f32,
    /// Portion consumed by the inner list.
    pub inner_consumed: f32,
    /// Portion consumed by parent controllers.
    pub parent_consumed: f32,
    /// Portion left after the complete nested chain.
    pub unconsumed: f32,
}

/// Snap configuration for a draggable sheet.
#[derive(Clone, Debug, PartialEq)]
pub struct DraggableSnap {
    /// Whether release should select a snap size.
    pub enabled: bool,
    /// Sorted fractional snap sizes. Min/max are considered implicitly.
    pub sizes: Vec<f32>,
    /// Duration used by the tree adapter for snap animation.
    pub animation_duration: Duration,
}

impl Default for DraggableSnap {
    fn default() -> Self {
        Self {
            enabled: false,
            sizes: Vec::new(),
            animation_duration: Duration::from_millis(125),
        }
    }
}

/// A configured draggable sheet whose child is built around the sheet's inner
/// [`ScrollController`].
pub struct DraggableScrollableSheet<T> {
    min_child_size: f32,
    max_child_size: f32,
    initial_child_size: f32,
    expand: bool,
    should_close_on_min_extent: bool,
    snap: DraggableSnap,
    strict_snap: bool,
    controller: DraggableScrollableController,
    builder: Rc<dyn Fn(&ScrollController) -> T>,
}

/// Immutable sheet configuration stored by declarative widget descriptors.
/// Mounted extent, inner-scroll and activity state is created and owned by the
/// retained render node.
#[doc(hidden)]
#[derive(Clone)]
pub struct DraggableSheetConfig<T> {
    pub(crate) min_child_size: f32,
    pub(crate) max_child_size: f32,
    pub(crate) initial_child_size: f32,
    pub(crate) expand: bool,
    pub(crate) should_close_on_min_extent: bool,
    pub(crate) snap: DraggableSnap,
    pub(crate) controller: DraggableScrollableController,
    builder: Rc<dyn Fn(&ScrollController) -> T>,
}

impl<T> std::fmt::Debug for DraggableSheetConfig<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DraggableSheetConfig")
            .field("min_child_size", &self.min_child_size)
            .field("max_child_size", &self.max_child_size)
            .field("initial_child_size", &self.initial_child_size)
            .field("expand", &self.expand)
            .field(
                "should_close_on_min_extent",
                &self.should_close_on_min_extent,
            )
            .field("snap", &self.snap)
            .finish_non_exhaustive()
    }
}

impl<T> PartialEq for DraggableSheetConfig<T> {
    fn eq(&self, other: &Self) -> bool {
        self.min_child_size == other.min_child_size
            && self.max_child_size == other.max_child_size
            && self.initial_child_size == other.initial_child_size
            && self.expand == other.expand
            && self.should_close_on_min_extent == other.should_close_on_min_extent
            && self.snap == other.snap
            && Rc::ptr_eq(&self.controller.state, &other.controller.state)
            && Rc::ptr_eq(&self.builder, &other.builder)
    }
}

impl<T> DraggableScrollableSheet<T> {
    /// Creates a configured sheet.
    #[must_use]
    pub fn new(builder: impl Fn(&ScrollController) -> T + 'static) -> Self {
        Self {
            min_child_size: 0.25,
            max_child_size: 1.0,
            initial_child_size: 0.5,
            expand: true,
            should_close_on_min_extent: true,
            snap: DraggableSnap::default(),
            strict_snap: false,
            controller: DraggableScrollableController::new(),
            builder: Rc::new(builder),
        }
    }

    /// Sets the fractional extent bounds and initial value.
    ///
    /// # Panics
    ///
    /// Panics when the extents are invalid (see
    /// [`DraggableSheetExtent::new`]). Use [`Self::try_extents`] to handle
    /// invalid configuration.
    #[must_use]
    pub fn extents(self, min: f32, max: f32, initial: f32) -> Self {
        self.try_extents(min, max, initial)
            .expect("draggable sheet extents must be valid; use try_extents to handle errors")
    }

    /// Sets the fractional extent bounds and initial value, or reports why
    /// they are invalid.
    ///
    /// Validation uses [`DraggableSheetExtent::try_new`], the authoritative
    /// source consumed at mount, so misconfiguration surfaces at
    /// configuration time under the same predicate.
    ///
    /// # Errors
    ///
    /// Returns a [`DraggableExtentError`] when the extents are invalid.
    pub fn try_extents(
        mut self,
        min: f32,
        max: f32,
        initial: f32,
    ) -> Result<Self, DraggableExtentError> {
        DraggableSheetExtent::try_new(min, max, initial, self.should_close_on_min_extent)?;
        if self.strict_snap {
            validate_snap_sizes(&self.snap.sizes, min, max)
                .map_err(DraggableExtentError::InvalidSnap)?;
        }
        self.min_child_size = min;
        self.max_child_size = max;
        self.initial_child_size = initial;
        Ok(self)
    }

    /// Configures whether the sheet fills unused parent space.
    #[must_use]
    pub fn expand(mut self, expand: bool) -> Self {
        self.expand = expand;
        self
    }

    /// Configures close-on-minimum notification behavior.
    #[must_use]
    pub fn should_close_on_min_extent(mut self, should_close: bool) -> Self {
        self.should_close_on_min_extent = should_close;
        self
    }

    /// Configures native snap sizes, normalizing order, removing duplicates,
    /// and dropping out-of-range targets. Use [Self::try_snap] for strict
    /// Flutter validation. A zero duration uses the velocity-based snap time.
    #[must_use]
    pub fn snap(mut self, sizes: impl IntoIterator<Item = f32>, duration: Duration) -> Self {
        let mut sizes = sizes.into_iter().collect::<Vec<_>>();
        sizes.retain(|size| {
            size.is_finite() && *size >= self.min_child_size && *size <= self.max_child_size
        });
        sizes.compact_sort_by(f32::total_cmp);
        sizes.dedup_by(|left, right| (*left - *right).abs() <= 1.0e-6);
        self.strict_snap = false;
        self.snap = DraggableSnap {
            enabled: true,
            sizes,
            animation_duration: duration,
        };
        self
    }

    /// Enables snapping with Flutter's strictly increasing, in-range sizes.
    /// Missing endpoints (or an empty list) imply the current minimum and
    /// maximum. Changing the extent bounds later revalidates this list.
    pub fn try_snap(
        mut self,
        sizes: impl IntoIterator<Item = f32>,
        duration: Duration,
    ) -> Result<Self, DraggableSnapError> {
        let sizes = sizes.into_iter().collect::<Vec<_>>();
        validate_snap_sizes(&sizes, self.min_child_size, self.max_child_size)?;
        self.strict_snap = true;
        self.snap = DraggableSnap {
            enabled: true,
            sizes,
            animation_duration: duration,
        };
        Ok(self)
    }

    /// Supplies the controller to attach when this sheet is mounted.
    /// A controller belongs to at most one live sheet at a time.
    #[must_use]
    pub fn with_controller(mut self, controller: DraggableScrollableController) -> Self {
        self.controller = controller;
        self
    }

    /// Returns the configured controller.
    #[must_use]
    pub fn controller(&self) -> DraggableScrollableController {
        self.controller.clone()
    }

    pub(crate) fn into_retained_config(self) -> DraggableSheetConfig<T> {
        DraggableSheetConfig {
            min_child_size: self.min_child_size,
            max_child_size: self.max_child_size,
            initial_child_size: self.initial_child_size,
            expand: self.expand,
            should_close_on_min_extent: self.should_close_on_min_extent,
            snap: self.snap,
            controller: self.controller,
            builder: self.builder,
        }
    }

    /// Returns whether the sheet should occupy unused parent space.
    #[must_use]
    pub fn expands(&self) -> bool {
        self.expand
    }

    /// Creates mounted state and the inner child value.
    ///
    /// # Panics
    /// Panics if the controller is already attached to another live sheet.
    /// Use [Self::try_mount] to handle this configuration error.
    #[must_use]
    pub fn mount(&self) -> (DraggableScrollableState, T) {
        self.try_mount()
            .expect("draggable sheet controller must be available")
    }

    /// Creates a headless mounted sheet, rejecting a controller already in use.
    pub fn try_mount(&self) -> Result<(DraggableScrollableState, T), DraggableControllerInUse> {
        let state = DraggableScrollableState::try_new(
            self.min_child_size,
            self.max_child_size,
            self.initial_child_size,
            self.should_close_on_min_extent,
            self.snap.clone(),
            self.controller.clone(),
        )?;
        let child = (self.builder)(&state.inner_controller());
        Ok((state, child))
    }
}

impl<T> DraggableSheetConfig<T> {
    pub(crate) fn mount(&self) -> Result<(DraggableScrollableState, T), DraggableControllerInUse> {
        let state = DraggableScrollableState::try_new(
            self.min_child_size,
            self.max_child_size,
            self.initial_child_size,
            self.should_close_on_min_extent,
            self.snap.clone(),
            self.controller.clone(),
        )?;
        state.state.borrow_mut().uses_frame_clock = true;
        let child = (self.builder)(&state.inner_controller());
        Ok((state, child))
    }

    pub(crate) fn check_controller(
        &self,
        mounted: &DraggableScrollableState,
    ) -> Result<(), DraggableControllerInUse> {
        self.controller.check_attachment(Some(&mounted.state))
    }

    pub(crate) fn update_mounted_state(
        &self,
        state: &DraggableScrollableState,
        previous: Option<&Self>,
    ) -> Result<(), DraggableControllerInUse> {
        self.controller.attach(&state.state)?;
        if let Some(previous) = previous
            && !previous.controller.same_handle(&self.controller)
        {
            previous.controller.detach_from(&state.state);
            // A controller handoff orphans running drivers: cancel the
            // activity so stale animations report interrupted instead of
            // writing onto the new controller's tenure.
            state.cancel_activity();
        }
        let mut mounted = state.state.borrow_mut();
        let current_size = mounted.extent.current_size;
        let available_pixels = mounted.extent.available_pixels;
        let has_dragged = mounted.extent.has_dragged;
        let has_changed = mounted.extent.has_changed;
        mounted.extent = DraggableSheetExtent::new(
            self.min_child_size,
            self.max_child_size,
            self.initial_child_size,
            self.should_close_on_min_extent,
        );
        mounted.extent.available_pixels = available_pixels;
        // Pristine sheets adopt a new initial fraction; user or programmatic
        // motion protects the live fraction from configuration rebuilds.
        if has_changed {
            mounted.extent.current_size =
                current_size.clamp(self.min_child_size, self.max_child_size);
        }
        mounted.extent.has_dragged = has_dragged;
        mounted.extent.has_changed = has_changed;
        let size_changed = current_size != mounted.extent.current_size;
        let resnap =
            self.snap.enabled && (!mounted.snap.enabled || mounted.snap.sizes != self.snap.sizes);
        if mounted.snap != self.snap {
            mounted.snap = self.snap.clone();
        }
        drop(mounted);
        if size_changed {
            state.notify_size_listeners();
        }
        if resnap {
            state.queue_resnap();
        }
        Ok(())
    }

    pub(crate) fn builder_ptr_eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.builder, &other.builder)
    }

    pub(crate) fn build_child(&self, state: &DraggableScrollableState) -> T {
        (self.builder)(&state.inner_controller())
    }
}

struct SheetState {
    extent: DraggableSheetExtent,
    public_controller: Weak<RefCell<ControllerState>>,
    inner_controller: ScrollController,
    inner_physics: ScrollPhysics,
    parent_controllers: Vec<ScrollController>,
    listeners: Rc<NotificationDrain>,
    bubble_route: Option<Rc<[crate::NotificationDispatcher]>>,
    actuator_subscription: Option<ActuatorSubscription>,
    activity: Option<SheetActivity>,
    next_activity: u64,
    uses_frame_clock: bool,
    size_ticker: Option<Ticker>,
    snap: DraggableSnap,
    /// The sheet extent as a scroll position (offset = pixels above the
    /// minimum), driven by the release ballistic.
    extent_controller: ScrollController,
    extent_subscription: Option<incular_scroll::ScrollNotificationSubscription>,
    /// Physics of the running extent ballistic, for the handoff to the list.
    ballistic_physics: ScrollPhysics,
    resnap_queued: bool,
    /// Set while the extent position is moved to follow the sheet.
    syncing_extent: bool,
    /// Set when a committed size has not been laid out yet.
    layout_dirty: bool,
}

/// Mounted draggable sheet state.
#[derive(Clone)]
pub struct DraggableScrollableState {
    state: Rc<RefCell<SheetState>>,
}

impl DraggableScrollableState {
    /// Creates state with a newly allocated inner controller.
    #[must_use]
    pub fn new(
        min_child_size: f32,
        max_child_size: f32,
        initial_child_size: f32,
        should_close_on_min_extent: bool,
        snap: DraggableSnap,
        controller: DraggableScrollableController,
    ) -> Self {
        Self::try_new(
            min_child_size,
            max_child_size,
            initial_child_size,
            should_close_on_min_extent,
            snap,
            controller,
        )
        .expect("draggable sheet controller must be available")
    }

    fn try_new(
        min_child_size: f32,
        max_child_size: f32,
        initial_child_size: f32,
        should_close_on_min_extent: bool,
        snap: DraggableSnap,
        controller: DraggableScrollableController,
    ) -> Result<Self, DraggableControllerInUse> {
        controller.check_attachment(None)?;
        let state = Rc::new(RefCell::new(SheetState {
            extent: DraggableSheetExtent::new(
                min_child_size,
                max_child_size,
                initial_child_size,
                should_close_on_min_extent,
            ),
            public_controller: Weak::new(),
            inner_controller: ScrollController::new(),
            inner_physics: ScrollPhysics::clamping(),
            parent_controllers: Vec::new(),
            listeners: Rc::new(NotificationDrain::default()),
            bubble_route: None,
            actuator_subscription: None,
            activity: None,
            next_activity: 0,
            uses_frame_clock: false,
            size_ticker: None,
            snap,
            extent_controller: ScrollController::new(),
            extent_subscription: None,
            ballistic_physics: ScrollPhysics::clamping(),
            resnap_queued: false,
            syncing_extent: false,
            layout_dirty: false,
        }));
        controller.attach(&state)?;
        install_sheet_drive(&state);
        Ok(Self { state })
    }

    /// Returns the inner list controller passed to the builder.
    #[must_use]
    pub fn inner_controller(&self) -> ScrollController {
        self.state.borrow().inner_controller.clone()
    }

    pub(crate) fn bind_notification_route(&self, route: Vec<crate::NotificationDispatcher>) {
        self.state.borrow_mut().bubble_route = Some(route.into());
    }

    /// Whether a committed size has not been laid out yet, clearing the flag.
    /// The retained tree relayouts the sheet when it is set.
    pub(crate) fn take_layout_dirty(&self) -> bool {
        std::mem::take(&mut self.state.borrow_mut().layout_dirty)
    }

    /// Returns an extent snapshot.
    #[must_use]
    pub fn extent(&self) -> DraggableSheetExtent {
        self.state.borrow().extent
    }

    /// Sets parent height, establishing the fractional-to-pixel conversion.
    pub fn set_parent_height(&self, parent_height: f32) {
        self.state
            .borrow_mut()
            .extent
            .set_parent_height(parent_height);
    }

    /// Configures content and viewport extents for the inner list.
    ///
    /// One position, one attachment: the sheet never claims the shared
    /// inner controller — the attached inner list owns publication, and
    /// this call refuses to publish while it does. Succeeds for a free
    /// (headless or sheet-driven) controller, failing without mutation
    /// otherwise.
    pub fn set_inner_extents(&self, content: f32, viewport: f32) -> Result<(), MetricWriteError> {
        let (inner, physics) = {
            let state = self.state.borrow();
            (state.inner_controller.clone(), state.inner_physics)
        };
        inner.update_extents_with_physics(content, viewport, physics)
    }

    /// Replaces inner list physics.
    pub fn set_inner_physics(&self, physics: ScrollPhysics) {
        self.state.borrow_mut().inner_physics = physics;
    }

    /// Replaces the outer controllers that receive leftover deltas.
    pub fn set_parent_controllers(&self, controllers: impl IntoIterator<Item = ScrollController>) {
        self.state.borrow_mut().parent_controllers = controllers.into_iter().collect();
    }

    /// Adds a notification listener. Returning `true` stops propagation to
    /// later listeners, matching the existing scroll notification contract.
    pub fn add_notification_listener(
        &self,
        listener: impl Fn(DraggableScrollableNotification) -> bool + 'static,
    ) -> DraggableNotificationSubscription {
        let notifications = self.state.borrow().listeners.clone();
        let mut queue = notifications.queue.borrow_mut();
        let id = queue.next_id;
        queue.next_id = queue
            .next_id
            .checked_add(1)
            .expect("draggable notification listener identity space exhausted");
        queue.listeners.push((id, Rc::new(listener)));
        drop(queue);
        DraggableNotificationSubscription {
            state: Rc::downgrade(&notifications),
            id,
        }
    }

    /// Binds this sheet to an actuator reset channel.
    pub fn attach_actuator(&self, actuator: &DraggableScrollableActuator) {
        actuator.attach(self);
    }

    /// Moves the retained sheet to the currently inherited reset scope,
    /// including moves to a branch that does not have an actuator.
    pub(crate) fn bind_actuator(&self, actuator: Option<&DraggableScrollableActuator>) {
        if let Some(actuator) = actuator {
            self.attach_actuator(actuator);
        } else {
            let former = self.state.borrow_mut().actuator_subscription.take();
            drop(former);
        }
    }

    /// Begins a cancelable activity and returns its generation token.
    pub fn start_activity(&self) -> u64 {
        let mut state = self.state.borrow_mut();
        state.next_activity = state
            .next_activity
            .checked_add(1)
            .expect("draggable activity identity space exhausted");
        let generation = state.next_activity;
        state.size_ticker = None;
        state.activity = Some(SheetActivity { generation });
        generation
    }

    fn queue_resnap(&self) {
        {
            let mut state = self.state.borrow_mut();
            if state.resnap_queued {
                return;
            }
            state.resnap_queued = true;
        }
        let sheet = Rc::downgrade(&self.state);
        incular_animation::add_post_frame_callback(move |_| {
            let Some(sheet) = sheet.upgrade() else { return };
            let state = DraggableScrollableState { state: sheet };
            let (extent, motion) = {
                let mut mounted = state.state.borrow_mut();
                mounted.resnap_queued = false;
                let extent = mounted.extent;
                if !mounted.snap.enabled
                    || !mounted.inner_controller.has_clients()
                    || !extent.available_pixels.is_finite()
                    || extent.available_pixels <= 0.
                {
                    return;
                }
                let tolerance = mounted.inner_controller.attached_physics().tolerance();
                let Some(motion) = release_snap(extent, &mounted.snap, 0., tolerance) else {
                    return;
                };
                mounted.extent_controller.abort_activity();
                (extent, motion)
            };
            let generation = state.start_activity();
            // Use the current geometry after layout. The next frame provides
            // the new ticker's starting timestamp, not the previous layout.
            tick_resnap(
                DraggableSizeAnimation::new(
                    &state.state,
                    extent.current_size,
                    motion.target,
                    Duration::from_secs_f32(motion.seconds),
                    generation,
                    Some(Curve::Linear),
                ),
                None,
            );
        });
    }

    fn mark_programmatic_change(&self) {
        let inner = {
            let mut state = self.state.borrow_mut();
            state.extent.has_dragged = false;
            state.extent.has_changed = true;
            state.extent_controller.abort_activity();
            state.inner_controller.clone()
        };
        // Flutter goes idle on the inner ScrollPosition without changing
        // its pixels before starting a programmatic sheet move.
        let _ = inner.take_tracked_drive();
        inner.end_activity();
    }

    /// Cancels the active activity.
    pub fn cancel_activity(&self) {
        let mut state = self.state.borrow_mut();
        state.activity = None;
        state.size_ticker = None;
    }

    /// Returns the active activity generation, if a drag/ballistic sequence is
    /// currently owned by the sheet.
    #[must_use]
    pub fn activity_generation(&self) -> Option<u64> {
        self.state
            .borrow()
            .activity
            .map(|activity| activity.generation)
    }

    /// Applies a content-offset delta, resizing first and handing leftover
    /// movement to the inner list and then parents. A new drag sample
    /// takes activity ownership first, so a running animation from an
    /// earlier driver turns interrupted instead of fighting the gesture.
    pub fn apply_user_offset(&self, delta: f32) -> DraggableSheetDelta {
        let _ = self.start_activity();
        let before = self.extent();
        let list_should_scroll = self.inner_controller().offset() > 0.0;
        let resize = !list_should_scroll
            && (!(before.is_at_min() || before.is_at_max())
                || (before.is_at_min() && delta < 0.0)
                || (before.is_at_max() && delta > 0.0));
        let mut remaining = delta;
        let mut sheet_consumed = 0.0;
        if resize {
            let pixel_delta = -delta;
            let next = before.current_size + before.pixels_to_size(pixel_delta);
            let _ = self.set_size_internal(next, true);
            let after = self.extent();
            let consumed_pixels = after.current_pixels() - before.current_pixels();
            sheet_consumed = -consumed_pixels;
            remaining -= sheet_consumed;
            if remaining.abs() <= 1.0e-4 {
                remaining = 0.0;
            }
        }

        let mut inner_consumed = 0.0;
        let mut parent_consumed = 0.0;
        if remaining.abs() > f32::EPSILON {
            // Copy the handles out first: `apply_physics` notifies scroll
            // listeners, which may call back into this controller.
            let (inner, physics, parents) = {
                let state = self.state.borrow();
                (
                    state.inner_controller.clone(),
                    state.inner_physics,
                    state.parent_controllers.clone(),
                )
            };
            let inner_result = inner.apply_physics(physics, remaining);
            inner_consumed = inner_result.consumed;
            remaining = inner_result.unconsumed;
            if remaining.abs() > f32::EPSILON && !parents.is_empty() {
                let mut coordinator = incular_scroll::NestedScrollCoordinator::new(parents);
                let result = coordinator.apply_drag_delta(remaining);
                parent_consumed = result.consumed;
                remaining = result.unconsumed;
            }
        }
        DraggableSheetDelta {
            input_delta: delta,
            sheet_consumed,
            inner_consumed,
            parent_consumed,
            unconsumed: remaining,
        }
    }

    /// Sets the current size and emits a notification if it changed.
    ///
    /// Instantaneous commands supersede animation drivers: any running
    /// animation is invalidated before the requested position commits
    /// and listeners run — even when the geometry ends up unchanged,
    /// since a same-value jump is still a takeover. Animation ticks use
    /// the internal path below so they validate without invalidating
    /// themselves.
    pub fn set_size(&self, size: f32, user_drag: bool) -> bool {
        self.cancel_activity();
        self.set_size_internal(size, user_drag)
    }

    /// Selects the nearest snap point, with velocity choosing the next point
    /// in its direction when release has momentum.
    #[must_use]
    pub fn snap_target(&self, velocity: f32) -> Option<DraggableSnapTarget> {
        let state = self.state.borrow();
        if !state.snap.enabled {
            return None;
        }
        let mut points = Vec::with_capacity(state.snap.sizes.len() + 2);
        points.push(state.extent.min_size);
        points.extend(state.snap.sizes.iter().copied());
        points.push(state.extent.max_size);
        points.compact_sort_by(f32::total_cmp);
        points.dedup_by(|left, right| (*left - *right).abs() <= 1.0e-6);
        let current = state.extent.current_size;
        let target = if velocity > 0.0 {
            points
                .iter()
                .copied()
                .find(|point| *point > current + 1.0e-6)
                .unwrap_or(*points.last().unwrap_or(&current))
        } else if velocity < 0.0 {
            points
                .iter()
                .rev()
                .copied()
                .find(|point| *point < current - 1.0e-6)
                .unwrap_or(points[0])
        } else {
            points
                .iter()
                .copied()
                .min_by(|left, right| (left - current).abs().total_cmp(&(right - current).abs()))
                .unwrap_or(current)
        };
        Some(DraggableSnapTarget {
            size: target,
            duration: state.snap.animation_duration,
        })
    }

    /// Applies the nearest snap target immediately.
    pub fn snap_now(&self, velocity: f32) -> Option<DraggableSnapTarget> {
        let target = self.snap_target(velocity)?;
        self.set_size(target.size, false);
        Some(target)
    }

    /// Resets the sheet to its initial extent and returns whether state changed.
    ///
    /// Notification ordering: the sheet commits, clears flags, and
    /// notifies before the inner position restores, reusing the
    /// notification returned by the commit. Inner listeners observe the
    /// already-committed sheet. No sheet-extent state mutates after
    /// callbacks begin, so reentrant drags survive and nested resets see
    /// committed state.
    ///
    /// Pending-work rule: when sheet listeners run, only the inner
    /// restore is still pending — a sheet listener that moves the inner
    /// position is overwritten by it, while sheet-extent changes
    /// survive. When inner listeners run, nothing is pending, so every
    /// reentrant change (including inner repositioning) survives.
    pub fn reset(&self) -> bool {
        // The report covers every observable reset mutates: a cancelled
        // activity, a moved inner position, cleared drag/change flags, and
        // the extent itself. Pixel height is not a change signal; it only
        // reflects the parent height.
        let had_activity = self.activity_generation().is_some();
        self.cancel_activity();
        self.state.borrow().extent_controller.abort_activity();
        let before = self.extent();
        let notification = self.commit_size(before.initial_size, false);
        {
            let mut state = self.state.borrow_mut();
            state.extent.has_dragged = false;
            state.extent.has_changed = false;
        }
        let size_changed = notification.is_some();
        if let Some(notification) = notification {
            self.dispatch_notification(notification);
        }
        let inner_moved = self.inner_controller().jump_to(0.0);
        had_activity || inner_moved || size_changed || before.has_dragged || before.has_changed
    }

    fn commit_size(&self, size: f32, user_drag: bool) -> Option<DraggableScrollableNotification> {
        let mut state = self.state.borrow_mut();
        let next = size.clamp(state.extent.min_size, state.extent.max_size);
        if (next - state.extent.current_size).abs() <= f32::EPSILON {
            if user_drag {
                state.extent.has_dragged = true;
            }
            return None;
        }
        state.extent.current_size = next;
        state.extent.has_changed = true;
        state.layout_dirty = true;
        if user_drag {
            state.extent.has_dragged = true;
        }
        Some(DraggableScrollableNotification {
            min_extent: state.extent.min_size,
            max_extent: state.extent.max_size,
            extent: state.extent.current_size,
            initial_extent: state.extent.initial_size,
            should_close_on_min_extent: state.extent.should_close_on_min_extent,
            depth: 0,
        })
    }

    fn notify_size_listeners(&self) {
        let owner = self.state.borrow().public_controller.upgrade();
        let notifier = owner.and_then(|owner| owner.borrow().size_changes.clone());
        if let Some(notifier) = notifier {
            notifier.notify_listeners();
        }
    }

    fn dispatch_notification(&self, notification: DraggableScrollableNotification) {
        let shared = self.state.borrow().listeners.clone();
        shared.queue.borrow_mut().pending.push_back(notification);
        let Some(_drain) = DrainGuard::acquire(&shared) else {
            // A drain loop owns delivery and will reach this payload.
            return;
        };
        loop {
            let (current, listeners) = {
                let mut queue = shared.queue.borrow_mut();
                let Some(current) = queue.pending.pop_front() else {
                    // Queue empty: return through the guard, which
                    // releases the drain.
                    return;
                };
                let listeners = queue.listeners.clone();
                (current, listeners)
            };
            self.notify_size_listeners();
            if listeners.iter().any(|(_, listener)| listener(current)) {
                continue;
            }
            let route = {
                let state = self.state.borrow();
                if state.inner_controller.has_clients() {
                    state.bubble_route.clone()
                } else {
                    None
                }
            };
            if let Some(route) = route {
                for (depth, dispatcher) in route.iter().enumerate() {
                    let event = DraggableScrollableNotification { depth, ..current };
                    if dispatcher.dispatch_until(&event, route.get(depth + 1)) {
                        break;
                    }
                }
            }
        }
    }

    fn set_size_internal(&self, size: f32, user_drag: bool) -> bool {
        if let Some(notification) = self.commit_size(size, user_drag) {
            self.dispatch_notification(notification);
            true
        } else {
            false
        }
    }
}

/// A resolved snap target and its configured animation duration.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DraggableSnapTarget {
    /// Target fractional size.
    pub size: f32,
    /// Configured snap animation duration.
    pub duration: Duration,
}

/// Flutter `_DraggableScrollableSheetScrollPosition`: the inner list's drags
/// and release ballistic resize the sheet first.
struct SheetDrive {
    sheet: Weak<RefCell<SheetState>>,
}

/// Installs the sheet's drive delegate on its inner controller and the
/// listener that maps the extent position back to the sheet size.
fn install_sheet_drive(state: &Rc<RefCell<SheetState>>) {
    let weak = Rc::downgrade(state);
    let (inner, extent) = {
        let state = state.borrow();
        (
            state.inner_controller.clone(),
            state.extent_controller.clone(),
        )
    };
    inner.set_drive_delegate(Some(Rc::new(SheetDrive {
        sheet: weak.clone(),
    })));
    let subscription = extent.add_notification_listener(move |notification| {
        let Some(sheet) = weak.upgrade() else {
            return false;
        };
        if sheet.borrow().syncing_extent {
            return false;
        }
        let sheet = DraggableScrollableState { state: sheet };
        match notification.kind {
            incular_scroll::ScrollNotificationType::Update => {
                // `_DraggableSheetExtent.addPixelDelta` from the ballistic tick.
                let extent = sheet.extent();
                let offset = notification.metrics.pixels;
                let size = if offset <= notification.metrics.min_scroll_extent {
                    extent.min_size
                } else if offset >= notification.metrics.max_scroll_extent {
                    extent.max_size
                } else {
                    extent.pixels_to_size(extent.size_to_pixels(extent.min_size) + offset)
                };
                sheet.set_size_internal(size, false);
            }
            incular_scroll::ScrollNotificationType::Overscroll if notification.velocity != 0. => {
                // The sheet reached an edge: "pass along enough velocity to
                // keep scrolling" to the list (`goBallistic` tick).
                let (inner, physics, extent) = {
                    let state = sheet.state.borrow();
                    (
                        state.inner_controller.clone(),
                        state.ballistic_physics,
                        state.extent,
                    )
                };
                let velocity = notification.velocity;
                if (velocity > 0. && extent.is_at_max()) || (velocity < 0. && extent.is_at_min()) {
                    inner.request_ballistic(
                        velocity + physics.tolerance().velocity * velocity.signum(),
                        physics,
                    );
                }
            }
            _ => {}
        }
        false
    });
    state.borrow_mut().extent_subscription = Some(subscription);
}

fn tick_resnap(mut animation: DraggableSizeAnimation, previous: Option<Instant>) {
    incular_animation::schedule_frame_callback(move |now| {
        let delta = previous.map_or(Duration::ZERO, |previous| {
            now.saturating_duration_since(previous)
        });
        if animation.tick(delta) == DraggableAnimationStep::Active {
            tick_resnap(animation, Some(now));
        }
    });
}

struct SnapMotion {
    target: f32,
    seconds: f32,
}

fn release_snap(
    extent: DraggableSheetExtent,
    snap: &DraggableSnap,
    velocity: f32,
    tolerance: incular_scroll::ScrollTolerance,
) -> Option<SnapMotion> {
    if velocity == 0. && !extent.has_dragged {
        return None;
    }
    let current = extent.current_size;
    let mut lower = extent.min_size;
    let mut upper = extent.max_size;
    for point in snap.sizes.iter().copied() {
        if point >= extent.min_size && point <= current {
            lower = lower.max(point);
        }
        if point <= extent.max_size && point >= current {
            upper = upper.min(point);
        }
    }

    let target = if velocity.abs() <= tolerance.velocity {
        // Flutter resolves a tie to the larger extent.
        if current - lower < upper - current {
            lower
        } else {
            upper
        }
    } else if velocity < 0. {
        lower
    } else {
        upper
    };
    let target_pixels = extent.size_to_pixels(target);
    let distance = (target_pixels - extent.current_pixels()).abs();
    if velocity == 0. && distance <= tolerance.distance {
        return None;
    }
    let millis = snap.animation_duration.as_millis();
    let duration = if millis > 0 {
        millis as f32 / 1_000.
    } else {
        // A slow released drag still snaps at least 1,600 logical px/s.
        distance / velocity.abs().max(1_600.)
    };
    Some(SnapMotion {
        target,
        seconds: duration,
    })
}

fn sheet_drag_resizes(extent: DraggableSheetExtent, offset: f32, delta: f32) -> bool {
    let at_min = extent.is_at_min();
    let at_max = extent.is_at_max();
    // A positive logical offset grows the sheet. Once the list has
    // moved from its leading edge, its own position handles the sample.
    offset <= 0. && (!(at_min || at_max) || (at_min && delta > 0.) || (at_max && delta < 0.))
}

impl incular_scroll::ScrollDriveDelegate for SheetDrive {
    fn resolve_position_physics(&self, physics: ScrollPhysics) -> ScrollPhysics {
        // The Flutter sheet position supplies AlwaysScrollable as its
        // fallback even when the inner list has no remaining scroll extent.
        if physics.scrollability == incular_scroll::Scrollability::WhenScrollable {
            physics.always_scrollable()
        } else {
            physics
        }
    }

    fn publishes_user_scroll_direction(&self, controller: &ScrollController, delta: f32) -> bool {
        self.sheet.upgrade().is_none_or(|sheet| {
            !sheet_drag_resizes(sheet.borrow().extent, controller.offset(), delta)
        })
    }

    /// Flutter `_DraggableScrollableSheetScrollPosition.applyUserOffset`.
    fn apply_user_drag(
        &self,
        controller: &ScrollController,
        physics: ScrollPhysics,
        delta: f32,
    ) -> incular_scroll::ScrollDelta {
        // The sheet supplies AlwaysScrollable as a fallback, not as an
        // override of the builder's NeverScrollableScrollPhysics.
        if physics.scrollability == incular_scroll::Scrollability::Never {
            return controller.apply_physics(physics, delta);
        }
        let Some(sheet) = self.sheet.upgrade() else {
            return controller.apply_physics(physics, delta);
        };
        let sheet = DraggableScrollableState { state: sheet };
        let extent = sheet.extent();
        if sheet_drag_resizes(extent, controller.offset(), delta) {
            sheet.state.borrow().extent_controller.abort_activity();
            let _ = sheet.start_activity();
            if extent.available_pixels > 0. {
                sheet.set_size_internal(extent.current_size + extent.pixels_to_size(delta), true);
            }
            return incular_scroll::ScrollDelta {
                position: controller.offset(),
                consumed: delta,
                unconsumed: 0.,
                overscroll: 0.,
                accepted: true,
            };
        }
        controller.apply_physics(physics, delta)
    }

    /// Flutter `_DraggableScrollableSheetScrollPosition.goBallistic`:
    /// animate the sheet in pixel space before handing motion to the list.
    fn ballistic(
        &self,
        controller: &ScrollController,
        physics: ScrollPhysics,
        velocity: f32,
    ) -> Option<Vec<(ScrollController, incular_scroll::FlingSimulation)>> {
        let sheet = self.sheet.upgrade()?;
        let (extent, snap, extent_controller) = {
            let state = sheet.borrow();
            let extent = state.extent;
            if (velocity < 0. && controller.offset() > 0.)
                || (velocity > 0. && extent.is_at_max())
                || !extent.available_pixels.is_finite()
                || extent.available_pixels <= 0.
            {
                return None;
            }
            let snap = if state.snap.enabled {
                Some(release_snap(
                    extent,
                    &state.snap,
                    velocity,
                    physics.tolerance(),
                )?)
            } else {
                if velocity == 0. {
                    return None;
                }
                None
            };
            (extent, snap, state.extent_controller.clone())
        };
        let min_pixels = extent.size_to_pixels(extent.min_size);
        let max_pixels = extent.size_to_pixels(extent.max_size);
        let position = extent.current_pixels() - min_pixels;
        let range = (max_pixels - min_pixels).max(0.);
        {
            let mut state = sheet.borrow_mut();
            state.ballistic_physics = physics;
            state.syncing_extent = true;
        }
        // The extent position spans the sheet's pixel range.
        let _ = extent_controller.update_extents(range + 1., 1.);
        extent_controller.jump_to(position);
        sheet.borrow_mut().syncing_extent = false;
        if let Some(motion) = snap {
            let target = extent.size_to_pixels(motion.target) - min_pixels;
            if target == position {
                // A fling that ends exactly on an intermediate snap point
                // must not start scrolling the inner list instead.
                return Some(Vec::new());
            }
            return Some(vec![(
                extent_controller,
                incular_scroll::FlingSimulation::curved(
                    position,
                    target,
                    motion.seconds,
                    Curve::Linear,
                ),
            )]);
        }
        let mut clamping = physics;
        clamping.boundary = incular_scroll::BoundaryPhysics::Clamping;
        Some(
            clamping
                .fling_simulation(position, velocity)
                .map(|simulation| (extent_controller, simulation))
                .into_iter()
                .collect(),
        )
    }
}
