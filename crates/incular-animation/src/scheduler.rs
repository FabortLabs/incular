//! The frame scheduler application code reaches without a runtime handle:
//! Flutter's `Ticker` and the `SchedulerBinding` frame callbacks.
//!
//! Everything here belongs to the UI thread. The runtime drives it once per
//! frame: [`begin_frame`] runs the transient frame callbacks and the tickers
//! before the build, and [`end_frame`] runs the post-frame callbacks after
//! paint. While a ticker runs or a frame callback waits,
//! [`has_scheduled_frame`] keeps the runtime producing frames.

mod ticker_provider;

pub use ticker_provider::{TickerProvider, TickerProviderError, TickerProviderErrorKind};

pub use crate::scheduler_debug::{
    SchedulerDebugFlags, SchedulerDebugFlagsEnabled, clear_scheduler_debug_output,
    debug_assert_all_scheduler_vars_unset, scheduler_debug_flags, set_scheduler_debug_flags,
    set_scheduler_debug_output, try_assert_all_scheduler_vars_unset,
};

use incular_core::{
    ChangeNotifier, ChangeNotifierSubscription, ErrorDescription, FlutterError,
    FlutterErrorDetails, time::Instant,
};
#[cfg(debug_assertions)]
use incular_core::{DiagnosticLevel, ErrorDiagnostic};
use std::{
    cell::{Cell, OnceCell, RefCell},
    collections::VecDeque,
    marker::PhantomData,
    rc::{Rc, Weak},
    time::Duration,
};

pub use crate::ui_tasks::{
    ScheduledTaskError, has_ready_scheduled_task, reset_scheduling_strategy,
    run_one_scheduled_task, schedule_async_task, schedule_task, set_scheduled_task_wake,
    set_scheduling_strategy,
};

mod deadline;
pub use deadline::{FrameDeadlineHandle, next_scheduled_frame_deadline, schedule_frame_deadline};
mod performance_mode;
mod warm_up;
pub use performance_mode::{
    PerformanceMode, PerformanceModeRequestHandle,
    debug_assert_no_pending_performance_mode_requests, debug_requested_performance_mode,
    request_performance_mode,
};
pub use warm_up::schedule_frame_microtask;
#[doc(hidden)]
pub use warm_up::{WarmUpFrame, flush_frame_microtasks, warm_up_frame_pending};

type FrameCallback = Box<dyn FnOnce(Instant)>;
// Do not keep a large one-off callback burst in a thread-local buffer.
const MAX_RETAINED_POST_FRAME_CALLBACKS: usize = 256;

struct FrameCallbackEntry {
    callback: FrameCallback,
    #[cfg(debug_assertions)]
    origin: &'static std::panic::Location<'static>,
}

enum Transient {
    Callback(FrameCallbackEntry),
    Ticker(Weak<TickerState>),
}

type TransientBatch = VecDeque<(FrameCallbackId, Transient)>;

struct Scheduler {
    frame_callbacks: TransientBatch,
    /// Ticker demand may be withdrawn, unlike an explicit frame request.
    queued_ticker_count: usize,
    /// Reuse the previous dispatch buffer. Running tickers enqueue one
    /// lightweight weak reference each, not a heap-allocated closure.
    spare_callbacks: TransientBatch,
    /// Each dispatch owns a snapshot. Drop the scheduler borrow while
    /// invoking members so new callbacks can be registered or canceled.
    active_frame_callbacks: Vec<TransientBatch>,
    post_frame_callbacks: Vec<FrameCallback>,
    spare_post_frame_callbacks: Vec<FrameCallback>,
    persistent_callbacks: Vec<Rc<dyn Fn(Instant)>>,
    /// The timestamp remains valid through the last post-frame callback.
    frame_time: Option<Instant>,
    post_frame_active: bool,
    next_callback: u64,
    frame_requested: bool,
    /// How often [`schedule_frame`] was called.
    frame_requests: u64,
    forced_frame_requested: bool,
    warm_up_pending: bool,
    microtask_checkpoint_passed: bool,
    /// Flutter `timeDilation`; 1 is real time.
    time_dilation: f64,
    /// The dilated time base since the dilation last changed. `None` until
    /// the first change: frame timestamps are the raw ones until then.
    epoch: Option<Epoch>,
    /// The raw timestamp of the last frame (Flutter `_lastRawTimeStamp`).
    last_raw: Option<Instant>,
}

/// Flutter `_epochStart` and `_firstRawTimeStampInEpoch`.
#[derive(Clone, Copy)]
struct Epoch {
    /// The dilated timestamp the epoch starts at. Unset when no frame
    /// preceded the change: the epoch then starts at its first raw frame.
    start: Option<Instant>,
    first_raw: Option<Instant>,
}

impl Default for Scheduler {
    fn default() -> Self {
        Self {
            frame_callbacks: VecDeque::new(),
            queued_ticker_count: 0,
            spare_callbacks: VecDeque::new(),
            active_frame_callbacks: Vec::new(),
            post_frame_callbacks: Vec::new(),
            spare_post_frame_callbacks: Vec::new(),
            persistent_callbacks: Vec::new(),
            frame_time: None,
            post_frame_active: false,
            next_callback: 0,
            frame_requested: false,
            frame_requests: 0,
            forced_frame_requested: false,
            warm_up_pending: false,
            microtask_checkpoint_passed: false,
            time_dilation: 1.0,
            epoch: None,
            last_raw: None,
        }
    }
}

impl Scheduler {
    fn allocate_callback_id(&mut self) -> FrameCallbackId {
        let id = FrameCallbackId(self.next_callback);
        self.next_callback += 1;
        id
    }

    fn enqueue(&mut self, callback: Transient) -> FrameCallbackId {
        let id = self.allocate_callback_id();
        self.frame_callbacks.push_back((id, callback));
        id
    }

    fn remove_frame_callback(&mut self, id: FrameCallbackId) -> Option<Transient> {
        if let Some(index) = self
            .frame_callbacks
            .iter()
            .position(|(candidate, _)| *candidate == id)
            && let Some((_, callback)) = self.frame_callbacks.remove(index)
        {
            self.queued_ticker_count -= usize::from(matches!(callback, Transient::Ticker(_)));
            return Some(callback);
        }
        for batch in self.active_frame_callbacks.iter_mut().rev() {
            if let Some(index) = batch.iter().position(|(candidate, _)| *candidate == id) {
                return batch.remove(index).map(|(_, callback)| callback);
            }
        }
        None
    }

