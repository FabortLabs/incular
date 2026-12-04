//! Runtime-driven animation controllers, modelled on Flutter's
//! `AnimationController` (`animation/animation_controller.dart`).
//!
//! Every run is a simulation, as in Flutter: `forward`, `reverse`,
//! `animate_to` and `animate_back` interpolate along a curve, `repeat` runs
//! Flutter's repeating simulation, `fling` runs a critically damped spring and
//! `animate_with` runs any [`Simulation`]. A run's clock starts either at a
//! timestamp the caller supplies or, for the `*_on_next_tick` variants, at
//! the next [`AnimationController::tick`], as Flutter's ticker starts on the
//! next frame.
//!
//! A controller made with [`AnimationController::with_vsync`] ticks itself
//! from the frame scheduler (Flutter's `vsync:`); others are ticked by the
//! widget that owns them or by the caller.

use crate::scheduler::{Ticker, TickerFuture, TickerProvider, TickerProviderError};
use crate::{
    Curve,
    physics::{Simulation, SpringDescription, SpringSimulation, Tolerance},
};
use incular_core::finite_or_zero;
use incular_core::time::Instant;
use std::{
    any::Any,
    cell::{Cell, RefCell, RefMut},
    fmt,
    panic::{AssertUnwindSafe, catch_unwind},
    rc::{Rc, Weak},
    time::Duration,
};

/// The status of an animation, as in Flutter's `AnimationStatus`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AnimationStatus {
    /// The animation is stopped at the beginning.
    #[default]
    Dismissed,
    /// The animation is running from beginning to end.
    Forward,
    /// The animation is running backwards, from end to beginning.
    Reverse,
    /// The animation is stopped at the end.
    Completed,
}

impl AnimationStatus {
    pub(crate) const fn diagnostic_symbol(self) -> &'static str {
        match self {
            Self::Forward => "▶",
            Self::Reverse => "◀",
            Self::Completed => "⏭",
            Self::Dismissed => "⏮",
        }
    }

    /// Flutter `AnimationStatus.isAnimating`: running forward or in reverse.
    #[must_use]
    pub const fn is_animating(self) -> bool {
        matches!(self, Self::Forward | Self::Reverse)
    }

    /// Flutter `AnimationStatus.isCompleted`.
    #[must_use]
    pub const fn is_completed(self) -> bool {
        matches!(self, Self::Completed)
    }

    /// Flutter `AnimationStatus.isDismissed`.
    #[must_use]
    pub const fn is_dismissed(self) -> bool {
        matches!(self, Self::Dismissed)
    }

    /// Flutter `AnimationStatus.isForwardOrCompleted`.
    #[must_use]
    pub const fn is_forward_or_completed(self) -> bool {
        matches!(self, Self::Forward | Self::Completed)
    }
}

/// Flutter `AnimationBehavior`: how a controller reacts to the platform
/// asking for animations to be disabled ([`disable_animations`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum AnimationBehavior {
    /// Runs `forward`, `reverse` and `animate_to` at 5% of their duration
    /// while animations are disabled, so most finish within one frame.
    #[default]
    Normal,
    /// Ignores the setting; for animations whose timing is their meaning.
    Preserve,
}

thread_local! {
    static DISABLE_ANIMATIONS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Flutter `SemanticsBinding.disableAnimations`: whether the platform asks
/// for animations to be turned off or reduced. The retained tree keeps it in
/// step with the window environment's reduced-motion preference.
#[must_use]
pub fn disable_animations() -> bool {
    DISABLE_ANIMATIONS.with(std::cell::Cell::get)
}

/// Records the platform's request to disable animations for the controllers
/// of this thread. Read when an animation starts, as Flutter does.
pub fn set_disable_animations(disabled: bool) {
    DISABLE_ANIMATIONS.with(|value| value.set(disabled));
}

/// Flutter `_animateToInternal`: the duration scale a controller applies.
fn behavior_scale(behavior: AnimationBehavior) -> f64 {
    match behavior {
        AnimationBehavior::Normal if disable_animations() => 0.05,
        AnimationBehavior::Normal | AnimationBehavior::Preserve => 1.0,
    }
}

/// Flutter `_kFlingSpringDescription`.
fn fling_spring() -> SpringDescription {
    SpringDescription::with_damping_ratio(1.0, 500.0, 1.0)
}

/// Flutter `_kFlingTolerance`.
const FLING_TOLERANCE: Tolerance = Tolerance {
    distance: 0.01,
    time: Duration::from_millis(1),
    velocity: f32::INFINITY,
};

/// Options for [`AnimationController::repeat_with`], Flutter `repeat`'s
/// named arguments. Unset bounds default to the controller's bounds and an
/// unset period to its duration; an unset count repeats until stopped.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RepeatOptions {
    pub min: Option<f32>,
    pub max: Option<f32>,
    /// Every other cycle runs from `max` back to `min`.
    pub reverse: bool,
    pub period: Option<Duration>,
    /// The positive number of cycles before completion, or `None` to loop.
    pub count: Option<u32>,
}

impl RepeatOptions {
    #[must_use]
    pub fn reverse(mut self, reverse: bool) -> Self {
        self.reverse = reverse;
        self
    }

    #[must_use]
    pub fn min(mut self, min: f32) -> Self {
        self.min = Some(min);
        self
    }

    #[must_use]
    pub fn max(mut self, max: f32) -> Self {
        self.max = Some(max);
        self
    }

    #[must_use]
    pub fn period(mut self, period: Duration) -> Self {
        self.period = Some(period);
        self
    }

    #[must_use]
    pub fn count(mut self, count: u32) -> Self {
        self.count = Some(count);
        self
    }
}

/// What drives the value while the controller runs.
#[derive(Clone)]
enum Run {
    /// Flutter `_InterpolationSimulation`.
    Interpolation {
        begin: f64,
        end: f64,
        /// Seconds, already scaled by the animation behavior.
        duration: f64,
        curve: Curve,
    },
    /// Flutter `_RepeatingSimulation`.
    Repeating {
        min: f64,
        max: f64,
        reverse: bool,
        period: f64,
        initial_t: f64,
        count: Option<u32>,
        curve: Curve,
    },
    /// A caller's simulation (`animateWith`, `fling`).
    Simulation(Rc<dyn Simulation>),
}

impl Run {
    /// The position at `t` seconds, and for a repeating run the direction of
    /// the cycle it is in (Flutter's `directionSetter`).
    fn x(&self, t: f64) -> (f64, Option<bool>) {
        match self {
            Self::Interpolation {
                begin,
                end,
                duration,
                curve,
            } => {
                let progress = if *duration <= 0.0 {
                    1.0
                } else {
                    (t / duration).clamp(0.0, 1.0)
                };
                let x = if progress == 0.0 {
                    *begin
                } else if progress == 1.0 {
                    *end
                } else {
                    begin + (end - begin) * controller_ease(curve, progress)
                };
                (x, None)
            }
            Self::Repeating {
                min,
                max,
                reverse,
                period,
                initial_t,
                curve,
                ..
            } => {
                let total = t + initial_t;
                let cycle_t = (total / period).rem_euclid(1.0);
                let odd = ((total / period).floor() as u64) % 2 == 1;
                let eased = controller_ease(curve, cycle_t);
                if *reverse && odd {
                    (max + (min - max) * eased, Some(false))
                } else {
                    (min + (max - min) * eased, Some(true))
                }
            }
            Self::Simulation(simulation) => (
                f64::from(simulation.position(Duration::from_secs_f64(t.max(0.0)))),
                None,
            ),
        }
    }

    fn dx(&self, t: f64) -> f64 {
        match self {
            Self::Interpolation { .. } => {
                // Flutter's `dx`: a central difference over `tolerance.time`.
                const EPSILON: f64 = 1e-3;
                (self.x(t + EPSILON).0 - self.x(t - EPSILON).0) / (2.0 * EPSILON)
            }
            Self::Repeating {
                min, max, period, ..
            } => (max - min) / period,
            Self::Simulation(simulation) => {
                f64::from(simulation.velocity(Duration::from_secs_f64(t.max(0.0))))
            }
        }
    }