    /// Flutter `_adjustForEpoch`: the dilated timestamp of a raw one. The
    /// first frame of an epoch lands on the epoch start, so the interval
    /// that spans a dilation change does not advance time.
    fn adjust(&mut self, raw: Instant) -> Instant {
        let dilation = self.time_dilation;
        let Some(epoch) = self.epoch.as_mut() else {
            return raw;
        };
        let first = *epoch.first_raw.get_or_insert(raw);
        let start = *epoch.start.get_or_insert(first);
        if raw >= first {
            let since = raw.duration_since(first).div_f64(dilation);
            start.checked_add(since).unwrap_or(start)
        } else {
            let before = first.duration_since(raw).div_f64(dilation);
            start.checked_sub(before).unwrap_or(start)
        }
    }
}

/// Flutter `timeDilation`: how much slower than real time frame timestamps
/// advance. 1 (the default) is real time; 2 runs every ticker, frame
/// callback and widget animation at half speed.
#[must_use]
pub fn time_dilation() -> f64 {
    SCHEDULER.with(|scheduler| scheduler.borrow().time_dilation)
}

/// A time dilation that is not finite and positive.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InvalidTimeDilation(pub f64);

impl std::fmt::Display for InvalidTimeDilation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "time dilation must be finite and positive, got {}",
            self.0
        )
    }
}

impl std::error::Error for InvalidTimeDilation {}

/// Sets [`time_dilation`] for this thread's scheduler. As in Flutter, the
/// change starts a new epoch at the last frame's dilated timestamp, so time
/// does not jump; the next frame lands on that timestamp and later frames
/// advance by their raw interval divided by `dilation`.
///
/// # Panics
///
/// Panics if `dilation` is not finite and positive; use
/// [`try_set_time_dilation`] for untrusted input.
pub fn set_time_dilation(dilation: f64) {
    try_set_time_dilation(dilation).unwrap_or_else(|error| panic!("{error}"));
}

/// [`set_time_dilation`] returning an error instead of panicking.
///
/// # Errors
///
/// [`InvalidTimeDilation`] if `dilation` is not finite and positive; the
/// current dilation is left unchanged.
pub fn try_set_time_dilation(dilation: f64) -> Result<(), InvalidTimeDilation> {
    if !(dilation.is_finite() && dilation > 0.0) {
        return Err(InvalidTimeDilation(dilation));
    }
    SCHEDULER.with(|scheduler| {
        let mut scheduler = scheduler.borrow_mut();
        if scheduler.time_dilation == dilation {
            return;
        }
        // Flutter `resetEpoch`, with the old dilation.
        let start = scheduler.last_raw.map(|raw| scheduler.adjust(raw));
        scheduler.epoch = Some(Epoch {
            start,
            first_raw: None,
        });
        scheduler.time_dilation = dilation;
    });
    Ok(())
}

/// Reads or writes the current scheduler time scale through the diagnostic
/// interface. A valid write notifies diagnostic listeners even when the value
/// is unchanged; reads and direct calls to [`set_time_dilation`] do not.
/// This operation does not request a frame.
///
/// # Errors
///
/// Returns [`InvalidTimeDilation`] for values that are not finite and positive.
pub fn debug_time_dilation(request: Option<f64>) -> Result<f64, InvalidTimeDilation> {
    if let Some(dilation) = request {
        try_set_time_dilation(dilation)?;
        TIME_DILATION_DIAGNOSTICS.with(|slot| {
            if let Some(notifier) = slot.get() {
                for error in notifier.notify_listeners_collecting_panics() {
                    let message = error
                        .downcast_ref::<&str>()
                        .copied()
                        .or_else(|| error.downcast_ref::<String>().map(String::as_str))
                        .unwrap_or("time dilation listener panicked");
                    FlutterError::report_error(
                        &FlutterErrorDetails::new(message)
                            .library("scheduler library")
                            .context(ErrorDescription::new("during a time dilation notification")),
                    );
                }
            }
        });
    }
    Ok(time_dilation())
}

/// Subscribes to successful diagnostic writes on the current UI thread.
/// Callbacks can read the committed scale with [`time_dilation`]. No initial
/// notification is sent. Dropping the returned token ends the subscription.
pub fn add_debug_time_dilation_listener(
    callback: impl Fn() + 'static,
) -> ChangeNotifierSubscription {
    TIME_DILATION_DIAGNOSTICS
        .with(|slot| slot.get_or_init(ChangeNotifier::new).add_listener(callback))
}

/// An assertion that failed because animation time is still dilated.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ActiveTimeDilation<'a> {
    /// Why the caller expected the time scale to be reset.
    pub reason: &'a str,
    /// The current scale (1.0 means real time).
    pub dilation: f64,
}

impl std::fmt::Display for ActiveTimeDilation<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.reason)
    }
}

impl std::error::Error for ActiveTimeDilation<'_> {}

/// Returns the supplied rationale as an error if the real-time scale has
/// not been restored. Unlike [`debug_assert_no_time_dilation`], this checks
/// in release builds too.
///
/// # Errors
/// Returns [`ActiveTimeDilation`] if the time scale is not 1.0.
pub fn try_assert_no_time_dilation(reason: &str) -> Result<(), ActiveTimeDilation<'_>> {
    let dilation = time_dilation();
    if dilation == 1.0 {
        Ok(())
    } else {
        Err(ActiveTimeDilation { reason, dilation })
    }
}

/// Flutter `debugAssertNoTimeDilation`: sanity-checks that animation is
/// back to real time, returning true after a successful or release check.
///
/// # Panics
/// Panics in debug builds with `reason` if time is still dilated. Use
/// [`try_assert_no_time_dilation`] for a recoverable check.
#[must_use]
pub fn debug_assert_no_time_dilation(reason: &str) -> bool {
    debug_assert!(try_assert_no_time_dilation(reason).is_ok(), "{reason}");
    true
}

/// The dilated frame timestamp of the raw frame timestamp `raw` (Flutter
/// `_adjustForEpoch`). It is `raw` itself until [`set_time_dilation`] first
/// changes the dilation. Runtime-internal: the widget tree reads its
/// animation clock through it.
#[doc(hidden)]
#[must_use]
pub fn frame_timestamp(raw: Instant) -> Instant {
    SCHEDULER.with(|scheduler| scheduler.borrow_mut().adjust(raw))
}

thread_local! {
    static SCHEDULER: RefCell<Scheduler> = RefCell::new(Scheduler::default());
    static TIME_DILATION_DIAGNOSTICS: OnceCell<ChangeNotifier> = const { OnceCell::new() };
    static FRAME_OWNERS: Cell<FrameOwners> = const { Cell::new(FrameOwners {
        live: 0,
        enabled: 0,
    }) };
}

#[derive(Clone, Copy)]
struct FrameOwners {
    live: usize,
    enabled: usize,
}

fn frames_enabled() -> bool {
    FRAME_OWNERS.with(|owners| {
        let owners = owners.get();
        owners.live == 0 || owners.enabled != 0
    })
}

/// Gives the thread an empty scheduler until this is dropped, for frames that
/// are not the app's, such as those that lay out a document. The callbacks and
/// tickers of the app then wait for the app's own frame.
#[doc(hidden)]
#[must_use = "the scheduler of the app comes back when this is dropped"]
pub struct SeparateFrames {
    app: Scheduler,
    _ui_thread: PhantomData<Rc<()>>,
}

impl SeparateFrames {
    pub fn enter() -> Self {
        SCHEDULER.with(|scheduler| {
            let mut scheduler = scheduler.borrow_mut();
            // Ids stay unique, since tickers of the app can be stopped here.
            let separate = Scheduler {
                next_callback: scheduler.next_callback,
                ..Scheduler::default()
            };
            Self {
                app: std::mem::replace(&mut *scheduler, separate),
                _ui_thread: PhantomData,
            }
        })
    }
}

impl Drop for SeparateFrames {
    fn drop(&mut self) {
        let app = std::mem::take(&mut self.app);
        let Ok(mut separate) =
            SCHEDULER.try_with(|scheduler| std::mem::replace(&mut *scheduler.borrow_mut(), app))
        else {
            return;
        };
        // A ticker of the app may have started meanwhile. The rest is dropped
        // after the borrow, since dropping a callback can call the scheduler.
        let (tickers, _rest): (TransientBatch, TransientBatch) =
            std::mem::take(&mut separate.frame_callbacks)
                .into_iter()
                .partition(|(_, callback)| {
                    matches!(callback, Transient::Ticker(ticker) if ticker.strong_count() > 0)
                });
        let _ = SCHEDULER.try_with(|scheduler| {
            let mut scheduler = scheduler.borrow_mut();
            scheduler.next_callback = separate.next_callback;
            scheduler.queued_ticker_count += tickers.len();
            scheduler.frame_callbacks.extend(tickers);
        });
    }
}

/// A retained runtime's participation in the thread-wide animation scheduler.
/// A suspended owner stops driving it without suppressing a different live
/// window on the same UI thread. Dropping an owner removes its vote.
#[doc(hidden)]
pub struct FrameAvailability {
    enabled: bool,
    _ui_thread: PhantomData<Rc<()>>,
}

impl Default for FrameAvailability {
    fn default() -> Self {
        FRAME_OWNERS.with(|owners| {
            let mut counts = owners.get();
            counts.live += 1;
            counts.enabled += 1;
            owners.set(counts);
        });
        Self {
            enabled: true,
            _ui_thread: PhantomData,
        }
    }
}

impl FrameAvailability {
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        if self.enabled == enabled {
            return;
        }
        FRAME_OWNERS.with(|owners| {
            let mut counts = owners.get();
            counts.enabled = counts.enabled - usize::from(self.enabled) + usize::from(enabled);
            owners.set(counts);
        });
        self.enabled = enabled;
    }
}

impl Drop for FrameAvailability {
    fn drop(&mut self) {
        let _ = FRAME_OWNERS.try_with(|owners| {
            let mut counts = owners.get();
            counts.live -= 1;
            counts.enabled -= usize::from(self.enabled);
            owners.set(counts);
        });
    }
}

/// Flutter `Priority`: an ordering value for UI-thread scheduled work.
/// Higher values have higher priority. Each addition or subtraction is
/// clamped to [`Self::MAX_OFFSET`], not the final priority value.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Priority(i64);

impl Priority {
    /// Run only when the UI is otherwise idle.
    pub const IDLE: Self = Self(0);
    /// May run during animation.
    pub const ANIMATION: Self = Self(100_000);
    /// May run while the user is interacting.
    pub const TOUCH: Self = Self(200_000);
    /// Largest magnitude of a single relative offset.
    pub const MAX_OFFSET: i64 = 10_000;

    /// Numeric representation used for priority ordering.
    #[must_use]
    pub const fn value(self) -> i64 {
        self.0
    }
}

impl std::ops::Add<i64> for Priority {
    type Output = Self;

    fn add(self, offset: i64) -> Self {
        let offset = offset.clamp(-Self::MAX_OFFSET, Self::MAX_OFFSET);
        Self(self.0.saturating_add(offset))
    }
}

impl std::ops::Sub<i64> for Priority {
    type Output = Self;

    fn sub(self, offset: i64) -> Self {
        let offset = offset.clamp(-Self::MAX_OFFSET, Self::MAX_OFFSET);
        Self(self.0.saturating_sub(offset))
    }
}

/// Identifies a callback registered with [`schedule_frame_callback`], for
/// [`cancel_frame_callback`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FrameCallbackId(u64);

/// Flutter `SchedulerBinding.scheduleFrameCallback`: runs `callback` with the
/// frame's timestamp at the start of the next frame, before the build, and
/// asks for that frame.
#[track_caller]
pub fn schedule_frame_callback(callback: impl FnOnce(Instant) + 'static) -> FrameCallbackId {
    schedule_frame_callback_with_request(callback, true)
}

/// Registers a transient callback, optionally requesting a new frame.
/// With `schedule_new_frame` false it waits for a frame supplied for another
/// reason. It still runs before build, unlike [`add_post_frame_callback`].
#[track_caller]
pub fn schedule_frame_callback_with_request(
    callback: impl FnOnce(Instant) + 'static,
    schedule_new_frame: bool,
) -> FrameCallbackId {
    #[cfg(debug_assertions)]
    let origin = std::panic::Location::caller();
    SCHEDULER.with(|scheduler| {
        let mut scheduler = scheduler.borrow_mut();
        scheduler.frame_requested |= schedule_new_frame;
        scheduler.enqueue(Transient::Callback(FrameCallbackEntry {
            callback: Box::new(callback),
            #[cfg(debug_assertions)]
            origin,
        }))
    })
}