    fn is_done(&self, t: f64) -> bool {
        match self {
            // Flutter `_InterpolationSimulation.isDone`: strictly after the
            // duration, so a frame landing exactly on the end shows the end
            // value while still running, and the next frame completes.
            Self::Interpolation { duration, .. } => t > *duration,
            Self::Repeating {
                period,
                initial_t,
                count,
                ..
            } => count.is_some_and(|count| t >= f64::from(count) * period - initial_t),
            Self::Simulation(simulation) => simulation.is_done(Duration::from_secs_f64(t.max(0.0))),
        }
    }
}

// The ordinary Flutter controller is linear. Preserve its elapsed-time
// precision without changing Incular's public custom-curve input type.
fn controller_ease(curve: &Curve, t: f64) -> f64 {
    match curve {
        Curve::Linear => t,
        _ => f64::from(curve.apply(t as f32)),
    }
}

#[derive(Clone, Debug, PartialEq)]
struct State {
    value: f64,
    status: AnimationStatus,
    duration: Option<Duration>,
    reverse_duration: Option<Duration>,
    /// Flutter's `_direction`.
    forward: bool,
    lower_bound: f32,
    upper_bound: f32,
    started_at: Option<Instant>,
    /// The run starts at the next `tick` (Flutter's ticker starts on the
    /// next frame).
    pending_start: bool,
    /// The curve `forward`, `reverse`, `toggle` and `repeat` ease with.
    /// Flutter's controller is always linear; this is the default.
    curve: Curve,
    last_elapsed: Duration,
    animation_behavior: AnimationBehavior,
    /// The status last reported to status listeners.
    reported_status: AnimationStatus,
    /// How many times the status has come to rest (dismissed or completed).
    rests: u64,
}

impl Default for State {
    fn default() -> Self {
        Self {
            value: 0.0,
            status: AnimationStatus::Dismissed,
            duration: Some(Duration::ZERO),
            reverse_duration: None,
            forward: true,
            lower_bound: 0.0,
            upper_bound: 1.0,
            started_at: None,
            pending_start: false,
            curve: Curve::Linear,
            last_elapsed: Duration::ZERO,
            animation_behavior: AnimationBehavior::Normal,
            reported_status: AnimationStatus::Dismissed,
            rests: 0,
        }
    }
}

impl State {
    fn duration_for(&self, forward: bool) -> Option<Duration> {
        if forward {
            self.duration
        } else {
            self.reverse_duration.or(self.duration)
        }
    }

    /// Status implied by a value, as Flutter's `_internalSetValue` derives it.
    fn status_at(&self, value: f64) -> AnimationStatus {
        if value <= f64::from(self.lower_bound) {
            AnimationStatus::Dismissed
        } else if value >= f64::from(self.upper_bound) {
            AnimationStatus::Completed
        } else if self.forward {
            AnimationStatus::Forward
        } else {
            AnimationStatus::Reverse
        }
    }

    fn clamp(&self, value: f64) -> f64 {
        value.clamp(f64::from(self.lower_bound), f64::from(self.upper_bound))
    }

    fn running(&self) -> bool {
        self.started_at.is_some() || self.pending_start
    }
}

struct ListenerRegistration<F: ?Sized> {
    id: usize,
    active: Cell<bool>,
    shared: Option<Box<SharedListenerIdentity>>,
    callback: F,
}

struct SharedListenerIdentity {
    key: *const (),
    registrations: Cell<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnimationListenerChannel {
    Value,
    Status,
}

/// A failure from one manual animation listener. Other active listeners
/// continue to run in both value and status channels.
pub struct AnimationListenerError {
    pub channel: AnimationListenerChannel,
    pub payload: Box<dyn Any + Send + 'static>,
}

type Listener = Rc<ListenerRegistration<dyn Fn(f32)>>;
type StatusListener = Rc<ListenerRegistration<dyn Fn(AnimationStatus)>>;
type ListenerErrorHandler = Rc<dyn Fn(AnimationListenerError)>;

fn remove_registration<F: ?Sized>(
    listeners: &mut Vec<Rc<ListenerRegistration<F>>>,
    id: usize,
) -> Option<Rc<ListenerRegistration<F>>> {
    let index = listeners.iter().position(|record| record.id == id)?;
    if let Some(shared) = &listeners[index].shared
        && shared.registrations.get() > 1
    {
        shared.registrations.set(shared.registrations.get() - 1);
        return Some(listeners[index].clone());
    }
    let removed = listeners.remove(index);
    removed.active.set(false);
    Some(removed)
}

struct ControllerState {
    state: State,
    disposed: bool,
    run: Option<Run>,
    listeners: Vec<Listener>,
    status_listeners: Vec<StatusListener>,
    listener_error_handler: Option<ListenerErrorHandler>,
    next_listener: usize,
    /// The frame-scheduler ticker of a [`AnimationController::with_vsync`]
    /// controller.
    ticker: Option<Ticker>,
    external_ticker_policy: bool,
    /// The future of the current run (Flutter's `TickerFuture`).
    future: Option<TickerFuture>,
    #[cfg(debug_assertions)]
    allocation: Option<incular_core::memory::allocations::ObjectLifetime>,
}

impl ControllerState {
    fn new(state: State) -> Self {
        Self {
            state,
            disposed: false,
            run: None,
            listeners: Vec::new(),
            status_listeners: Vec::new(),
            listener_error_handler: None,
            next_listener: 0,
            ticker: None,
            external_ticker_policy: false,
            future: None,
            #[cfg(debug_assertions)]
            allocation: Some(incular_core::memory::allocations::ObjectLifetime::new(
                "animation",
                "AnimationController",
            )),
        }
    }
}

impl Default for ControllerState {
    fn default() -> Self {
        Self::new(State::default())
    }
}

impl Drop for ControllerState {
    fn drop(&mut self) {
        #[cfg(debug_assertions)]
        drop(self.allocation.take());
        // The controller has its own run future, independent of its optional
        // scheduler ticker. Dropping only the ticker would leave orCancel
        // waiters on the controller's run pending.
        drop(self.ticker.take());
        if let Some(future) = self.future.take() {
            future.resolve(false);
        }
    }
}

/// A cloneable controller advanced by timestamps.
///
/// `tick` is deterministic and can be driven by a frame scheduler, a test
/// clock, or a native animation callback. Values are always kept inside the
/// configured bounds.
/// Dropping the last handle cancels an unfinished run. Use [Self::dispose]
/// to shut down all clones or release callbacks that captured a handle.
#[derive(Clone, Default)]
pub struct AnimationController {
    changes: incular_core::reactivity::DependencySource,
    inner: Rc<RefCell<ControllerState>>,
}

impl fmt::Debug for AnimationController {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let controller = self.inner.borrow();
        let state = &controller.state;
        formatter
            .debug_struct("AnimationController")
            .field("value", &state.value)
            .field("status", &state.status)
            .field("duration", &state.duration)
            .field("lower_bound", &state.lower_bound)
            .field("upper_bound", &state.upper_bound)
            .field("disposed", &controller.disposed)
            .finish()
    }
}

impl fmt::Display for AnimationController {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let controller = self.inner.borrow();
        let symbol = controller.state.status.diagnostic_symbol();
        write!(
            f,
            "AnimationController({symbol} {:.3}",
            controller.state.value
        )?;
        if controller.run.is_none() {
            f.write_str("; paused")?;
        }
        if controller.disposed {
            f.write_str("; DISPOSED")?;
        } else if controller.ticker.as_ref().is_some_and(Ticker::muted) {
            f.write_str("; silenced")?;
        }
        f.write_str(")")
    }
}

impl PartialEq for AnimationController {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.inner, &other.inner)
    }
}

/// A repeated disposal attempt with the controller identity that failed.
#[derive(Clone, Debug)]
pub struct AnimationControllerDisposeError {
    controller: AnimationController,
}

impl AnimationControllerDisposeError {
    /// The named diagnostic property and the original disposed controller.
    pub fn diagnostic_property(&self) -> (&'static str, &AnimationController) {
        (
            "The following AnimationController object was disposed multiple times",
            &self.controller,
        )
    }
}