/// Options for a Flutter-compatible transient callback registration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameCallbackOptions {
    /// Reuses the initial registration site of the synchronous callback
    /// that is currently running, rather than recording a new origin.
    pub rescheduling: bool,
    pub schedule_new_frame: bool,
}

impl Default for FrameCallbackOptions {
    fn default() -> Self {
        Self {
            rescheduling: false,
            schedule_new_frame: true,
        }
    }
}

#[cfg(debug_assertions)]
thread_local! {
    static FRAME_CALLBACK_ORIGIN: Cell<Option<&'static std::panic::Location<'static>>> =
        const { Cell::new(None) };
}

#[cfg(debug_assertions)]
struct FrameCallbackScope(Option<&'static std::panic::Location<'static>>);

#[cfg(debug_assertions)]
impl FrameCallbackScope {
    fn enter(origin: &'static std::panic::Location<'static>) -> Self {
        Self(FRAME_CALLBACK_ORIGIN.with(|current| current.replace(Some(origin))))
    }
}

#[cfg(debug_assertions)]
impl Drop for FrameCallbackScope {
    fn drop(&mut self) {
        FRAME_CALLBACK_ORIGIN.with(|current| current.set(self.0));
    }
}

/// Registers a transient frame callback with Flutter's explicit rescheduling
/// option. In debug builds, requesting rescheduling outside a synchronous
/// transient callback is an error. As in Flutter, requesting the frame
/// happens before that diagnostic; the callback itself is not enqueued.
#[track_caller]
pub fn try_schedule_frame_callback_with_options(
    callback: impl FnOnce(Instant) + 'static,
    options: FrameCallbackOptions,
) -> Result<FrameCallbackId, FlutterError> {
    let id = SCHEDULER.with(|scheduler| {
        let mut scheduler = scheduler.borrow_mut();
        scheduler.frame_requested |= options.schedule_new_frame;
        scheduler.allocate_callback_id()
    });
    #[cfg(debug_assertions)]
    let origin = if options.rescheduling {
        FRAME_CALLBACK_ORIGIN
            .with(Cell::get)
            .ok_or_else(rescheduling_error)?
    } else {
        std::panic::Location::caller()
    };
    SCHEDULER.with(|scheduler| {
        scheduler.borrow_mut().frame_callbacks.push_back((
            id,
            Transient::Callback(FrameCallbackEntry {
                callback: Box::new(callback),
                #[cfg(debug_assertions)]
                origin,
            }),
        ));
    });
    Ok(id)
}

#[cfg(debug_assertions)]
#[cold]
fn rescheduling_error() -> FlutterError {
    FlutterError::try_from_parts([
        ErrorDiagnostic::new(
            "scheduleFrameCallback called with rescheduling true, but no callback is in scope.",
            DiagnosticLevel::Summary,
        ),
        ErrorDiagnostic::new(
            "The \"rescheduling\" argument should only be set to true if the callback is being reregistered from within the callback itself, and only then if the callback itself is entirely synchronous.",
            DiagnosticLevel::Info,
        ),
        ErrorDiagnostic::new(
            "If this is the initial registration of the callback, or if the callback is asynchronous, then do not use the \"rescheduling\" argument.",
            DiagnosticLevel::Hint,
        ),
    ])
    .expect("one leading summary for a rescheduling error")
}

/// Number of transient callbacks queued for the next frame, including
/// tickers. Active callbacks already taken into a frame are not counted.
#[must_use]
pub fn transient_callback_count() -> usize {
    SCHEDULER.with(|scheduler| scheduler.borrow().frame_callbacks.len())
}

/// Flutter `SchedulerBinding.cancelFrameCallbackWithId`. Returns whether the
/// callback was still waiting. Does not withdraw a requested frame.
pub fn cancel_frame_callback(id: FrameCallbackId) -> bool {
    // Release the scheduler borrow before a captured value is dropped.
    let removed = SCHEDULER
        .try_with(|scheduler| scheduler.borrow_mut().remove_frame_callback(id))
        .ok()
        .flatten();
    removed.is_some()
}

/// Flutter `SchedulerBinding.addPostFrameCallback`: runs `callback` once,
/// after the next frame has been laid out and painted. Like Flutter, this
/// does not ask for a frame; call [`schedule_frame`] when one is needed.
pub fn add_post_frame_callback(callback: impl FnOnce(Instant) + 'static) {
    SCHEDULER.with(|scheduler| {
        scheduler
            .borrow_mut()
            .post_frame_callbacks
            .push(Box::new(callback));
    });
}

/// Flutter `SchedulerBinding.addPersistentFrameCallback`: runs `callback`
/// after every frame for the rest of the thread's life. It does not ask for
/// frames.
pub fn add_persistent_frame_callback(callback: impl Fn(Instant) + 'static) {
    SCHEDULER.with(|scheduler| {
        scheduler
            .borrow_mut()
            .persistent_callbacks
            .push(Rc::new(callback));
    });
}

/// Flutter `SchedulerBinding.scheduleFrame`: asks for one more frame.
///
/// Does nothing while the thread exits: values kept in thread-locals may
/// still report a change when they are dropped, after the scheduler is gone.
pub fn schedule_frame() {
    let _ = SCHEDULER.try_with(|scheduler| {
        let mut scheduler = scheduler.borrow_mut();
        scheduler.frame_requested = true;
        scheduler.frame_requests += 1;
    });
}

/// How often [`schedule_frame`] was called on this thread. Tests find out by it
/// whether something changed that no signal tells.
#[doc(hidden)]
#[must_use]
pub fn frame_request_count() -> u64 {
    SCHEDULER.with(|scheduler| scheduler.borrow().frame_requests)
}

/// Flutter `SchedulerBinding.scheduleForcedFrame`: requests a frame even
/// while ordinary frame requests are suspended. The host must still be
/// able to supply a frame. Prefer [`schedule_frame`] for normal animation.
pub fn schedule_forced_frame() {
    SCHEDULER.with(|scheduler| scheduler.borrow_mut().forced_frame_requested = true);
}

/// Whether a forced frame is pending, independently of ordinary availability.
#[doc(hidden)]
pub fn has_forced_frame_request() -> bool {
    SCHEDULER.with(|scheduler| scheduler.borrow().forced_frame_requested)
}

/// Flutter `SchedulerBinding.currentFrameTimeStamp`: the timestamp of the
/// frame being produced, including its post-frame callbacks.
#[must_use]
pub fn current_frame_time() -> Option<Instant> {
    SCHEDULER.with(|scheduler| scheduler.borrow().frame_time)
}

/// Raw timestamp of the latest frame supplied by the host, without epoch
/// adjustment or [`time_dilation`]. This remains available while idle after
/// a frame, and is `None` before the scheduler has received one.
#[must_use]
pub fn current_system_frame_time() -> Option<Instant> {
    SCHEDULER.with(|scheduler| scheduler.borrow().last_raw)
}

/// Whether a frame was requested or an unmuted ticker is ready. Transient
/// callbacks registered without requesting a frame do not affect this.
#[must_use]
pub fn has_scheduled_frame() -> bool {
    let enabled = frames_enabled();
    SCHEDULER.with(|scheduler| {
        let scheduler = scheduler.borrow();
        scheduler.forced_frame_requested
            || enabled && (scheduler.frame_requested || scheduler.queued_ticker_count != 0)
    })
}

/// Flutter `handleBeginFrame`: runs the transient callbacks and ticker
/// callbacks queued before this frame, in registration order.
/// Runtime-internal; application code never calls it.
#[doc(hidden)]
pub fn begin_frame(raw: Instant) {
    begin_frame_with_mode(raw, false);
}

fn begin_frame_with_mode(raw: Instant, warm_up: bool) {
    let enabled = warm_up || frames_enabled();
    if enabled && !warm_up {
        deadline::enqueue_due(raw);
    }
    let (now, has_batch) = SCHEDULER.with(|scheduler| {
        let mut scheduler = scheduler.borrow_mut();
        // Flutter `handleBeginFrame`: the raw timestamp, dilated.
        if !warm_up {
            scheduler.last_raw = Some(raw);
        }
        let now = scheduler.adjust(raw);
        scheduler.frame_time = Some(now);
        scheduler.post_frame_active = false;
        scheduler.microtask_checkpoint_passed = false;
        let requested_forced_frame = std::mem::take(&mut scheduler.forced_frame_requested);
        if !(enabled || requested_forced_frame) {
            // A host may explicitly render for a restoration barrier
            // without opening the paused scheduler's transient queue.
            return (now, false);
        }
        scheduler.frame_requested = false;
        let has_batch = !scheduler.frame_callbacks.is_empty();
        if has_batch {
            let spare = std::mem::take(&mut scheduler.spare_callbacks);
            let pending = std::mem::replace(&mut scheduler.frame_callbacks, spare);
            scheduler.queued_ticker_count = 0;
            scheduler.active_frame_callbacks.push(pending);
        }
        (now, has_batch)
    });
    crate::scheduler_debug::begin_banner(now);
    if !has_batch {
        return;
    }
    let _batch = ActiveFrameCallbackBatch;
    while let Some((id, callback)) = SCHEDULER.with(|scheduler| {
        scheduler
            .borrow_mut()
            .active_frame_callbacks
            .last_mut()?
            .pop_front()
    }) {
        match callback {
            Transient::Callback(entry) => invoke_transient_entry(entry, now),
            Transient::Ticker(ticker) => {
                if let Some(ticker) = ticker.upgrade()
                    && ticker.scheduled.get() == Some(id)
                {
                    ticker.scheduled.set(None);
                    let reschedule = RescheduleTicker(ticker);
                    #[cfg(debug_assertions)]
                    let _scope = reschedule
                        .0
                        .registration
                        .get()
                        .map(FrameCallbackScope::enter);
                    reschedule.0.tick(now);
                }
            }
        }
    }
}

fn invoke_transient_entry(entry: FrameCallbackEntry, now: Instant) {
    #[cfg(debug_assertions)]
    let _scope = FrameCallbackScope::enter(entry.origin);
    if let Err(payload) =
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (entry.callback)(now)))
    {
        let message = payload
            .downcast_ref::<&str>()
            .copied()
            .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
            .unwrap_or("frame callback panicked");
        let details = FlutterErrorDetails::new(message)
            .library("scheduler library")
            .context(ErrorDescription::new("during a scheduler callback"));
        #[cfg(debug_assertions)]
        let details = {
            let origin = entry.origin;
            details.information_collector(move || {
                vec![ErrorDiagnostic::new(
                    format!("This callback was registered at {origin}."),
                    DiagnosticLevel::Info,
                )]
            })
        };
        FlutterError::report_error(&details);
    }
}

struct RescheduleTicker(Rc<TickerState>);

impl Drop for RescheduleTicker {
    fn drop(&mut self) {
        self.0.schedule();
    }
}

struct ActiveFrameCallbackBatch;

impl Drop for ActiveFrameCallbackBatch {
    fn drop(&mut self) {
        let retired =
            SCHEDULER.with(|scheduler| scheduler.borrow_mut().active_frame_callbacks.pop());
        if let Some(mut retired) = retired {
            // If a callback panics, drop interrupted one-shot callbacks
            // outside the scheduler borrow. Recurring tickers keep their
            // next tick, just as they do after a successful dispatch.
            while let Some((id, callback)) = retired.pop_front() {
                if let Transient::Ticker(ticker) = callback
                    && let Some(ticker) = ticker.upgrade()
                    && ticker.scheduled.get() == Some(id)
                {
                    ticker.scheduled.set(None);
                    ticker.schedule();
                }
            }
            SCHEDULER.with(|scheduler| {
                let mut scheduler = scheduler.borrow_mut();
                if retired.capacity() > scheduler.spare_callbacks.capacity() {
                    scheduler.spare_callbacks = retired;
                }
            });
        }
    }
}

struct EndFrameTimestamp;

impl Drop for EndFrameTimestamp {
    fn drop(&mut self) {
        SCHEDULER.with(|scheduler| {
            let mut scheduler = scheduler.borrow_mut();
            scheduler.frame_time = None;
            scheduler.post_frame_active = false;
        });
    }
}