impl fmt::Display for AnimationControllerDisposeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "AnimationController.dispose() called more than once.")?;
        writeln!(
            f,
            "A given AnimationController cannot be disposed more than once."
        )?;
        writeln!(
            f,
            "The following AnimationController object was disposed multiple"
        )?;
        writeln!(f, "times:")?;
        write!(f, "  {}", self.controller)
    }
}

impl std::error::Error for AnimationControllerDisposeError {}

enum MissingDuration {
    Forward,
    Reverse,
    AnimateTo,
    AnimateBack,
}

impl MissingDuration {
    #[cold]
    #[track_caller]
    fn reject(self) -> ! {
        // The diagnostic body follows the pinned Flutter controller. Rust's
        // panic mechanism supplies the surrounding error type and location.
        let body = match self {
            Self::Forward => concat!(
                "   AnimationController.forward() called with no default duration.\n",
                "   The \"duration\" property should be set, either in the constructor\n",
                "   or later, before calling the forward() function.\n",
            ),
            Self::Reverse => concat!(
                "   AnimationController.reverse() called with no default duration or\n",
                "   reverseDuration.\n",
                "   The \"duration\" or \"reverseDuration\" property should be set,\n",
                "   either in the constructor or later, before calling the reverse()\n",
                "   function.\n",
            ),
            Self::AnimateTo => concat!(
                "   AnimationController.animateTo() called with no explicit duration\n",
                "   and no default duration.\n",
                "   Either the \"duration\" argument to the animateTo() method should\n",
                "   be provided, or the \"duration\" property should be set, either in\n",
                "   the constructor or later, before calling the animateTo()\n",
                "   function.\n",
            ),
            Self::AnimateBack => concat!(
                "   AnimationController.animateBack() called with no explicit\n",
                "   duration and no default duration or reverseDuration.\n",
                "   Either the \"duration\" argument to the animateBack() method should\n",
                "   be provided, or the \"duration\" or \"reverseDuration\" property\n",
                "   should be set, either in the constructor or later, before calling\n",
                "   the animateBack() function.\n",
            ),
        };
        panic!("{body}");
    }
}