/// Flutter `handleDrawFrame`'s post-frame phase: runs the persistent
/// callbacks and then the post-frame callbacks registered before this point.
/// Runtime-internal.
#[doc(hidden)]
pub fn end_frame(raw: Instant) {
    let now = SCHEDULER.with(|scheduler| {
        let mut scheduler = scheduler.borrow_mut();
        let now = scheduler
            .frame_time
            .unwrap_or_else(|| scheduler.adjust(raw));
        scheduler.frame_time = Some(now);
        now
    });
    let _timestamp = EndFrameTimestamp;
    // Indexed, so no list is copied: callbacks added while this runs wait for
    // the next frame, as they would for a snapshot.
    let count = SCHEDULER.with(|scheduler| scheduler.borrow().persistent_callbacks.len());
    for index in 0..count {
        let callback =
            SCHEDULER.with(|scheduler| scheduler.borrow().persistent_callbacks.get(index).cloned());
        if let Some(callback) = callback {
            callback(now);
        }
    }
    // Each phase snapshots its own queue at entry. A persistent callback can
    // add post work for this frame; post callbacks only append to the next.
    let post = SCHEDULER.with(|scheduler| {
        let mut scheduler = scheduler.borrow_mut();
        scheduler.post_frame_active = true;
        if scheduler.post_frame_callbacks.is_empty() {
            return None;
        }
        let spare = std::mem::take(&mut scheduler.spare_post_frame_callbacks);
        Some(std::mem::replace(
            &mut scheduler.post_frame_callbacks,
            spare,
        ))
    });
    if let Some(mut post) = post {
        for callback in post.drain(..) {
            callback(now);
        }
        if post.capacity() <= MAX_RETAINED_POST_FRAME_CALLBACKS {
            SCHEDULER.with(|scheduler| {
                let mut scheduler = scheduler.borrow_mut();
                if post.capacity() > scheduler.spare_post_frame_callbacks.capacity() {
                    scheduler.spare_post_frame_callbacks = post;
                }
            });
        }
    }
    crate::scheduler_debug::end_banner();
}

struct TickerState {
    #[cfg(debug_assertions)]
    creation_stack: std::backtrace::Backtrace,
    #[cfg(debug_assertions)]
    registration: Cell<Option<&'static std::panic::Location<'static>>>,
    on_tick: RefCell<Box<dyn FnMut(Instant, Duration)>>,
    active: Cell<bool>,
    scheduled: Cell<Option<FrameCallbackId>>,
    muted: Cell<bool>,
    force_frames: Cell<bool>,
    /// The frame the current run started on; unset until its first frame.
    started: Cell<Option<Instant>>,
    /// The future of the current run.
    future: RefCell<Option<TickerFuture>>,
}

impl TickerState {
    fn is_ticking(&self) -> bool {
        self.active.get() && !self.muted.get()
    }

    fn set_muted(self: &Rc<Self>, muted: bool) {
        if self.muted.replace(muted) != muted {
            if muted {
                self.unschedule();
            } else {
                self.schedule();
            }
        }
    }

    fn describe_with_stack(&self, name: &str) -> String {
        #[cfg(debug_assertions)]
        return format!(
            "{name}\nThe stack trace when the Ticker was actually created was:\n{}",
            self.creation_stack
        );
        #[cfg(not(debug_assertions))]
        return name.to_owned();
    }

    fn schedule(self: &Rc<Self>) {
        if self.is_ticking() && self.scheduled.get().is_none() {
            let id = SCHEDULER.with(|scheduler| {
                let mut scheduler = scheduler.borrow_mut();
                scheduler.forced_frame_requested |= self.force_frames.get();
                scheduler.queued_ticker_count += 1;
                scheduler.enqueue(Transient::Ticker(Rc::downgrade(self)))
            });
            self.scheduled.set(Some(id));
        }
    }

    fn unschedule(&self) {
        if let Some(id) = self.scheduled.take() {
            // A captured Ticker can drop during teardown of the scheduler.
            let _ =
                SCHEDULER.try_with(|scheduler| scheduler.borrow_mut().remove_frame_callback(id));
        }
    }

    fn tick(&self, now: Instant) {
        if !self.is_ticking() {
            return;
        }
        let started = match self.started.get() {
            Some(started) => started,
            None => {
                self.started.set(Some(now));
                now
            }
        };
        let elapsed = now.saturating_duration_since(started);
        // A callback that restarts or stops its own ticker sees the new
        // state on the next frame; a re-entrant tick is skipped.
        if let Ok(mut on_tick) = self.on_tick.try_borrow_mut() {
            on_tick(now, elapsed);
        }
    }
}

/// Flutter `Ticker`: calls its callback once per frame while active, with the
/// time elapsed since the first frame after [`start`](Self::start).
///
const DUPLICATE_TICKER_SUMMARY: &str = "A ticker was started twice.";
const DUPLICATE_TICKER_REASON: &str =
    "A ticker that is already active cannot be started again without first stopping it.";

/// The three parts of Flutter's invalid ticker-start diagnostic.
#[derive(Debug)]
pub enum TickerStartDiagnostic<'a> {
    Summary(&'static str),
    Description(&'static str),
    AffectedTicker(&'a Ticker),
}

/// Starting an already active ticker leaves the original run untouched.
#[derive(Debug)]
pub struct TickerStartError<'a> {
    ticker: &'a Ticker,
}

impl TickerStartError<'_> {
    #[must_use]
    pub fn diagnostics(&self) -> [TickerStartDiagnostic<'_>; 3] {
        [
            TickerStartDiagnostic::Summary(DUPLICATE_TICKER_SUMMARY),
            TickerStartDiagnostic::Description(DUPLICATE_TICKER_REASON),
            TickerStartDiagnostic::AffectedTicker(self.ticker),
        ]
    }
}

impl std::fmt::Display for TickerStartError<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{DUPLICATE_TICKER_SUMMARY}\n{DUPLICATE_TICKER_REASON}\nThe affected ticker was:\n{}",
            self.ticker.debug_description(true),
        )
    }
}

impl std::error::Error for TickerStartError<'_> {}

/// The destination ticker is already running; neither run was changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TickerAbsorbError;

impl std::fmt::Display for TickerAbsorbError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Cannot absorb a ticker into an active destination ticker.")
    }
}

impl std::error::Error for TickerAbsorbError {}

/// A muted ticker keeps its clock but skips its callback and asks for no
/// frames, as `TickerMode` mutes the tickers of offstage subtrees. Dropping
/// the ticker stops it.
pub struct Ticker {
    state: Rc<TickerState>,
    #[cfg(debug_assertions)]
    allocation: Option<incular_core::memory::allocations::ObjectLifetime>,
}

impl std::fmt::Debug for Ticker {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Ticker")
            .field("active", &self.state.active.get())
            .field("muted", &self.state.muted.get())
            .finish()
    }
}

impl Ticker {
    /// Creates a stopped ticker that calls `on_tick` with the elapsed time.
    #[must_use]
    pub fn new(mut on_tick: impl FnMut(Duration) + 'static) -> Self {
        Self::with_frame_time(move |_, elapsed| on_tick(elapsed))
    }

    /// A ticker whose callback also receives the frame's timestamp.
    #[must_use]
    pub fn with_frame_time(on_tick: impl FnMut(Instant, Duration) + 'static) -> Self {
        let state = Rc::new(TickerState {
            #[cfg(debug_assertions)]
            creation_stack: std::backtrace::Backtrace::force_capture(),
            #[cfg(debug_assertions)]
            registration: Cell::new(None),
            on_tick: RefCell::new(Box::new(on_tick)),
            active: Cell::new(false),
            scheduled: Cell::new(None),
            muted: Cell::new(false),
            force_frames: Cell::new(false),
            started: Cell::new(None),
            future: RefCell::new(None),
        });
        Self {
            state,
            #[cfg(debug_assertions)]
            allocation: Some(incular_core::memory::allocations::ObjectLifetime::new(
                "scheduler",
                "Ticker",
            )),
        }
    }

    /// Describes the ticker in one line, or includes the creation stack in a
    /// debug build. Optimized builds do not capture or store a stack trace.
    #[must_use]
    pub fn debug_description(&self, include_creation_stack: bool) -> String {
        #[cfg(debug_assertions)]
        if include_creation_stack {
            return format!(
                "Ticker()\nThe stack trace when the Ticker was created:\n{}",
                self.state.creation_stack
            );
        }
        let _ = include_creation_stack;
        String::from("Ticker()")
    }

    /// Starts ticking. A ticker started while a frame is being produced
    /// (before post-frame callbacks) times itself from that frame; otherwise
    /// from the next frame. Returns the run's ticker future.
    ///
    /// Panics in a debug build when called on an already active ticker.
    /// Stop the previous run first to restart the clock.
    #[track_caller]
    pub fn start(&self) -> TickerFuture {
        match self.try_start() {
            Ok(future) => future,
            Err(error) => {
                debug_assert!(false, "{error}");
                self.state
                    .future
                    .borrow()
                    .clone()
                    .unwrap_or_else(TickerFuture::complete)
            }
        }
    }

    /// Starts a new run, or exposes a structured diagnostic without
    /// panicking or replacing the running ticker.
    #[track_caller]
    pub fn try_start(&self) -> Result<TickerFuture, TickerStartError<'_>> {
        if self.state.active.get() {
            return Err(TickerStartError { ticker: self });
        }
        #[cfg(debug_assertions)]
        self.state
            .registration
            .set(Some(std::panic::Location::caller()));
        self.state.active.set(true);
        self.state.started.set(SCHEDULER.with(|scheduler| {
            let scheduler = scheduler.borrow();
            if scheduler.post_frame_active {
                None
            } else {
                scheduler.frame_time
            }
        }));
        let future = TickerFuture::pending();
        self.state.future.replace(Some(future.clone()));
        self.state.schedule();
        Ok(future)
    }

    /// Flutter `stop()`: stops ticking and completes the run's future. The
    /// callback is not called again until a new start.
    pub fn stop(&self) {
        self.stop_with(true);
    }

    /// Flutter `stop(canceled: true)`: stops ticking and cancels the run's
    /// future.
    pub fn cancel(&self) {
        self.stop_with(false);
    }

    fn stop_with(&self, completed: bool) {
        self.state.active.set(false);
        self.state.started.set(None);
        self.state.unschedule();
        let future = self.state.future.borrow_mut().take();
        if let Some(future) = future {
            future.resolve(completed);
        }
    }

    /// Flutter `Ticker.isActive`: started and not stopped, muted or not.
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.state.active.get()
    }

    /// Flutter `Ticker.isTicking`: active, unmuted, and eligible for frames.
    #[must_use]
    pub fn is_ticking(&self) -> bool {
        self.state.is_ticking() && (frames_enabled() || current_frame_time().is_some())
    }

    #[must_use]
    pub fn muted(&self) -> bool {
        self.state.muted.get()
    }

    /// Flutter `Ticker.muted`: a muted ticker keeps time but skips its
    /// callback.
    pub fn set_muted(&self, muted: bool) {
        self.state.set_muted(muted);
    }

    /// Whether new tick requests bypass the scheduler's lifecycle pause.
    /// Defaults to false.
    #[must_use]
    pub fn force_frames(&self) -> bool {
        self.state.force_frames.get()
    }

    /// Flutter `Ticker.forceFrames`: use a forced frame for each new tick
    /// request. A request already queued is not changed. Use sparingly:
    /// eligible hosts can keep producing frames while otherwise paused.
    pub fn set_force_frames(&self, force: bool) {
        self.state.force_frames.set(force);
    }

    /// Flutter `Ticker.absorbTicker`: takes over `other`'s run, keeping
    /// its future and start time, then stops `other`.
    ///
    /// An active destination rejects the transfer. Debug builds assert;
    /// release builds preserve both runs. Use [Self::try_absorb_ticker]
    /// to handle the same error explicitly.
    pub fn absorb_ticker(&self, other: &Ticker) {
        if let Err(error) = self.try_absorb_ticker(other) {
            debug_assert!(false, "{error}");
        }
    }

    /// Transfers a ticker run without replacing a running destination.
    pub fn try_absorb_ticker(&self, other: &Ticker) -> Result<(), TickerAbsorbError> {
        if self.is_active() {
            return Err(TickerAbsorbError);
        }
        if other.is_active() {
            self.state.active.set(true);
            self.state.started.set(other.state.started.get());
            *self.state.future.borrow_mut() = other.state.future.borrow_mut().take();
        }
        other.stop();
        self.state.schedule();
        Ok(())
    }
}