impl AnimationController {
    #[track_caller]
    fn live_inner_mut(&self) -> RefMut<'_, ControllerState> {
        let controller = self.inner.borrow_mut();
        assert!(
            !controller.disposed,
            "AnimationController used after dispose"
        );
        controller
    }

    #[track_caller]
    fn assert_live(&self) {
        assert!(
            !self.is_disposed(),
            "AnimationController used after dispose"
        );
    }

    /// Releases the run, ticker and manual listeners for all handles.
    ///
    /// A pending animation is canceled. A disposed controller cannot be
    /// reused. Reading its last value remains possible through another handle.
    #[track_caller]
    pub fn dispose(&self) {
        if let Err(error) = self.try_dispose() {
            panic!("{error}");
        }
    }

    /// Disposes the controller once, or reports the original controller on
    /// a repeated attempt without changing its last value.
    pub fn try_dispose(&self) -> Result<(), AnimationControllerDisposeError> {
        #[cfg(debug_assertions)]
        let allocation;
        let (ticker, future, run, listeners, status_listeners, error_handler) = {
            let mut controller = self.inner.borrow_mut();
            if controller.disposed {
                return Err(AnimationControllerDisposeError {
                    controller: self.clone(),
                });
            }
            controller.disposed = true;
            controller.state.started_at = None;
            controller.state.pending_start = false;
            for entry in &controller.listeners {
                entry.active.set(false);
            }
            for entry in &controller.status_listeners {
                entry.active.set(false);
            }
            #[cfg(debug_assertions)]
            {
                allocation = controller.allocation.take();
            }
            (
                controller.ticker.take(),
                controller.future.take(),
                controller.run.take(),
                std::mem::take(&mut controller.listeners),
                std::mem::take(&mut controller.status_listeners),
                controller.listener_error_handler.take(),
            )
        };
        // A future or a callback's captures can reenter this controller on
        // release. Never drop those resources with the state mutably borrowed.
        drop(ticker);
        if let Some(future) = future {
            future.resolve(false);
        }
        drop((run, listeners, status_listeners, error_handler));
        #[cfg(debug_assertions)]
        drop(allocation);
        Ok(())
    }

    #[must_use]
    pub fn is_disposed(&self) -> bool {
        self.inner.borrow().disposed
    }

    #[doc(hidden)]
    pub fn adopt_timeline_from(&self, other: &Self) {
        if Rc::ptr_eq(&self.inner, &other.inner) {
            return;
        }
        let (next, run) = {
            other.assert_live();
            let other = other.inner.borrow();
            (other.state.clone(), other.run.clone())
        };
        let changed = {
            let mut controller = self.live_inner_mut();
            let changed = controller.state != next;
            controller.state = next;
            controller.run = run;
            changed
        };
        if changed {
            self.notify_value(true);
            self.notify_status();
        }
        self.sync_ticker();
    }

    #[must_use]
    pub fn new(duration: Duration) -> Self {
        Self::with_bounds(duration, 0.0, 1.0)
    }

    #[must_use]
    pub fn with_bounds(duration: Duration, lower_bound: f32, upper_bound: f32) -> Self {
        let (lower_bound, upper_bound) = normalize_bounds(lower_bound, upper_bound);
        let state = State {
            duration: Some(duration),
            lower_bound,
            upper_bound,
            value: f64::from(lower_bound),
            ..State::default()
        };
        Self {
            changes: incular_core::reactivity::DependencySource::default(),
            inner: Rc::new(RefCell::new(ControllerState::new(state))),
        }
    }

    /// Creates a controller with no default duration. Explicit timings,
    /// simulations and a reverse-only duration can still drive it.
    #[must_use]
    pub fn without_duration() -> Self {
        let controller = Self::new(Duration::ZERO);
        controller.set_optional_duration(None);
        controller
    }

    /// Flutter's `AnimationController.unbounded`: no bounds, value 0, for
    /// physics simulations. Like Flutter, it preserves its timing when
    /// animations are disabled.
    #[must_use]
    pub fn unbounded() -> Self {
        let controller = Self::without_duration();
        {
            let mut inner = controller.inner.borrow_mut();
            let state = &mut inner.state;
            state.lower_bound = f32::NEG_INFINITY;
            state.upper_bound = f32::INFINITY;
            state.value = 0.;
            state.status = AnimationStatus::Forward;
            state.reported_status = AnimationStatus::Forward;
            state.animation_behavior = AnimationBehavior::Preserve;
        }
        controller
    }

    /// Flutter's `value:` constructor argument: starts at `value` (clamped),
    /// with the status that value implies.
    #[must_use]
    pub fn with_value(self, value: f32) -> Self {
        {
            let mut controller = self.live_inner_mut();
            let state = &mut controller.state;
            state.value = clamp_finite(value, state);
            state.status = state.status_at(state.value);
            // Flutter's `_lastReportedStatus` starts at dismissed whatever the
            // initial value is, so the first status change reaches listeners.
        }
        self
    }

    /// Flutter's `reverseDuration`: the duration of `reverse` and of
    /// `animate_back` runs, when set.
    #[must_use]
    pub fn with_reverse_duration(self, duration: Duration) -> Self {
        self.live_inner_mut().state.reverse_duration = Some(duration);
        self
    }

    #[must_use]
    pub fn reverse_duration(&self) -> Option<Duration> {
        self.inner.borrow().state.reverse_duration
    }

    pub fn set_reverse_duration(&self, duration: Option<Duration>) {
        self.live_inner_mut().state.reverse_duration = duration;
    }

    /// Flutter's `vsync:`: ticks this controller from the frame scheduler
    /// while it runs, so it animates without a ticking widget around it and
    /// keeps the runtime producing frames until it stops.
    #[must_use]
    pub fn with_vsync(self) -> Self {
        self.resync();
        self
    }

    /// A vsync controller whose owner, rather than its observing widgets,
    /// supplies the ticker policy. Route transitions use their navigator.
    #[doc(hidden)]
    #[must_use]
    pub fn with_external_ticker_policy(self) -> Self {
        self.live_inner_mut().external_ticker_policy = true;
        self.with_vsync()
    }

    #[doc(hidden)]
    #[must_use]
    pub fn has_external_ticker_policy(&self) -> bool {
        self.inner.borrow().external_ticker_policy
    }

    /// Replaces the scheduler ticker without interrupting the active run.
    pub fn resync(&self) {
        self.resync_with(|_| {});
    }

    /// Like `resync`, but configures the new ticker before it receives the
    /// existing run. For example, an owning scope can set its muted policy.
    pub fn resync_with(&self, configure: impl FnOnce(&Ticker)) {
        let ticker = Ticker::with_frame_time(self.scheduler_callback());
        configure(&ticker);
        self.install_scheduler_ticker(ticker);
    }

    /// Uses a ticker supplied by the owner rather than an independent one.
    /// The provider's policy applies even when the controller is not being
    /// observed by a widget.
    pub fn with_vsync_provider(
        self,
        provider: &TickerProvider,
    ) -> Result<Self, TickerProviderError> {
        self.resync_with_provider(provider)?;
        Ok(self)
    }

    /// Transfers the running timeline to a different provider. If the new
    /// provider rejects allocation, the current ticker is left untouched.
    pub fn resync_with_provider(
        &self,
        provider: &TickerProvider,
    ) -> Result<(), TickerProviderError> {
        let ticker = provider.create_ticker_with_frame_time(self.scheduler_callback())?;
        self.live_inner_mut().external_ticker_policy = true;
        self.install_scheduler_ticker(ticker);
        Ok(())
    }

    fn scheduler_callback(&self) -> impl FnMut(Instant, Duration) + 'static + use<> {
        self.assert_live();
        let weak = WeakController {
            changes: self.changes.clone(),
            inner: Rc::downgrade(&self.inner),
        };
        move |now, _| {
            if let Some(controller) = weak.upgrade() {
                controller.tick(now);
            }
        }
    }

    fn install_scheduler_ticker(&self, ticker: Ticker) {
        assert!(
            !ticker.is_active(),
            "the replacement ticker must be inactive"
        );
        {
            let mut owner = self.live_inner_mut();
            if let Some(old) = owner.ticker.take() {
                ticker.absorb_ticker(&old);
            }
            owner.ticker = Some(ticker);
        }
        self.sync_ticker();
    }

    /// Whether the controller ticks itself from the frame scheduler.
    #[must_use]
    pub fn has_vsync(&self) -> bool {
        self.inner.borrow().ticker.is_some()
    }

    /// Flutter `TickerMode`: a muted controller keeps time but its value
    /// stops changing until it is unmuted. Only a
    /// [`with_vsync`](Self::with_vsync) controller has a ticker to mute.
    pub fn set_ticker_muted(&self, muted: bool) {
        if let Some(ticker) = &self.inner.borrow().ticker {
            ticker.set_muted(muted);
        }
    }

    /// Whether this controller's scheduler ticker asks for forced frames.
    #[must_use]
    pub fn ticker_force_frames(&self) -> bool {
        self.inner
            .borrow()
            .ticker
            .as_ref()
            .is_some_and(Ticker::force_frames)
    }

    /// Applies the enclosing widget ticker policy without restarting the run.
    pub fn set_ticker_force_frames(&self, force_frames: bool) {
        if let Some(ticker) = &self.inner.borrow().ticker {
            ticker.set_force_frames(force_frames);
        }
    }

    /// Flutter's `animateWith`: from the next [`Self::tick`], the value
    /// follows `simulation` (clamped to the bounds) until it is done, which
    /// completes the animation.
    pub fn animate_with(&self, simulation: impl Simulation + 'static) -> TickerFuture {
        self.animate_with_shared(Rc::new(simulation), true)
    }

    /// Flutter's `animateBackWith`: [`Self::animate_with`] in the reverse
    /// direction, so the animation is dismissed when the simulation is done.
    pub fn animate_back_with(&self, simulation: impl Simulation + 'static) -> TickerFuture {
        self.animate_with_shared(Rc::new(simulation), false)
    }

    /// Starts a type-erased simulation that owns its own timing.
    /// `forward` selects whether its terminal status is Completed or Dismissed.
    #[doc(hidden)]
    pub fn animate_with_shared(
        &self,
        simulation: Rc<dyn Simulation>,
        forward: bool,
    ) -> TickerFuture {
        self.start_run(None, Run::Simulation(simulation), forward)
    }

    /// Sets how the controller reacts to [`disable_animations`] (Flutter
    /// `animationBehavior`, default [`AnimationBehavior::Normal`]).
    #[must_use]
    pub fn with_animation_behavior(self, behavior: AnimationBehavior) -> Self {
        self.live_inner_mut().state.animation_behavior = behavior;
        self
    }

    #[must_use]
    pub fn animation_behavior(&self) -> AnimationBehavior {
        self.inner.borrow().state.animation_behavior
    }

    /// The configured default duration, or zero if absent.
    /// Use `optional_duration` to distinguish an explicit zero.
    #[must_use]
    pub fn duration(&self) -> Duration {
        self.optional_duration().unwrap_or_default()
    }

    /// The configured default duration, including explicit zero.
    #[must_use]
    pub fn optional_duration(&self) -> Option<Duration> {
        self.inner.borrow().state.duration
    }

    pub fn set_duration(&self, duration: Duration) {
        self.set_optional_duration(Some(duration));
    }

    pub fn set_optional_duration(&self, duration: Option<Duration>) {
        self.live_inner_mut().state.duration = duration;
    }

    #[must_use]
    pub fn bounds(&self) -> (f32, f32) {
        let inner = self.inner.borrow();
        (inner.state.lower_bound, inner.state.upper_bound)
    }

    pub fn set_bounds(&self, lower_bound: f32, upper_bound: f32) {
        let (lower_bound, upper_bound) = normalize_bounds(lower_bound, upper_bound);
        let changed = {
            let mut controller = self.live_inner_mut();
            let old = controller.state.value;
            controller.state.lower_bound = lower_bound;
            controller.state.upper_bound = upper_bound;
            controller.state.value = controller.state.clamp(old);
            controller.state.value != old
        };
        if changed {
            self.notify_value(true);
        }
    }

    /// Flutter `forward()`, timed from `now`.
    pub fn forward(&self, now: Instant) -> TickerFuture {
        self.forward_at(Some(now))
    }

    /// Flutter `reverse()`, timed from `now`.
    pub fn reverse(&self, now: Instant) -> TickerFuture {
        self.reverse_at(Some(now))
    }

    /// [`Self::forward`] timed from the next [`Self::tick`], as Flutter's
    /// `forward()` starts its ticker on the next frame. For callers, such as
    /// gesture handlers, that have no frame timestamp.
    pub fn forward_on_next_tick(&self) -> TickerFuture {
        self.forward_at(None)
    }

    /// [`Self::reverse`] timed from the next [`Self::tick`].
    pub fn reverse_on_next_tick(&self) -> TickerFuture {
        self.reverse_at(None)
    }

    /// Flutter `forward(from:)`: publishes the assigned value and status
    /// before animating the remaining distance to the upper bound.
    pub fn forward_from(&self, now: Instant, from: f32) -> TickerFuture {
        self.start_direction_from(Some(now), from, true)
    }

    /// Flutter `reverse(from:)`: publishes the assigned value and status
    /// before animating the remaining distance to the lower bound.
    pub fn reverse_from(&self, now: Instant, from: f32) -> TickerFuture {
        self.start_direction_from(Some(now), from, false)
    }

    /// Starts from an assigned value on the next tick, going forward.
    pub fn forward_from_on_next_tick(&self, from: f32) -> TickerFuture {
        self.start_direction_from(None, from, true)
    }

    /// Starts from an assigned value on the next tick, going backward.
    pub fn reverse_from_on_next_tick(&self, from: f32) -> TickerFuture {
        self.start_direction_from(None, from, false)
    }

    /// Flutter `toggle()`: reverses a controller that is running forward or
    /// completed, and runs any other forward.
    pub fn toggle(&self, now: Instant) -> TickerFuture {
        self.toggle_at(Some(now))
    }

    /// [`Self::toggle`] timed from the next [`Self::tick`].
    pub fn toggle_on_next_tick(&self) -> TickerFuture {
        self.toggle_at(None)
    }

    /// Flutter `animateTo(target)`: runs forward in direction to `target`
    /// (clamped to the bounds) over the share of the duration it covers, so
    /// the animation completes there, even below the current value.
    pub fn animate_to(&self, now: Instant, target: f32) -> TickerFuture {
        self.animate_to_internal(Some(now), target, None, None, true)
    }

    /// Flutter `animateTo(target, duration:, curve:)`.
    pub fn animate_to_curved(
        &self,
        now: Instant,
        target: f32,
        duration: Option<Duration>,
        curve: Curve,
    ) -> TickerFuture {
        self.animate_to_internal(Some(now), target, duration, Some(curve), true)
    }

    /// [`Self::animate_to`] timed from the next [`Self::tick`].
    pub fn animate_to_on_next_tick(&self, target: f32) -> TickerFuture {
        self.animate_to_internal(None, target, None, None, true)
    }

    /// [`Self::animate_to_curved`] timed from the next [`Self::tick`] (a
    /// vsync controller starts on the frame being produced, if any).
    pub fn animate_to_on_next_tick_curved(
        &self,
        target: f32,
        duration: Option<Duration>,
        curve: Curve,
    ) -> TickerFuture {
        self.animate_to_internal(None, target, duration, Some(curve), true)
    }

    /// Flutter `animateBack(target)`: [`Self::animate_to`] in the reverse
    /// direction, ending dismissed and timed by the reverse duration.
    pub fn animate_back(&self, now: Instant, target: f32) -> TickerFuture {
        self.animate_to_internal(Some(now), target, None, None, false)
    }

    /// Flutter `animateBack(target, duration:, curve:)`.
    pub fn animate_back_curved(
        &self,
        now: Instant,
        target: f32,
        duration: Option<Duration>,
        curve: Curve,
    ) -> TickerFuture {
        self.animate_to_internal(Some(now), target, duration, Some(curve), false)
    }

    /// [`Self::animate_back`] timed from the next [`Self::tick`].
    pub fn animate_back_on_next_tick(&self, target: f32) -> TickerFuture {
        self.animate_to_internal(None, target, None, None, false)
    }

    /// Drives from the current value to `target`; an alias for
    /// [`Self::animate_to`] for callers building animation graphs.
    pub fn drive(&self, now: Instant, target: f32) -> TickerFuture {
        self.animate_to(now, target)
    }

    /// Drives an explicit interval, resetting the current value to `from`.
    pub fn drive_range(&self, now: Instant, from: f32, to: f32) -> TickerFuture {
        self.set_value(from);
        self.animate_to(now, to)
    }

    /// Flutter `repeat(reverse:)`: cycles between the bounds, starting from
    /// the current value, until stopped. When `reverse` is true, every other
    /// cycle runs backwards.
    pub fn repeat(&self, now: Instant, reverse: bool) -> TickerFuture {
        self.repeat_with(now, RepeatOptions::default().reverse(reverse))
    }

    /// Flutter `repeat(min:, max:, reverse:, period:, count:)`.
    ///
    /// In debug builds, a count of zero panics before canceling any active run.
    pub fn repeat_with(&self, now: Instant, options: RepeatOptions) -> TickerFuture {
        self.repeat_at(Some(now), options)
    }

    /// Starts a finite repeat from a signed count supplied by a host
    /// or Flutter-compatible configuration. Invalid counts are rejected
    /// before the current value, ticker, or run can be changed.
    ///
    /// # Panics
    /// Panics if the count is not positive or exceeds `u32::MAX`.
    pub fn repeat_with_signed_count(
        &self,
        now: Instant,
        options: RepeatOptions,
        count: i64,
    ) -> TickerFuture {
        assert!(count > 0, "repeat count must be greater than zero");
        let count = u32::try_from(count).expect("repeat count exceeds the supported cycle range");
        self.repeat_with(now, options.count(count))
    }

    /// [`Self::repeat_with`] timed from the next [`Self::tick`].
    pub fn repeat_on_next_tick(&self, options: RepeatOptions) -> TickerFuture {
        self.repeat_at(None, options)
    }

    /// Alias documenting that `repeat` remains active until stopped.
    pub fn repeat_forever(&self, now: Instant, reverse: bool) -> TickerFuture {
        self.repeat(now, reverse)
    }

    /// Lets a repeating animation finish the cycle it is in and complete
    /// there, instead of stopping mid-cycle.
    pub fn stop_repeat(&self) {
        let mut controller = self.live_inner_mut();
        let elapsed = controller.state.last_elapsed.as_secs_f64();
        if let Some(Run::Repeating {
            period,
            initial_t,
            count,
            ..
        }) = &mut controller.run
        {
            let cycles = (((elapsed + *initial_t) / *period).floor() as u32).saturating_add(1);
            *count = Some(count.map_or(cycles, |count| count.min(cycles)));
        }
    }

    /// Flutter `fling(velocity:)`: drives towards the upper bound (or the
    /// lower one for a negative velocity) on a critically damped spring,
    /// starting at `velocity` units per second.
    pub fn fling(&self, now: Instant, velocity: f32) -> TickerFuture {
        self.fling_with(now, velocity, None, None)
    }

    /// Flutter `fling(velocity:, springDescription:, animationBehavior:)`.
    pub fn fling_with(
        &self,
        now: Instant,
        velocity: f32,
        spring: Option<SpringDescription>,
        behavior: Option<AnimationBehavior>,
    ) -> TickerFuture {
        self.fling_at(Some(now), velocity, spring, behavior)
    }

    /// [`Self::fling`] timed from the next [`Self::tick`].
    pub fn fling_on_next_tick(&self, velocity: f32) -> TickerFuture {
        self.fling_at(None, velocity, None, None)
    }

    /// Stops the running animation without changing its value or status, and
    /// without notifying listeners, as Flutter's `stop` does. The run's
    /// [`TickerFuture`] is canceled.
    pub fn stop(&self) {
        self.stop_with_canceled(true);
    }

    /// Stops without changing the value or status. With `canceled: false`,
    /// the active run's future completes normally instead of canceling.
    /// The ticker is stopped before resolution so a completion callback can
    /// safely start a new run.
    pub fn stop_with_canceled(&self, canceled: bool) {
        let future = {
            let mut controller = self.live_inner_mut();
            controller.run = None;
            controller.state.started_at = None;
            controller.state.pending_start = false;
            controller.future.take()
        };
        self.sync_ticker();
        if let Some(future) = future {
            future.resolve(!canceled);
        }
    }

    /// Flutter `reset()`: sets the value to the lower bound.
    pub fn reset(&self) {
        let lower = self.inner.borrow().state.lower_bound;
        self.set_value(lower);
    }

    /// Flutter's `value` setter: stops the animation and sets the value
    /// (clamped), with the status that value implies.
    pub fn set_value(&self, value: f32) {
        self.stop();
        let changed = {
            let mut controller = self.inner.borrow_mut();
            let state = &mut controller.state;
            let old = (state.value, state.status);
            state.value = clamp_finite(value, state);
            state.status = state.status_at(state.value);
            (state.value, state.status) != old
        };
        // Flutter's setter notifies value listeners even when the value is
        // unchanged; dependents are invalidated only by a real change.
        self.notify_value(changed);
        self.notify_status();
    }

    /// Advances the controller and returns whether value or status changed.
    /// Value listeners hear every tick of a run, as Flutter's `_tick` does.
    pub fn tick(&self, now: Instant) -> bool {
        let mut completed = None;
        let (changed, finished) = {
            let mut controller = self.inner.borrow_mut();
            let Some(run) = controller.run.clone() else {
                return false;
            };
            let state = &mut controller.state;
            let started = match state.started_at {
                Some(started) => started,
                None if state.pending_start => {
                    state.pending_start = false;
                    state.started_at = Some(now);
                    now
                }
                None => return false,
            };
            let elapsed = now.saturating_duration_since(started);
            state.last_elapsed = elapsed;
            let t = elapsed.as_secs_f64();
            let old = (state.value, state.status);
            let (x, direction) = run.x(t);
            if let Some(forward) = direction {
                state.forward = forward;
                state.status = if forward {
                    AnimationStatus::Forward
                } else {
                    AnimationStatus::Reverse
                };
            }
            state.value = state.clamp(x);
            let finished = run.is_done(t);
            if finished {
                state.status = if state.forward {
                    AnimationStatus::Completed
                } else {
                    AnimationStatus::Dismissed
                };
                state.started_at = None;
                controller.run = None;
                completed = controller.future.take();
            }
            let state = &controller.state;
            ((state.value, state.status) != old, finished)
        };
        self.notify_value(changed);
        self.notify_status();
        if finished {
            self.sync_ticker();
        }
        if let Some(future) = completed {
            future.resolve(true);
        }
        changed
    }

    /// Current value projected to Incular's layout and painting scalar type.
    #[must_use]
    pub fn value(&self) -> f32 {
        self.value_f64() as f32
    }

    /// Current value before projection to a 32-bit rendering scalar.
    ///
    /// Linear interpolation keeps its double-precision clock and value.
    /// Custom curves and simulations still use their own output precision.
    #[must_use]
    pub fn value_f64(&self) -> f64 {
        self.changes.track();
        self.inner.borrow().state.value
    }

    #[must_use]
    pub fn status(&self) -> AnimationStatus {
        self.changes.track();
        self.inner.borrow().state.status
    }

    /// Whether the animation is currently running, as Flutter's `isAnimating`.
    /// A stopped animation keeps its forward or reverse status.
    #[must_use]
    pub fn is_active(&self) -> bool {
        let controller = self.inner.borrow();
        controller.run.is_some() && controller.state.running()
    }

    /// Flutter `isAnimating`.
    #[must_use]
    pub fn is_animating(&self) -> bool {
        self.is_active()
    }

    #[must_use]
    pub fn is_completed(&self) -> bool {
        self.status() == AnimationStatus::Completed
    }

    #[must_use]
    pub fn is_dismissed(&self) -> bool {
        self.status() == AnimationStatus::Dismissed
    }

    /// Flutter `isForwardOrCompleted`.
    #[must_use]
    pub fn is_forward_or_completed(&self) -> bool {
        self.status().is_forward_or_completed()
    }

    /// How many times the status has come to rest. Animation graph nodes
    /// compare it to see that a run ended between two reads.
    #[doc(hidden)]
    #[must_use]
    pub fn rest_count(&self) -> u64 {
        self.inner.borrow().state.rests
    }

    /// Flutter `velocity`: units per second of the running animation, 0
    /// when stopped.
    #[must_use]
    pub fn velocity(&self) -> f32 {
        let controller = self.inner.borrow();
        match &controller.run {
            Some(run) if controller.state.running() => {
                run.dx(controller.state.last_elapsed.as_secs_f64()) as f32
            }
            _ => 0.0,
        }
    }

    /// Flutter `lastElapsedDuration`: time into the current run at its last
    /// tick.
    #[must_use]
    pub fn elapsed(&self) -> Duration {
        self.inner.borrow().state.last_elapsed
    }

    /// Whether the current run would have finished if the controller were
    /// ticked at `now`, without ticking it. False when no run is in flight
    /// or the run has not started yet (it starts on its first tick). Lets a
    /// frame driver act on this frame's status before the frame's own tick,
    /// as Flutter's transient callbacks run before the build phase.
    #[must_use]
    pub fn is_done_at(&self, now: Instant) -> bool {
        let controller = self.inner.borrow();
        let (Some(run), Some(started)) = (&controller.run, controller.state.started_at) else {
            return false;
        };
        run.is_done(now.saturating_duration_since(started).as_secs_f64())
    }

    /// Sets the curve `forward`, `reverse`, `toggle` and `repeat` ease
    /// with. Flutter's controller is linear; ease it with a
    /// `CurvedAnimation` to keep that model.
    pub fn set_curve(&self, curve: Curve) {
        self.live_inner_mut().state.curve = curve;
    }

    #[must_use]
    pub fn curve(&self) -> Curve {
        self.inner.borrow().state.curve.clone()
    }

    /// Observes value changes until the returned token is dropped.
    pub fn observe(
        &self,
        listener: impl Fn(f32) + 'static,
    ) -> incular_core::reactivity::Subscription {
        self.assert_live();
        let inner = Rc::downgrade(&self.inner);
        self.changes.subscribe((), move || {
            if let Some(inner) = inner.upgrade() {
                let value = {
                    let controller = inner.borrow();
                    (!controller.disposed).then_some(controller.state.value as f32)
                };
                if let Some(value) = value {
                    listener(value);
                }
            }
        })
    }

    /// Low-level manual registration. Prefer `observe` for owned listeners.
    pub fn add_listener(&self, listener: impl Fn(f32) + 'static) -> usize {
        let mut controller = self.live_inner_mut();
        let id = next_listener_id(&mut controller);
        controller.listeners.push(Rc::new(ListenerRegistration {
            id,
            active: Cell::new(true),
            shared: None,
            callback: listener,
        }));
        id
    }

    /// Registers the same shared value callback only once per dispatch.
    /// Repeated adds using the same `Rc` return its existing ID. Remove
    /// that ID once for each add to release all registrations.
    pub fn add_shared_listener(&self, listener: Rc<dyn Fn(f32)>) -> usize {
        let key = Rc::as_ptr(&listener).cast::<()>();
        let mut controller = self.live_inner_mut();
        for entry in &controller.listeners {
            if let Some(shared) = &entry.shared
                && shared.key == key
            {
                shared.registrations.set(
                    shared
                        .registrations
                        .get()
                        .checked_add(1)
                        .expect("too many shared listeners"),
                );
                return entry.id;
            }
        }
        let id = next_listener_id(&mut controller);
        controller.listeners.push(Rc::new(ListenerRegistration {
            id,
            active: Cell::new(true),
            shared: Some(Box::new(SharedListenerIdentity {
                key,
                registrations: Cell::new(1),
            })),
            callback: move |value| listener(value),
        }));
        id
    }

    pub fn remove_listener(&self, id: usize) -> bool {
        let removed = remove_registration(&mut self.inner.borrow_mut().listeners, id);
        removed.is_some()
    }

    /// Flutter `addStatusListener`: called whenever the status changes.
    pub fn add_status_listener(&self, listener: impl Fn(AnimationStatus) + 'static) -> usize {
        let mut controller = self.live_inner_mut();
        let id = next_listener_id(&mut controller);
        controller
            .status_listeners
            .push(Rc::new(ListenerRegistration {
                id,
                active: Cell::new(true),
                shared: None,
                callback: listener,
            }));
        id
    }

    /// Shared status callbacks retain distinct registrations, so adding
    /// the same callback twice delivers the status to it twice.
    pub fn add_shared_status_listener(&self, listener: Rc<dyn Fn(AnimationStatus)>) -> usize {
        self.add_status_listener(move |status| listener(status))
    }

    /// Receives caught manual-listener failures. The panic hook is still
    /// called by Rust; a handler lets an embedder present the original
    /// payload and whether it came from a value or status observer.
    /// Like other unwind recovery, this is not available with panic=abort.
    pub fn set_listener_error_handler(&self, handler: impl Fn(AnimationListenerError) + 'static) {
        let previous = self
            .live_inner_mut()
            .listener_error_handler
            .replace(Rc::new(handler));
        drop(previous);
    }

    pub fn clear_listener_error_handler(&self) {
        let previous = self.inner.borrow_mut().listener_error_handler.take();
        drop(previous);
    }

    /// Flutter `removeStatusListener`.
    pub fn remove_status_listener(&self, id: usize) -> bool {
        let removed = remove_registration(&mut self.inner.borrow_mut().status_listeners, id);
        removed.is_some()
    }

    fn forward_at(&self, now: Option<Instant>) -> TickerFuture {
        self.require_direction_duration(true);
        let upper = self.inner.borrow().state.upper_bound;
        self.animate_to_internal(now, upper, None, None, true)
    }

    fn reverse_at(&self, now: Option<Instant>) -> TickerFuture {
        self.require_direction_duration(false);
        let lower = self.inner.borrow().state.lower_bound;
        self.animate_to_internal(now, lower, None, None, false)
    }

    #[track_caller]
    fn require_direction_duration(&self, forward: bool) {
        self.assert_live();
        if self.inner.borrow().state.duration_for(forward).is_none() {
            if forward {
                MissingDuration::Forward.reject();
            } else {
                MissingDuration::Reverse.reject();
            }
        }
    }

    fn start_direction_from(&self, now: Option<Instant>, from: f32, forward: bool) -> TickerFuture {
        self.require_direction_duration(forward);
        // The direction also applies to interpreting the assigned value.
        // Observers of an interior assignment therefore see the requested
        // direction immediately, without two opposing status events.
        self.live_inner_mut().state.forward = forward;
        self.set_value(from);
        if forward {
            self.forward_at(now)
        } else {
            self.reverse_at(now)
        }
    }

    fn toggle_at(&self, now: Option<Instant>) -> TickerFuture {
        if self.inner.borrow().state.status.is_forward_or_completed() {
            self.reverse_at(now)
        } else {
            self.forward_at(now)
        }
    }

    /// Flutter `_animateToInternal`.
    fn animate_to_internal(
        &self,
        now: Option<Instant>,
        target: f32,
        duration: Option<Duration>,
        curve: Option<Curve>,
        forward: bool,
    ) -> TickerFuture {
        self.assert_live();
        let state = self.inner.borrow().state.clone();
        let scale = behavior_scale(state.animation_behavior);
        // The public rendering value is narrower than the interpolation
        // state. Round-tripping that current value is a no-op target, not
        // a new tiny animation or a reason to snap the retained value.
        // Bounds are exact endpoints, even when a near-bound value has
        // already rounded to the endpoint in rendering coordinates.
        let target = if target.is_finite()
            && target > state.lower_bound
            && target < state.upper_bound
            && target == state.value as f32
        {
            state.value
        } else {
            clamp_finite(target, &state)
        };
        let duration = match duration {
            Some(_) if target == state.value => Duration::ZERO,
            Some(duration) => duration,
            None => {
                let base = state.duration_for(forward).unwrap_or_else(|| {
                    if forward {
                        MissingDuration::AnimateTo.reject()
                    } else {
                        MissingDuration::AnimateBack.reject()
                    }
                });
                base.mul_f64(remaining_fraction(
                    state.value,
                    target,
                    state.lower_bound,
                    state.upper_bound,
                ))
            }
        };
        let curve = curve.unwrap_or_else(|| state.curve.clone());
        if duration.is_zero() {
            // Flutter: a zero-duration run lands on the target at once.
            self.stop();
            let value_changed = {
                let mut controller = self.inner.borrow_mut();
                let state = &mut controller.state;
                let changed = state.value != target;
                state.forward = forward;
                state.value = target;
                changed
            };
            if value_changed {
                // Flutter delivers the value while the old status is still
                // observable. The reactive invalidation below sees both new
                // fields, without broadcasting the value a second time.
                self.notify_value(false);
            }
            let status_changed = {
                let mut controller = self.inner.borrow_mut();
                let state = &mut controller.state;
                let old = state.status;
                state.status = if state.forward {
                    AnimationStatus::Completed
                } else {
                    AnimationStatus::Dismissed
                };
                state.status != old
            };
            if value_changed || status_changed {
                self.notify_dependents();
            }
            self.notify_status();
            return TickerFuture::complete();
        }
        self.start_run(
            now,
            Run::Interpolation {
                begin: state.value,
                end: target,
                duration: duration.as_secs_f64() * scale,
                curve,
            },
            forward,
        )
    }

    fn repeat_at(&self, now: Option<Instant>, options: RepeatOptions) -> TickerFuture {
        debug_assert!(
            options.count != Some(0),
            "repeat count must be greater than zero"
        );
        let state = self.inner.borrow().state.clone();
        let min = options.min.unwrap_or(state.lower_bound);
        let max = options.max.unwrap_or(state.upper_bound);
        let period = options.period.or(state.duration).expect(
            "AnimationController.repeat() called without an explicit period and with no default duration",
        ).as_secs_f64();
        if period <= 0.0 {
            // Flutter asserts a positive period; without one the controller
            // has no cycle to run, so it rests at the cycle's end.
            self.set_value(max);
            return TickerFuture::complete();
        }
        let (min, max) = (f64::from(min), f64::from(max));
        let initial_t = if max == min {
            0.0
        } else {
            (state.value.clamp(min.min(max), min.max(max)) - min) / (max - min) * period
        };
        self.start_run(
            now,
            Run::Repeating {
                min,
                max,
                reverse: options.reverse,
                period,
                initial_t,
                count: options.count,
                curve: state.curve.clone(),
            },
            true,
        )
    }

    fn fling_at(
        &self,
        now: Option<Instant>,
        velocity: f32,
        spring: Option<SpringDescription>,
        behavior: Option<AnimationBehavior>,
    ) -> TickerFuture {
        let state = self.inner.borrow().state.clone();
        let forward = velocity >= 0.0;
        let target = if forward {
            state.upper_bound + FLING_TOLERANCE.distance
        } else {
            state.lower_bound - FLING_TOLERANCE.distance
        };
        let scale = match behavior.unwrap_or(state.animation_behavior) {
            AnimationBehavior::Normal if disable_animations() => 200.0,
            AnimationBehavior::Normal | AnimationBehavior::Preserve => 1.0,
        };
        let simulation = SpringSimulation::new(
            spring.unwrap_or_else(fling_spring),
            state.value as f32,
            target,
            velocity * scale,
            FLING_TOLERANCE,
        );
        self.start_run(now, Run::Simulation(Rc::new(simulation)), forward)
    }

    /// Flutter `_startSimulation`: the value jumps to the run's start and the
    /// status to the direction of travel.
    fn start_run(&self, now: Option<Instant>, run: Run, forward: bool) -> TickerFuture {
        // Flutter's `stop()` before a new run cancels the old run's future.
        let previous = self.live_inner_mut().future.take();
        if let Some(previous) = previous {
            previous.resolve(false);
        }
        let future = TickerFuture::pending();
        let changed = {
            let mut controller = self.live_inner_mut();
            controller.future = Some(future.clone());
            let start = run.x(0.0);
            let vsync = controller.ticker.is_some();
            let state = &mut controller.state;
            let old = state.value;
            state.forward = start.1.unwrap_or(forward);
            state.value = state.clamp(start.0);
            state.status = if state.forward {
                AnimationStatus::Forward
            } else {
                AnimationStatus::Reverse
            };
            // Flutter `Ticker.start`: a vsync run started while a frame is being
            // produced is timed from that frame; otherwise from the next tick.
            // A widget-ticked controller starts at its first tick, which the
            // tree gives it later in the same frame.
            let now = now.or_else(|| vsync.then(crate::scheduler::current_frame_time).flatten());
            state.started_at = now;
            state.pending_start = now.is_none();
            state.last_elapsed = Duration::ZERO;
            controller.run = Some(run);
            controller.state.value != old
        };
        // Builders that read the value rebuild, and the runtime learns that
        // an animation started. Flutter `_startSimulation` notifies no value
        // listener; a run that moves the value still tells them, which
        // widgets rely on, but a status-only change (a reversal from the
        // same value) reaches only reactive readers and status listeners.
        if changed {
            self.notify_value(true);
        } else {
            self.notify_dependents();
        }
        self.notify_status();
        self.sync_ticker();
        future
    }

    /// Starts or stops the vsync ticker to match whether the controller runs.
    fn sync_ticker(&self) {
        let controller = self.inner.borrow();
        if let Some(ticker) = &controller.ticker {
            let running = controller.run.is_some() && controller.state.running();
            if running && !ticker.is_active() {
                ticker.start();
            } else if !running && ticker.is_active() {
                ticker.stop();
            }
        }
    }

    /// Flutter `notifyListeners` for the value. Listeners hear every call;
    /// reactive dependents are invalidated only when `changed`, so an
    /// unchanged value does not rebuild retained trees.
    fn notify_value(&self, changed: bool) {
        let (listeners, value) = {
            let controller = self.inner.borrow();
            (controller.listeners.clone(), controller.state.value as f32)
        };
        for listener in listeners {
            if listener.active.get()
                && let Err(payload) = catch_unwind(AssertUnwindSafe(|| (listener.callback)(value)))
            {
                self.report_listener_error(AnimationListenerChannel::Value, payload);
            }
        }
        if changed {
            self.notify_dependents();
        }
    }

    fn notify_dependents(&self) {
        if !self.is_disposed() {
            self.changes.notify();
        }
    }

    /// Flutter `_checkStatusChanged`: reports a status that differs from the
    /// last reported one.
    fn notify_status(&self) {
        let (listeners, status) = {
            let mut controller = self.inner.borrow_mut();
            let status = controller.state.status;
            if controller.disposed || controller.state.reported_status == status {
                return;
            }
            controller.state.reported_status = status;
            if !status.is_animating() {
                controller.state.rests += 1;
            }
            (controller.status_listeners.clone(), status)
        };
        // Reactive readers are invalidated by the caller's value-or-status
        // change, so they are not notified twice here.
        for listener in listeners {
            if listener.active.get()
                && let Err(payload) = catch_unwind(AssertUnwindSafe(|| (listener.callback)(status)))
            {
                self.report_listener_error(AnimationListenerChannel::Status, payload);
            }
        }
    }

    fn report_listener_error(
        &self,
        channel: AnimationListenerChannel,
        payload: Box<dyn Any + Send + 'static>,
    ) {
        let handler = self.inner.borrow().listener_error_handler.clone();
        if let Some(handler) = handler {
            handler(AnimationListenerError { channel, payload });
        }
    }

    /// The reactive change source of this controller. Derived animation
    /// nodes subscribe to it.
    pub(crate) fn dependency_source(&self) -> incular_core::reactivity::DependencySource {
        self.changes.clone()
    }
}

/// A controller handle that does not keep the controller alive, for its own
/// vsync ticker.
struct WeakController {
    changes: incular_core::reactivity::DependencySource,
    inner: Weak<RefCell<ControllerState>>,
}

impl WeakController {
    fn upgrade(&self) -> Option<AnimationController> {
        Some(AnimationController {
            changes: self.changes.clone(),
            inner: self.inner.upgrade()?,
        })
    }
}

fn next_listener_id(controller: &mut ControllerState) -> usize {
    let id = controller.next_listener;
    controller.next_listener = controller
        .next_listener
        .checked_add(1)
        .expect("animation listener identity space exhausted");
    id
}

/// Clamps a requested value to the bounds; a non-finite one goes to the
/// lower bound.
fn clamp_finite(value: f32, state: &State) -> f64 {
    if value.is_finite() {
        state.clamp(f64::from(value))
    } else {
        f64::from(state.lower_bound)
    }
}

/// Fraction of the bounded range covered by a run from `from` to `to`, as
/// Flutter's `remainingFraction`. An infinite range counts as the whole span.
/// An empty range covers no distance, so the run takes no time.
fn remaining_fraction(from: f64, to: f64, lower: f32, upper: f32) -> f64 {
    let range = f64::from(upper) - f64::from(lower);
    if !range.is_finite() {
        1.0
    } else if range == 0.0 {
        0.0
    } else {
        (to - from).abs() / range
    }
}