impl Drop for Ticker {
    /// Flutter `dispose`: a ticker dropped mid-run cancels its future.
    fn drop(&mut self) {
        #[cfg(debug_assertions)]
        drop(self.allocation.take());
        self.cancel();
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Outcome {
    Pending,
    Complete,
    Canceled,
}

type Completion = Box<dyn FnOnce(bool)>;

struct FutureState {
    outcome: Outcome,
    /// Called with whether the run completed (`true`) or was canceled.
    callbacks: Vec<Completion>,
    wakers: Vec<std::task::Waker>,
}

/// Flutter `TickerFuture`: what [`Ticker::start`] and the animation
/// controller's runs (`forward`, `reverse`, `animate_to`, ...) return.
///
/// It completes when the run reaches its end. A run that is stopped or
/// replaced first is canceled: awaiting the future itself then never
/// finishes, as in Flutter, while [`or_cancel`](Self::or_cancel) reports the
/// cancellation and [`when_complete_or_cancel`](Self::when_complete_or_cancel)
/// runs either way.
#[derive(Clone)]
pub struct TickerFuture {
    state: Rc<RefCell<FutureState>>,
}

impl std::fmt::Debug for TickerFuture {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_tuple("TickerFuture")
            .field(&self.state.borrow().outcome)
            .finish()
    }
}

/// The error of [`TickerFuture::or_cancel`] when the run was canceled:
/// Flutter `TickerCanceled`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TickerCanceled;

impl std::fmt::Display for TickerCanceled {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("This ticker was canceled")
    }
}

impl std::error::Error for TickerCanceled {}

impl TickerFuture {
    fn with_outcome(outcome: Outcome) -> Self {
        Self {
            state: Rc::new(RefCell::new(FutureState {
                outcome,
                callbacks: Vec::new(),
                wakers: Vec::new(),
            })),
        }
    }

    pub(crate) fn pending() -> Self {
        Self::with_outcome(Outcome::Pending)
    }

    /// The one-event stream view of this run. Normal completion yields
    /// one unit and closes. A canceled bare future never yields or closes;
    /// use [Self::or_cancel] when cancellation must be observable.
    #[must_use]
    pub fn as_stream(&self) -> TickerStream {
        TickerStream {
            future: Some(self.clone()),
        }
    }

    /// Flutter `TickerFuture.complete()`: an already completed future, for
    /// runs that finish at once.
    #[must_use]
    pub fn complete() -> Self {
        Self::with_outcome(Outcome::Complete)
    }

    #[must_use]
    pub fn is_complete(&self) -> bool {
        self.state.borrow().outcome == Outcome::Complete
    }

    #[must_use]
    pub fn is_canceled(&self) -> bool {
        self.state.borrow().outcome == Outcome::Canceled
    }

    /// Whether the run is still going.
    #[must_use]
    pub fn is_pending(&self) -> bool {
        self.state.borrow().outcome == Outcome::Pending
    }

    /// Runs `callback` when the run completes; never if it is canceled
    /// (Flutter's `then` on the future).
    pub fn when_complete(&self, callback: impl FnOnce() + 'static) {
        self.on_outcome(move |completed| {
            if completed {
                callback();
            }
        });
    }

    /// Flutter `whenCompleteOrCancel`: runs `callback` once the run
    /// completes or is canceled.
    pub fn when_complete_or_cancel(&self, callback: impl FnOnce() + 'static) {
        self.on_outcome(move |_| callback());
    }

    fn on_outcome(&self, callback: impl FnOnce(bool) + 'static) {
        let outcome = self.state.borrow().outcome;
        match outcome {
            Outcome::Pending => self.state.borrow_mut().callbacks.push(Box::new(callback)),
            Outcome::Complete => callback(true),
            Outcome::Canceled => callback(false),
        }
    }

    /// Flutter `orCancel`: a future that resolves `Ok` when the run completes
    /// and `Err(TickerCanceled)` when it is canceled.
    #[must_use]
    pub fn or_cancel(&self) -> TickerOrCancel {
        TickerOrCancel(self.clone())
    }

    pub(crate) fn resolve(&self, completed: bool) {
        let (callbacks, wakers) = {
            let mut state = self.state.borrow_mut();
            if state.outcome != Outcome::Pending {
                return;
            }
            state.outcome = if completed {
                Outcome::Complete
            } else {
                Outcome::Canceled
            };
            (
                std::mem::take(&mut state.callbacks),
                std::mem::take(&mut state.wakers),
            )
        };
        for callback in callbacks {
            callback(completed);
        }
        for waker in wakers {
            waker.wake();
        }
    }

    fn poll_outcome(&self, context: &mut std::task::Context<'_>) -> Outcome {
        let mut state = self.state.borrow_mut();
        if state.outcome == Outcome::Pending
            && !state
                .wakers
                .iter()
                .any(|waker| waker.will_wake(context.waker()))
        {
            state.wakers.push(context.waker().clone());
        }
        state.outcome
    }
}

impl std::future::Future for TickerFuture {
    type Output = ();

    fn poll(
        self: std::pin::Pin<&mut Self>,
        context: &mut std::task::Context<'_>,
    ) -> std::task::Poll<()> {
        match self.poll_outcome(context) {
            Outcome::Complete => std::task::Poll::Ready(()),
            // A canceled run never completes, as in Flutter.
            Outcome::Pending | Outcome::Canceled => std::task::Poll::Pending,
        }
    }
}

/// One completion event from [TickerFuture::as_stream].
#[derive(Clone, Debug)]
pub struct TickerStream {
    future: Option<TickerFuture>,
}

impl futures_core::Stream for TickerStream {
    type Item = ();

    fn poll_next(
        mut self: std::pin::Pin<&mut Self>,
        context: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Self::Item>> {
        use std::future::Future;
        use std::task::Poll;

        let Some(future) = self.future.as_mut() else {
            return Poll::Ready(None);
        };
        match std::pin::Pin::new(future).poll(context) {
            Poll::Pending => Poll::Pending,
            Poll::Ready(()) => {
                self.future = None;
                Poll::Ready(Some(()))
            }
        }
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        (0, Some(usize::from(self.future.is_some())))
    }
}

impl futures_core::stream::FusedStream for TickerStream {
    fn is_terminated(&self) -> bool {
        self.future.is_none()
    }
}

/// The future of [`TickerFuture::or_cancel`].
#[derive(Clone, Debug)]
pub struct TickerOrCancel(TickerFuture);

impl std::future::Future for TickerOrCancel {
    type Output = Result<(), TickerCanceled>;

    fn poll(
        self: std::pin::Pin<&mut Self>,
        context: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Self::Output> {
        match self.0.poll_outcome(context) {
            Outcome::Complete => std::task::Poll::Ready(Ok(())),
            Outcome::Canceled => std::task::Poll::Ready(Err(TickerCanceled)),
            Outcome::Pending => std::task::Poll::Pending,
        }
    }
}