fn normalize_bounds(lower: f32, upper: f32) -> (f32, f32) {
    let lower = finite_or_zero(lower);
    let upper = if upper.is_finite() { upper } else { 1.0 };
    if lower <= upper {
        (lower, upper)
    } else {
        (upper, lower)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn controller_dispose_clears_both_value_and_status_listeners() {
        let controller = AnimationController::new(Duration::from_millis(100)).with_vsync();
        let value_calls = Rc::new(Cell::new(0));
        let status_calls = Rc::new(Cell::new(0));
        let value_capture = Rc::new(());
        let status_capture = Rc::new(());
        let weak_value = Rc::downgrade(&value_capture);
        let weak_status = Rc::downgrade(&status_capture);
        let value_id = controller.add_listener({
            let calls = value_calls.clone();
            move |_| {
                let _capture = &value_capture;
                calls.set(calls.get() + 1);
            }
        });
        let status_id = controller.add_status_listener({
            let calls = status_calls.clone();
            move |_| {
                let _capture = &status_capture;
                calls.set(calls.get() + 1);
            }
        });
        assert_eq!((value_calls.get(), status_calls.get()), (0, 0));

        controller.notify_value(false);
        controller.inner.borrow_mut().state.status = AnimationStatus::Completed;
        controller.notify_status();
        assert_eq!((value_calls.get(), status_calls.get()), (1, 1));

        let retained = controller.clone();
        controller.dispose();
        assert!(retained.is_disposed());
        assert!(weak_value.upgrade().is_none() && weak_status.upgrade().is_none());
        assert!(!retained.remove_listener(value_id));
        assert!(!retained.remove_status_listener(status_id));
        retained.notify_value(false);
        retained.inner.borrow_mut().state.status = AnimationStatus::Reverse;
        retained.notify_status();
        assert_eq!((value_calls.get(), status_calls.get()), (1, 1));
    }

    #[test]
    fn controller_dispose_cancels_vsync_and_an_active_run_with_another_handle_alive() {
        let controller = AnimationController::new(Duration::from_millis(100)).with_vsync();
        let retained = controller.clone();
        let future = controller.forward_on_next_tick();
        let settled = Rc::new(Cell::new(0));
        future.when_complete_or_cancel({
            let settled = settled.clone();
            move || settled.set(settled.get() + 1)
        });
        assert!(retained.has_vsync() && retained.is_animating());
        assert_eq!(settled.get(), 0);

        controller.dispose();

        assert_eq!(settled.get(), 1);
        assert!(future.is_canceled());
        assert!(!retained.has_vsync());
        assert!(!retained.is_animating());
        assert!(!retained.tick(Instant::now()));
        assert!(catch_unwind(AssertUnwindSafe(|| retained.forward_on_next_tick())).is_err());
    }

    #[test]
    fn controller_dispose_from_a_value_listener_stops_the_notification_snapshot() {
        let controller = AnimationController::new(Duration::from_millis(100));
        let calls = Rc::new(Cell::new(0));
        controller.add_listener({
            let controller = controller.clone();
            move |_| controller.dispose()
        });
        controller.add_listener({
            let calls = calls.clone();
            move |_| calls.set(calls.get() + 1)
        });
        let _subscription = controller.observe({
            let calls = calls.clone();
            move |_| calls.set(calls.get() + 1)
        });

        controller.set_value(0.5);

        assert!(controller.is_disposed());
        assert_eq!(controller.value(), 0.5);
        assert_eq!(calls.get(), 0);
    }

    #[test]
    fn controller_dispose_leaves_a_single_line_debug_description() {
        let controller = AnimationController::new(Duration::from_millis(100)).with_vsync();
        controller.dispose();
        let line = format!("{controller:?}");
        assert_eq!(line.lines().count(), 1);
        assert!(line.starts_with("AnimationController {"));
        assert!(line.contains("disposed: true"));
        assert_eq!(controller.value(), 0.0);
    }

    #[test]
    fn controller_dispose_resumes_a_waiter_only_when_the_executor_polls_again() {
        use std::future::Future;
        use std::pin::pin;
        use std::task::{Context, Poll, Waker};

        let controller = AnimationController::new(Duration::from_millis(100)).with_vsync();
        let log = RefCell::new(Vec::new());
        let mut task = pin!(async {
            log.borrow_mut().push("start");
            match controller.forward_on_next_tick().or_cancel().await {
                Ok(()) => log.borrow_mut().push("fail"),
                Err(crate::TickerCanceled) => log.borrow_mut().push("caught"),
            }
            log.borrow_mut().push("end");
        });
        let mut context = Context::from_waker(Waker::noop());
        assert_eq!(task.as_mut().poll(&mut context), Poll::Pending);
        let now = Instant::now();
        for elapsed in [0, 50] {
            let at = now + Duration::from_millis(elapsed);
            crate::scheduler::begin_frame(at);
            crate::scheduler::end_frame(at);
            assert_eq!(task.as_mut().poll(&mut context), Poll::Pending);
            assert_eq!(&*log.borrow(), &["start"]);
        }
        assert_eq!(controller.value(), 0.5);

        controller.dispose();
        assert_eq!(&*log.borrow(), &["start"]);
        assert_eq!(task.as_mut().poll(&mut context), Poll::Ready(()));
        assert_eq!(&*log.borrow(), &["start", "caught", "end"]);
    }
}
