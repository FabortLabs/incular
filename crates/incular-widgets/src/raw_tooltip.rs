//! Renderer-neutral implementation of Flutter's `RawTooltip` contract.
//!
//! The controller owns the tooltip state machine while the widget descriptor
//! only describes how the child, semantics, and anchored overlay are composed.
//! A mounted tooltip advances its deadlines on the runtime's frame clock.
//! Standalone hosts can drive the same state with [`RawTooltipController::poll`]
//! or [`RawTooltipController::tick`]. No timer threads are created here.
//!
//! # Platform-neutral limits
//!
//! `OverlayPortal` is a semantic transient portal. A constrained host can keep
//! it in the owning view while a capable desktop adapter can lift the same
//! retained relationship into a true transient surface without changing this
//! API. Pointer-down dismissal applies across the owning retained window,
//! after its hit-path listeners have identified the tooltip's own anchor
//! gesture. Separate host windows keep independent pointer routing.
//!
//! Use [`RawTooltip::with_animated_builder`] to receive Flutter's show/hide
//! animation for the tooltip content. The ordinary Rust component builder
//! retains its immediate, unanimated presentation unless a style is set.
//! Touch gestures request platform feedback through the window's optional
//! sound and haptic sinks. Desktop conventions produce no feedback.

use incular_animation::{
    AnimationController, AnimationSource, AnimationStatus, AnimationStyle, Curve, CurvedAnimation,
    DoubleAnimation,
};
use incular_core::time::Instant;
use incular_core::{finite_or_zero, reactivity::DependencySource};
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::fmt;
use std::rc::{Rc, Weak};
use std::time::Duration;

use incular_config::{Alignment, Constraints, TargetPlatform, TransientPresentation};
use incular_core::{Offset, Size};
use incular_gestures::{PointerDeviceKind, RawPointerEvent};
use incular_platform::SemanticsEvent;
use incular_rendering::LayerLink;
use incular_text::RichText;
use smart_default::SmartDefault;

use crate::{
    CompositedTransformFollower, CompositedTransformTarget, FocusNode, FocusableActionDetector,
    GestureDetector, HitTestBehavior, IgnorePointer, Listener, MouseRegion, OverlayPortal,
    Semantics, Text, Widget,
};

thread_local! {
    /// Weak handles make the registry lifecycle-safe for mounted and dropped
    /// controllers while retaining Flutter's dismiss-all behavior.
    static OPEN_TOOLTIPS: RefCell<Vec<Weak<RefCell<ControllerState>>>> =
        const { RefCell::new(Vec::new()) };
}

/// How a raw tooltip is triggered.
///
/// Mouse and trackpad hover are intentionally independent of this setting,
/// matching Flutter's `RawTooltip`: even `Manual` still responds to hover.
/// `Focus` is an Incular addition for the retained focus API.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TooltipTriggerMode {
    /// Show from controller calls and pointer hover only.
    Manual,
    /// Show after a touch/pen tap.
    Tap,
    /// Show after a touch/pen long press.
    #[default]
    LongPress,
    /// Show while the supplied focus node is focused.
    Focus,
    /// Kept as an explicit policy value for callers that want hover-only
    /// documentation; RawTooltip hover remains active for every mode.
    Hover,
}

/// Alias that makes the widget-specific type discoverable beside
/// `TooltipTriggerMode`.
pub type RawTooltipTriggerMode = TooltipTriggerMode;

/// Current logical visibility of a tooltip.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RawTooltipVisibility {
    #[default]
    Hidden,
    Waiting,
    Visible,
    Dismissing,
}

/// Alias for consumers that prefer the shorter state name.
pub type TooltipVisibility = RawTooltipVisibility;

/// Delays used by the raw tooltip state machine.
///
/// `show_duration` is the touch/pen visibility window after a recognized tap
/// or long press. It is independent of the presentation animation durations
/// configured with [`RawTooltip::animation_style`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, SmartDefault)]
pub struct RawTooltipDurations {
    pub wait_duration: Duration,
    #[default(Duration::from_millis(1_500))]
    pub show_duration: Duration,
    #[default(Duration::from_millis(100))]
    pub exit_duration: Duration,
}

impl RawTooltipDurations {
    #[must_use]
    pub const fn new(
        wait_duration: Duration,
        show_duration: Duration,
        exit_duration: Duration,
    ) -> Self {
        Self {
            wait_duration,
            show_duration,
            exit_duration,
        }
    }

    #[must_use]
    pub const fn wait(self) -> Duration {
        self.wait_duration
    }

    #[must_use]
    pub const fn show(self) -> Duration {
        self.show_duration
    }

    #[must_use]
    pub const fn exit(self) -> Duration {
        self.exit_duration
    }
}

/// Alias matching the shorter naming used by some retained widget APIs.
pub type TooltipDurations = RawTooltipDurations;

#[derive(Clone, Copy, Debug)]
enum PendingTransition {
    Show { at: Instant },
    Hide { at: Instant, force: bool },
}

// The portal owns this clock. Consumers subscribe to its values, but must
// not independently tick it (possibly multiple times in the same frame).
struct PresentationClock(AnimationController);

impl AnimationSource for PresentationClock {
    fn value(&self) -> f32 {
        self.0.value()
    }

    fn status(&self) -> AnimationStatus {
        self.0.status()
    }

    fn controllers(&self) -> Vec<AnimationController> {
        Vec::new()
    }

    fn changes(&self) -> DependencySource {
        self.0.changes()
    }
}

struct TooltipPresentation {
    timeline: AnimationController,
    curved: Rc<CurvedAnimation>,
    target_visible: Cell<bool>,
    mounted: Cell<bool>,
}

impl TooltipPresentation {
    fn new(style: AnimationStyle) -> Self {
        let timeline =
            AnimationController::new(style.duration.unwrap_or(Duration::from_millis(150)))
                .with_reverse_duration(style.reverse_duration.unwrap_or(Duration::from_millis(75)));
        let curved = CurvedAnimation::new(
            DoubleAnimation::new(PresentationClock(timeline.clone())),
            style.curve.clone().unwrap_or(Curve::FastOutSlowIn),
        );
        let curved = match style.reverse_curve.clone() {
            Some(reverse) => curved.reverse_curve(reverse),
            None => curved,
        };
        Self {
            curved: Rc::new(curved),
            timeline,
            target_visible: Cell::new(false),
            mounted: Cell::new(false),
        }
    }

    fn update_style(&self, style: &AnimationStyle) {
        self.timeline
            .set_duration(style.duration.unwrap_or(Duration::from_millis(150)));
        self.timeline.set_reverse_duration(Some(
            style.reverse_duration.unwrap_or(Duration::from_millis(75)),
        ));
        let curve = style.curve.clone().unwrap_or(Curve::FastOutSlowIn);
        let reverse = style.reverse_curve.clone();
        self.curved.set_curves(curve, reverse);
    }

    fn tick(&self, now: Instant, visible: bool) -> bool {
        if self.target_visible.replace(visible) != visible {
            // Flutter reverses from the last value actually sampled. Do not
            // advance the old direction on the frame applying a new request.
            if visible {
                self.timeline.forward(now);
            } else {
                self.timeline.reverse(now);
            }
        } else {
            self.timeline.tick(now);
        }
        let next = visible || self.timeline.is_active() || self.timeline.value() > 0.0;
        self.mounted.replace(next) != next
    }
}

impl Drop for TooltipPresentation {
    fn drop(&mut self) {
        self.timeline.dispose();
        self.curved.dispose();
    }
}

struct TooltipGestureFeedback {
    platform: TargetPlatform,
    sound: Option<incular_platform::SystemSound>,
    haptics: Option<crate::tree::HapticFeedbackSink>,
}

impl TooltipGestureFeedback {
    fn of(context: &crate::BuildContext<'_>) -> Self {
        Self {
            platform: context.depend_on::<TargetPlatform>().unwrap_or_default(),
            sound: context.system_sound(),
            haptics: context.haptic_feedback(),
        }
    }

    fn play(&self, controller: &RawTooltipController, long_press: bool) {
        if controller.state.borrow().detached || controller.is_presenting() {
            return;
        }
        controller.queue_gesture_semantics(long_press);
        crate::feedback::play_platform_feedback(
            self.platform,
            self.sound.as_ref(),
            self.haptics.as_ref(),
            long_press,
        );
    }
}

struct ControllerState {
    visible: bool,
    detached: bool,
    animation_style: Option<AnimationStyle>,
    presentation: Option<Rc<TooltipPresentation>>,
    hovering: HashSet<u64>,
    last_hover_dismissal: Option<(u64, Instant)>,
    tap_to_dismiss: bool,
    anchor_trigger_down: Option<(u64, u64, Instant)>,
    focused: bool,
    manual: bool,
    held: bool,
    pending: Option<PendingTransition>,
    durations: RawTooltipDurations,
    on_triggered: Option<Rc<dyn Fn()>>,
    accessibility: Option<(crate::tree::SemanticEventSink, String)>,
    pending_semantics: Vec<SemanticsEvent>,
    revision: Rc<Cell<u64>>,
}

/// Shared imperative state for a [`RawTooltip`].
///
/// All transitions are synchronous and renderer-neutral. The retained tree
/// observes [`Self::revision_cell`] through `Widget::stateful_layout_builder`
/// when a visibility transition changes the overlay composition.
#[derive(Clone)]
pub struct RawTooltipController {
    state: Rc<RefCell<ControllerState>>,
}

impl Default for RawTooltipController {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for RawTooltipController {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RawTooltipController")
            .field("state", &self.state())
            .field("visible", &self.is_visible())
            .field("hovering_devices", &self.hovering_devices())
            .field("focused", &self.has_focus())
            .finish()
    }
}

impl PartialEq for RawTooltipController {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.state, &other.state)
    }
}

impl Eq for RawTooltipController {}

impl RawTooltipController {
    #[must_use]
    pub fn new() -> Self {
        Self {
            state: Rc::new(RefCell::new(ControllerState {
                visible: false,
                detached: false,
                animation_style: None,
                presentation: None,
                hovering: HashSet::new(),
                last_hover_dismissal: None,
                tap_to_dismiss: false,
                anchor_trigger_down: None,
                focused: false,
                manual: false,
                held: false,
                pending: None,
                durations: RawTooltipDurations::default(),
                on_triggered: None,
                accessibility: None,
                pending_semantics: Vec::new(),
                revision: Rc::new(Cell::new(0)),
            })),
        }
    }

    #[must_use]
    pub fn with_durations(durations: RawTooltipDurations) -> Self {
        let controller = Self::new();
        controller.set_durations(durations);
        controller
    }

    fn queue_gesture_semantics(&self, long_press: bool) {
        let mut state = self.state.borrow_mut();
        if state
            .accessibility
            .as_ref()
            .is_some_and(|(sink, _)| sink.is_bound())
        {
            state.pending_semantics.push(if long_press {
                SemanticsEvent::LongPress
            } else {
                SemanticsEvent::Tap
            });
        }
    }

    pub(crate) fn take_semantics_events(&self) -> Vec<SemanticsEvent> {
        std::mem::take(&mut self.state.borrow_mut().pending_semantics)
    }

    /// Returns the retained invalidation cell used by `RawTooltip`.
    #[must_use]
    pub fn revision_cell(&self) -> Rc<Cell<u64>> {
        self.state.borrow().revision.clone()
    }

    /// Shows the tooltip immediately and keeps it open until an explicit hide,
    /// toggle, dismissal, or a later trigger policy changes it.
    pub fn show(&self) {
        let _ = self.show_at(incular_core::time::now());
    }

    /// Deterministic form of [`Self::show`]. Returns whether visibility changed.
    pub fn show_at(&self, _now: Instant) -> bool {
        let (changed, callback) = {
            let mut state = self.state.borrow_mut();
            if state.detached {
                return false;
            }
            state.pending = None;
            state.manual = true;
            let changed = set_visible(&mut state, true);
            let callback = changed.then(|| state.on_triggered.clone()).flatten();
            (changed, callback)
        };
        if changed {
            self.register_open();
        }
        invoke_callback(callback);
        changed
    }

    /// Shows the tooltip if hidden, mirroring Flutter's
    /// `RawTooltipState.ensureTooltipVisible` result.
    pub fn ensure_visible(&self) -> bool {
        self.ensure_visible_at(incular_core::time::now())
    }

    pub fn ensure_visible_at(&self, now: Instant) -> bool {
        if self.is_visible() {
            return false;
        }
        self.show_at(now)
    }

    /// Hides immediately and cancels any pending transition.
    pub fn hide(&self) {
        let _ = self.hide_at(incular_core::time::now());
    }

    pub fn hide_at(&self, _now: Instant) -> bool {
        let mut state = self.state.borrow_mut();
        state.pending = None;
        state.manual = false;
        state.held = false;
        set_visible(&mut state, false)
    }

    /// Toggles between explicit persistent show and hide.
    pub fn toggle(&self) {
        let _ = self.toggle_at(incular_core::time::now());
    }

    pub fn toggle_at(&self, now: Instant) -> bool {
        if self.is_visible() {
            self.hide_at(now)
        } else {
            self.show_at(now)
        }
    }

    /// Shows for a bounded programmatic lifetime. A zero duration is treated
    /// as an unbounded explicit show, matching the existing retained
    /// controller convention.
    pub fn show_for(&self, duration: Duration, now: Instant) {
        let (changed, callback) = {
            let mut state = self.state.borrow_mut();
            if state.detached {
                return;
            }
            state.manual = false;
            state.pending = None;
            let changed = set_visible(&mut state, true);
            if duration > Duration::ZERO {
                state.pending = Some(PendingTransition::Hide {
                    at: deadline(now, duration),
                    force: true,
                });
            }
            let callback = changed.then(|| state.on_triggered.clone()).flatten();
            (changed, callback)
        };
        if changed {
            self.register_open();
        }
        invoke_callback(callback);
    }

    /// Shows from a touch or pen tap and schedules the touch visibility window
    /// after the gesture has been accepted.
    pub fn trigger_tap(&self) {
        let _ = self.trigger_tap_at(incular_core::time::now());
    }

    pub fn trigger_tap_at(&self, now: Instant) -> bool {
        self.trigger_touch_at(now, false)
    }

    /// Shows from a touch or pen long press and schedules the touch visibility
    /// window after the gesture has been accepted.
    pub fn trigger_long_press(&self) {
        let _ = self.trigger_long_press_at(incular_core::time::now());
    }

    pub fn trigger_long_press_at(&self, now: Instant) -> bool {
        self.trigger_touch_at(now, false)
    }

    fn trigger_touch_at(&self, now: Instant, held: bool) -> bool {
        let (changed, callback) = {
            let mut state = self.state.borrow_mut();
            if state.detached {
                return false;
            }
            state.manual = false;
            state.held = held;
            state.pending = None;
            let changed = set_visible(&mut state, true);
            if !held && state.hovering.is_empty() && !state.focused {
                state.pending = Some(PendingTransition::Hide {
                    at: deadline(now, state.durations.show_duration),
                    force: false,
                });
            }
            // Flutter invokes onTriggered for every accepted tap/long press,
            // including a retrigger while the tooltip is already visible.
            let callback = state.on_triggered.clone();
            (changed, callback)
        };
        if changed {
            self.register_open();
        }
        invoke_callback(callback);
        changed
    }

    /// Records a mouse or trackpad device entering the target or overlay.
    pub fn mouse_enter(&self, device: u64) {
        let _ = self.mouse_enter_at(device, incular_core::time::now());
    }

    pub fn mouse_enter_at(&self, device: u64, now: Instant) -> bool {
        if self.state.borrow().detached {
            return false;
        }
        let handoff = self.dismiss_other_hovered(device, now);
        let reopening = self.is_presenting();
        let changed = {
            let mut state = self.state.borrow_mut();
            let same_packet = state.last_hover_dismissal.take() == Some((device, now));
            state.hovering.insert(device);
            if state.manual || state.focused {
                false
            } else if state.visible {
                // A new hover cancels both the exit delay and a touch deadline.
                if matches!(state.pending, Some(PendingTransition::Hide { .. })) {
                    state.pending = None;
                }
                false
            } else if handoff || reopening || same_packet || state.durations.wait_duration.is_zero()
            {
                state.pending = None;
                set_visible(&mut state, true)
            } else {
                // Every new pointer enter restarts the cold hover wait.
                state.pending = Some(PendingTransition::Show {
                    at: deadline(now, state.durations.wait_duration),
                });
                false
            }
        };
        if changed {
            self.register_open();
        }
        changed
    }

    /// Records a mouse or trackpad device leaving the target or overlay.
    pub fn mouse_exit(&self, device: u64) {
        let _ = self.mouse_exit_at(device, incular_core::time::now());
    }

    pub fn mouse_exit_at(&self, device: u64, now: Instant) -> bool {
        {
            let mut state = self.state.borrow_mut();
            if !state.hovering.remove(&device)
                || !state.hovering.is_empty()
                || state.manual
                || state.focused
            {
                false
            } else if !state.visible {
                if matches!(state.pending, Some(PendingTransition::Show { .. })) {
                    state.pending = None;
                }
                false
            } else if state.durations.exit_duration.is_zero() {
                state.pending = None;
                state.last_hover_dismissal = Some((device, now));
                set_visible(&mut state, false)
            } else {
                let exit_duration = state.durations.exit_duration;
                schedule_hide(&mut state, deadline(now, exit_duration), false);
                false
            }
        }
    }

    /// Synchronizes the optional focus trigger with a focus node.
    pub fn focus_changed(&self, focused: bool) {
        let _ = self.focus_changed_at(focused, incular_core::time::now());
    }

    pub fn focus_changed_at(&self, focused: bool, now: Instant) -> bool {
        let changed = {
            let mut state = self.state.borrow_mut();
            if state.detached {
                return false;
            }
            state.focused = focused;
            if focused {
                state.pending = None;
                if state.manual {
                    false
                } else {
                    set_visible(&mut state, true)
                }
            } else if state.manual || !state.hovering.is_empty() {
                false
            } else if !state.visible {
                if matches!(state.pending, Some(PendingTransition::Show { .. })) {
                    state.pending = None;
                }
                false
            } else if state.durations.exit_duration.is_zero() {
                state.pending = None;
                set_visible(&mut state, false)
            } else {
                let exit_duration = state.durations.exit_duration;
                schedule_hide(&mut state, deadline(now, exit_duration), false);
                false
            }
        };
        if changed {
            self.register_open();
        }
        changed
    }

    /// Dismisses in response to an unrecognized pointer down, matching
    /// Flutter's tap-to-dismiss policy for the owning window.
    pub fn dismiss_by_pointer(&self) {
        let _ = self.dismiss_by_pointer_at(incular_core::time::now());
    }

    pub fn dismiss_by_pointer_at(&self, now: Instant) -> bool {
        let mut state = self.state.borrow_mut();
        state.hovering.clear();
        state.pending = None;
        state.manual = false;
        state.held = false;
        let _ = now;
        set_visible(&mut state, false)
    }

    fn note_anchor_trigger_down(&self, event: RawPointerEvent) {
        self.state.borrow_mut().anchor_trigger_down =
            Some((event.device, event.pointer, event.time));
    }

    pub(crate) fn handle_window_pointer_down(&self, event: RawPointerEvent) {
        let dismiss = {
            let mut state = self.state.borrow_mut();
            if !state.tap_to_dismiss {
                return;
            }
            // The anchor Listener ran first. Leave this down for its tap or
            // long-press recognizer; unrelated downs dismiss pending or open
            // content even when there is no TapRegionSurface.
            let starts_trigger =
                state.anchor_trigger_down.take() == Some((event.device, event.pointer, event.time));
            !starts_trigger && (state.visible || state.pending.is_some())
        };
        if dismiss {
            self.dismiss_by_pointer_at(event.time);
        }
    }

    /// Cancels an in-progress tap/long-press trigger.
    pub fn cancel_trigger(&self) {
        let _ = self.cancel_trigger_at(incular_core::time::now());
    }

    pub fn cancel_trigger_at(&self, now: Instant) -> bool {
        if self.is_kept_open() {
            return false;
        }
        self.hide_at(now)
    }

    /// Schedules the touch deadline after a long-press recognizer releases.
    pub fn release_touch_at(&self, now: Instant) {
        let mut state = self.state.borrow_mut();
        if !std::mem::take(&mut state.held) {
            return;
        }
        if state.hovering.is_empty() && !state.focused && !state.manual && state.visible {
            let show_duration = state.durations.show_duration;
            schedule_hide(&mut state, deadline(now, show_duration), false);
        }
    }

    /// Applies one scheduled state transition. Returns whether the visible
    /// flag changed and therefore whether a retained rebuild is needed.
    pub fn tick(&self, now: Instant) -> bool {
        let changed = {
            let mut state = self.state.borrow_mut();
            match state.pending {
                Some(PendingTransition::Show { at }) if now >= at => {
                    state.pending = None;
                    if state.manual || state.focused || !state.hovering.is_empty() {
                        set_visible(&mut state, true)
                    } else {
                        false
                    }
                }
                Some(PendingTransition::Hide { at, force }) if now >= at => {
                    if force || (!state.manual && !state.focused && state.hovering.is_empty()) {
                        state.pending = None;
                        state.manual = false;
                        set_visible(&mut state, false)
                    } else {
                        state.pending = None;
                        false
                    }
                }
                _ => false,
            }
        };
        let visible = self.is_visible();
        let presentation = self.presentation();
        if changed && visible {
            self.register_open();
        }
        let presentation_changed =
            presentation.is_some_and(|presentation| presentation.tick(now, visible));
        if presentation_changed {
            bump_revision(&self.state.borrow().revision);
        }
        changed || presentation_changed
    }

    /// Convenience form for hosts whose frame clock is the system clock.
    pub fn poll(&self) -> bool {
        self.tick(incular_core::time::now())
    }

    /// Hides all controllers that have presented a tooltip in this thread.
    /// Weak registry entries are pruned as part of the operation.
    pub fn dismiss_all() -> bool {
        Self::dismiss_all_at(incular_core::time::now())
    }

    pub fn dismiss_all_at(now: Instant) -> bool {
        OPEN_TOOLTIPS.with(|open| {
            let mut open = open.borrow_mut();
            open.retain(|weak| weak.strong_count() != 0);
            // Do not use `Iterator::any` here: it short-circuits after the first
            // visible controller is hidden and leaves the remaining tooltips open.
            let mut changed = false;
            for weak in open.iter() {
                if let Some(state) = weak.upgrade() {
                    changed |= Self { state }.hide_at(now);
                }
            }
            changed
        })
    }

    /// Flutter-compatible spelling for [`Self::dismiss_all`].
    pub fn dismiss_all_tooltips() -> bool {
        Self::dismiss_all()
    }

    #[must_use]
    pub fn state(&self) -> RawTooltipVisibility {
        let state = self.state.borrow();
        if state.visible {
            if matches!(state.pending, Some(PendingTransition::Hide { .. })) {
                RawTooltipVisibility::Dismissing
            } else {
                RawTooltipVisibility::Visible
            }
        } else if matches!(state.pending, Some(PendingTransition::Show { .. })) {
            RawTooltipVisibility::Waiting
        } else {
            RawTooltipVisibility::Hidden
        }
    }

    #[must_use]
    pub fn is_visible(&self) -> bool {
        self.state.borrow().visible
    }

    fn is_presenting(&self) -> bool {
        let state = self.state.borrow();
        state.visible
            || state
                .presentation
                .as_ref()
                .is_some_and(|presentation| presentation.mounted.get())
    }

    pub(crate) fn presentation_is_active(&self) -> bool {
        self.state
            .borrow()
            .presentation
            .as_ref()
            .is_some_and(|presentation| presentation.timeline.is_active())
    }

    fn presentation(&self) -> Option<Rc<TooltipPresentation>> {
        let style = {
            let state = self.state.borrow();
            if state.presentation.is_some() || !state.visible {
                return state.presentation.clone();
            }
            state.animation_style.clone()?
        };
        let presentation = Rc::new(TooltipPresentation::new(style));
        self.state.borrow_mut().presentation = Some(presentation.clone());
        Some(presentation)
    }

    fn animation(&self) -> Option<DoubleAnimation> {
        self.presentation()
            .map(|presentation| presentation.curved.clone().into())
    }

    fn configure_animation(&self, style: Option<AnimationStyle>) {
        let presentation = {
            let mut state = self.state.borrow_mut();
            if state.animation_style == style {
                return;
            }
            state.animation_style.clone_from(&style);
            if style.is_some() {
                state.presentation.clone()
            } else {
                state.presentation.take()
            }
        };
        if let (Some(presentation), Some(style)) = (presentation, style) {
            presentation.update_style(&style);
        }
    }

    fn dispose_mount(&self) {
        let (presentation, callback) = {
            let mut state = self.state.borrow_mut();
            state.visible = false;
            state.detached = true;
            state.accessibility = None;
            state.pending_semantics.clear();
            state.hovering.clear();
            state.last_hover_dismissal = None;
            state.anchor_trigger_down = None;
            state.tap_to_dismiss = false;
            state.focused = false;
            state.manual = false;
            state.held = false;
            state.pending = None;
            state.animation_style = None;
            (state.presentation.take(), state.on_triggered.take())
        };
        let weak = Rc::downgrade(&self.state);
        OPEN_TOOLTIPS.with(|open| {
            open.borrow_mut()
                .retain(|entry| !Weak::ptr_eq(entry, &weak));
        });
        drop((presentation, callback));
    }

    #[must_use]
    pub fn is_waiting(&self) -> bool {
        matches!(self.state(), RawTooltipVisibility::Waiting)
    }

    #[must_use]
    pub fn is_dismissing(&self) -> bool {
        matches!(self.state(), RawTooltipVisibility::Dismissing)
    }

    #[must_use]
    pub fn pending_deadline(&self) -> Option<Instant> {
        match self.state.borrow().pending {
            Some(PendingTransition::Show { at } | PendingTransition::Hide { at, .. }) => Some(at),
            None => None,
        }
    }

    #[must_use]
    pub fn hovering_devices(&self) -> usize {
        self.state.borrow().hovering.len()
    }

    #[must_use]
    pub fn has_focus(&self) -> bool {
        self.state.borrow().focused
    }

    pub fn set_durations(&self, durations: RawTooltipDurations) {
        self.state.borrow_mut().durations = durations;
    }

    #[must_use]
    pub fn durations(&self) -> RawTooltipDurations {
        self.state.borrow().durations
    }

    /// Installs the programmatic/touch callback used by a `RawTooltip`.
    pub fn set_on_triggered(&self, callback: impl Fn() + 'static) {
        self.state.borrow_mut().on_triggered = Some(Rc::new(callback));
    }

    pub fn clear_on_triggered(&self) {
        self.state.borrow_mut().on_triggered = None;
    }

    pub(crate) fn set_triggered_callback(&self, callback: Option<Rc<dyn Fn()>>) {
        self.state.borrow_mut().on_triggered = callback;
    }

    fn register_open(&self) {
        let weak = Rc::downgrade(&self.state);
        OPEN_TOOLTIPS.with(|open| {
            let mut open = open.borrow_mut();
            open.retain(|entry| entry.strong_count() != 0 && !Weak::ptr_eq(entry, &weak));
            open.push(weak);
        });
    }

    fn dismiss_other_hovered(&self, device: u64, now: Instant) -> bool {
        OPEN_TOOLTIPS.with(|open| {
            let mut open = open.borrow_mut();
            open.retain(|weak| weak.strong_count() != 0);
            let mut handoff = false;
            for weak in open.iter() {
                let Some(state) = weak.upgrade() else {
                    continue;
                };
                if Rc::ptr_eq(&state, &self.state) {
                    continue;
                }
                let controller = Self { state };
                if controller.is_kept_open() {
                    continue;
                }
                // MouseTracker sends exits before enters. A nonanimated
                // tooltip can already be hidden by its exit from this packet.
                let just_exited = {
                    let mut peer = controller.state.borrow_mut();
                    let just_exited = peer.last_hover_dismissal == Some((device, now));
                    if just_exited {
                        peer.last_hover_dismissal = None;
                    }
                    just_exited
                };
                if controller.is_presenting() || just_exited {
                    let _ = controller.hide_at(now);
                    handoff = true;
                }
            }
            handoff
        })
    }

    fn is_kept_open(&self) -> bool {
        let state = self.state.borrow();
        state.manual || state.focused || !state.hovering.is_empty()
    }
}

fn set_visible(state: &mut ControllerState, visible: bool) -> bool {
    if state.visible == visible {
        return false;
    }
    if visible
        && !state
            .presentation
            .as_ref()
            .is_some_and(|presentation| presentation.mounted.get())
        && let Some((sink, message)) = &state.accessibility
        && sink.is_bound()
    {
        state
            .pending_semantics
            .push(SemanticsEvent::Tooltip(message.clone()));
    }
    state.visible = visible;
    if state.animation_style.is_some() {
        // Animation values drive paint; rebuild the overlay only at its
        // actual mount or dismissal edge, not when a fade changes direction.
        incular_animation::scheduler::schedule_frame();
    } else {
        bump_revision(&state.revision);
    }
    true
}

fn bump_revision(revision: &Cell<u64>) {
    revision.set(revision.get().checked_add(1).expect("revision exhausted"));
}

fn schedule_hide(state: &mut ControllerState, at: Instant, force: bool) {
    state.pending = Some(match state.pending {
        Some(PendingTransition::Hide {
            at: previous,
            force: previous_force,
        }) => PendingTransition::Hide {
            at: previous.min(at),
            force: previous_force || force,
        },
        _ => PendingTransition::Hide { at, force },
    });
}

fn deadline(now: Instant, duration: Duration) -> Instant {
    now.checked_add(duration).unwrap_or(now)
}

fn invoke_callback(callback: Option<Rc<dyn Fn()>>) {
    if let Some(callback) = callback {
        callback();
    }
}

fn is_touch_trigger_kind(kind: PointerDeviceKind) -> bool {
    !matches!(kind, PointerDeviceKind::Mouse)
}

fn is_trigger_pointer(mode: TooltipTriggerMode, kind: PointerDeviceKind) -> bool {
    is_touch_trigger_kind(kind)
        && matches!(
            mode,
            TooltipTriggerMode::Tap | TooltipTriggerMode::LongPress
        )
}

/// A renderer-neutral retained overlay builder.
#[derive(Clone)]
pub struct TooltipComponentBuilder(Rc<dyn Fn() -> Widget>);

impl TooltipComponentBuilder {
    #[must_use]
    pub fn new(builder: impl Fn() -> Widget + 'static) -> Self {
        Self(Rc::new(builder))
    }

    #[must_use]
    pub fn build(&self) -> Widget {
        (self.0)()
    }

    #[must_use]
    pub fn call(&self) -> Widget {
        self.build()
    }
}

impl<F> From<F> for TooltipComponentBuilder
where
    F: Fn() -> Widget + 'static,
{
    fn from(builder: F) -> Self {
        Self::new(builder)
    }
}

impl fmt::Debug for TooltipComponentBuilder {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("TooltipComponentBuilder(..)")
    }
}

impl PartialEq for TooltipComponentBuilder {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

/// Alias using Flutter's property name.
pub type RawTooltipBuilder = TooltipComponentBuilder;

/// A tooltip builder that receives the live, curved presentation animation.
pub type TooltipAnimationBuilder = Rc<dyn Fn(DoubleAnimation) -> Widget>;

/// Semantics label override set by the builder.
#[derive(Clone, Debug, Default)]
enum SemanticsOverride {
    /// Derive the label from the message.
    #[default]
    Inherit,
    /// Explicitly publish no label.
    Clear,
    /// Explicitly publish this label.
    Set(String),
}

/// Measured geometry passed to a tooltip position delegate. Coordinates are
/// relative to the owning overlay; target size is measured before transforms.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TooltipPositionContext {
    pub target: Offset,
    pub target_size: Size,
    pub tooltip_size: Size,
    pub overlay_size: Size,
    pub prefer_below: bool,
    pub vertical_offset: f32,
}

/// Computes the top-left of a measured tooltip in the owning overlay.
pub type TooltipPositionDelegate = Rc<dyn Fn(TooltipPositionContext) -> Offset>;

struct ViewportTooltipLayout {
    overlay_size: Size,
    target: Offset,
    target_size: Size,
    prefer_below: bool,
    vertical_offset: f32,
    custom: Option<TooltipPositionDelegate>,
}

impl crate::SingleChildLayoutDelegate for ViewportTooltipLayout {
    fn get_size(&self, _constraints: Constraints) -> Size {
        self.overlay_size
    }

    fn get_constraints_for_child(&self, _constraints: Constraints) -> Constraints {
        Constraints::loose(self.overlay_size)
    }

    fn get_position_for_child(&self, _size: Size, child: Size) -> Offset {
        let size = self.overlay_size;
        if let Some(custom) = &self.custom {
            custom(TooltipPositionContext {
                target: self.target,
                target_size: self.target_size,
                tooltip_size: child,
                overlay_size: size,
                prefer_below: self.prefer_below,
                vertical_offset: self.vertical_offset,
            })
        } else {
            crate::position_dependent_box(
                size,
                child,
                self.target,
                self.prefer_below,
                self.vertical_offset,
                10.0,
            )
        }
    }

    fn should_relayout(&self, old: &Self) -> bool {
        self.overlay_size != old.overlay_size
            || self.target != old.target
            || self.target_size != old.target_size
            || self.prefer_below != old.prefer_below
            || self.vertical_offset != old.vertical_offset
            || match (&self.custom, &old.custom) {
                (Some(a), Some(b)) => !Rc::ptr_eq(a, b),
                (None, None) => false,
                _ => true,
            }
    }
}

/// A retained, unthemed tooltip descriptor.
#[derive(Clone)]
pub struct RawTooltip {
    child: Widget,
    message: Option<String>,
    rich_message: Option<RichText>,
    tooltip_builder: Option<TooltipComponentBuilder>,
    animated_builder: Option<TooltipAnimationBuilder>,
    animation_style: Option<AnimationStyle>,
    controller: RawTooltipController,
    /// Whether the app chose the controller. Otherwise the mounted tooltip
    /// keeps the one of its first descriptor, so a rebuild leaves it open.
    explicit_controller: bool,
    trigger_mode: TooltipTriggerMode,
    focus_node: FocusNode,
    enabled: bool,
    durations: RawTooltipDurations,
    enable_tap_to_dismiss: bool,
    ignore_pointer: bool,
    enable_feedback: bool,
    on_triggered: Option<Rc<dyn Fn()>>,
    semantics_tooltip: SemanticsOverride,
    exclude_from_semantics: bool,
    prefer_below: bool,
    vertical_offset: f32,
    target_anchor: Option<Alignment>,
    follower_anchor: Option<Alignment>,
    offset: Option<Offset>,
    layer_link: LayerLink,
    explicit_layer_link: bool,
    position_delegate: Option<TooltipPositionDelegate>,
    last_pointer_time: Rc<Cell<Instant>>,
}

impl fmt::Debug for RawTooltip {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RawTooltip")
            .field("child", &self.child)
            .field("message", &self.message)
            .field("rich_message", &self.rich_message)
            .field("has_tooltip_builder", &self.tooltip_builder.is_some())
            .field("controller", &self.controller)
            .field("trigger_mode", &self.trigger_mode)
            .field("enabled", &self.enabled)
            .field("durations", &self.durations)
            .field("enable_tap_to_dismiss", &self.enable_tap_to_dismiss)
            .field("ignore_pointer", &self.ignore_pointer)
            .field("enable_feedback", &self.enable_feedback)
            .field("has_on_triggered", &self.on_triggered.is_some())
            .field("semantics_tooltip", &self.semantics_tooltip)
            .field("exclude_from_semantics", &self.exclude_from_semantics)
            .field("prefer_below", &self.prefer_below)
            .field("vertical_offset", &self.vertical_offset)
            .finish()
    }
}

impl RawTooltip {
    /// Creates a text-backed raw tooltip. An empty message disables the
    /// overlay, matching Flutter's empty-tooltip behavior.
    #[must_use]
    pub fn new(message: impl Into<String>, child: impl Into<Widget>) -> Self {
        Self {
            child: child.into(),
            message: Some(message.into()),
            rich_message: None,
            tooltip_builder: None,
            animated_builder: None,
            animation_style: None,
            controller: RawTooltipController::new(),
            explicit_controller: false,
            trigger_mode: TooltipTriggerMode::LongPress,
            focus_node: FocusNode::new(),
            enabled: true,
            durations: RawTooltipDurations::default(),
            enable_tap_to_dismiss: true,
            ignore_pointer: false,
            enable_feedback: true,
            on_triggered: None,
            semantics_tooltip: SemanticsOverride::Inherit,
            exclude_from_semantics: false,
            prefer_below: true,
            vertical_offset: 0.0,
            target_anchor: None,
            follower_anchor: None,
            offset: None,
            layer_link: LayerLink::default(),
            explicit_layer_link: false,
            position_delegate: None,
            last_pointer_time: Rc::new(Cell::new(incular_core::time::now())),
        }
    }

    #[must_use]
    pub fn empty(child: impl Into<Widget>) -> Self {
        Self::new(String::new(), child)
    }

    #[must_use]
    pub fn with_rich_message(rich_message: RichText, child: impl Into<Widget>) -> Self {
        let mut tooltip = Self::empty(child);
        tooltip.rich_message = Some(rich_message);
        tooltip
    }

    #[must_use]
    pub fn from_rich_message(rich_message: RichText, child: impl Into<Widget>) -> Self {
        Self::with_rich_message(rich_message, child)
    }

    #[must_use]
    pub fn with_builder(
        child: impl Into<Widget>,
        builder: impl Into<TooltipComponentBuilder>,
    ) -> Self {
        let mut tooltip = Self::empty(child);
        tooltip.tooltip_builder = Some(builder.into());
        tooltip
    }

    /// Supplies the tooltip's show and hide animation to its builder.
    #[must_use]
    pub fn with_animated_builder(
        child: impl Into<Widget>,
        builder: impl Fn(DoubleAnimation) -> Widget + 'static,
    ) -> Self {
        let mut tooltip = Self::empty(child);
        tooltip.animated_builder = Some(Rc::new(builder));
        tooltip
    }

    /// Selects the show and hide durations and curves.
    #[must_use]
    pub fn animation_style(mut self, style: AnimationStyle) -> Self {
        self.animation_style = Some(style);
        self
    }

    #[must_use]
    pub fn with_tooltip_builder(
        builder: impl Into<TooltipComponentBuilder>,
        child: impl Into<Widget>,
    ) -> Self {
        Self::with_builder(child, builder)
    }

    #[must_use]
    pub fn child(mut self, child: impl Into<Widget>) -> Self {
        self.child = child.into();
        self
    }

    #[must_use]
    pub fn set_message(mut self, message: impl Into<String>) -> Self {
        self.message = Some(message.into());
        self.rich_message = None;
        self.animated_builder = None;
        self.tooltip_builder = None;
        self
    }

    #[must_use]
    pub fn clear_message(mut self) -> Self {
        self.message = None;
        self.rich_message = None;
        self.animated_builder = None;
        self.tooltip_builder = None;
        self
    }

    #[must_use]
    pub fn set_rich_message(mut self, rich_message: RichText) -> Self {
        self.message = None;
        self.rich_message = Some(rich_message);
        self.animated_builder = None;
        self.tooltip_builder = None;
        self
    }

    #[must_use]
    pub fn set_tooltip_builder(mut self, builder: impl Into<TooltipComponentBuilder>) -> Self {
        self.message = None;
        self.rich_message = None;
        self.animated_builder = None;
        self.tooltip_builder = Some(builder.into());
        self
    }

    #[must_use]
    pub fn content(self, builder: impl Into<TooltipComponentBuilder>) -> Self {
        self.set_tooltip_builder(builder)
    }

    #[must_use]
    pub fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }

    #[must_use]
    pub fn rich_message(&self) -> Option<&RichText> {
        self.rich_message.as_ref()
    }

    #[must_use]
    pub fn tooltip_builder(&self) -> Option<&TooltipComponentBuilder> {
        self.tooltip_builder.as_ref()
    }

    #[must_use]
    pub fn controller(mut self, controller: RawTooltipController) -> Self {
        self.controller = controller;
        self.explicit_controller = true;
        self
    }

    #[must_use]
    pub fn controller_ref(&self) -> RawTooltipController {
        self.controller.clone()
    }

    #[must_use]
    pub fn focus_node(mut self, node: FocusNode) -> Self {
        self.focus_node = node;
        self
    }

    #[must_use]
    pub fn trigger_mode(mut self, mode: TooltipTriggerMode) -> Self {
        self.trigger_mode = mode;
        self
    }

    #[must_use]
    pub fn trigger_mode_value(&self) -> TooltipTriggerMode {
        self.trigger_mode
    }

    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    #[must_use]
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    #[must_use]
    pub fn durations(mut self, durations: RawTooltipDurations) -> Self {
        self.durations = durations;
        self
    }

    #[must_use]
    pub fn wait_duration(mut self, duration: Duration) -> Self {
        self.durations.wait_duration = duration;
        self
    }

    #[must_use]
    pub fn show_duration(mut self, duration: Duration) -> Self {
        self.durations.show_duration = duration;
        self
    }

    #[must_use]
    pub fn exit_duration(mut self, duration: Duration) -> Self {
        self.durations.exit_duration = duration;
        self
    }

    #[must_use]
    pub fn hover_delay(self, duration: Duration) -> Self {
        self.wait_duration(duration)
    }

    #[must_use]
    pub fn touch_delay(self, duration: Duration) -> Self {
        self.show_duration(duration)
    }

    #[must_use]
    pub fn dismiss_delay(self, duration: Duration) -> Self {
        self.exit_duration(duration)
    }

    #[must_use]
    pub fn durations_value(&self) -> RawTooltipDurations {
        self.durations
    }

    #[must_use]
    pub fn wait_duration_value(&self) -> Duration {
        self.durations.wait_duration
    }

    #[must_use]
    pub fn show_duration_value(&self) -> Duration {
        self.durations.show_duration
    }

    #[must_use]
    pub fn exit_duration_value(&self) -> Duration {
        self.durations.exit_duration
    }

    #[must_use]
    pub fn enable_tap_to_dismiss(mut self, enabled: bool) -> Self {
        self.enable_tap_to_dismiss = enabled;
        self
    }

    #[must_use]
    pub fn dismissible(self, enabled: bool) -> Self {
        self.enable_tap_to_dismiss(enabled)
    }

    #[must_use]
    pub fn is_tap_to_dismiss_enabled(&self) -> bool {
        self.enable_tap_to_dismiss
    }

    #[must_use]
    pub fn ignore_pointer(mut self, ignore: bool) -> Self {
        self.ignore_pointer = ignore;
        self
    }

    #[must_use]
    pub fn ignores_pointer(&self) -> bool {
        self.ignore_pointer
    }

    #[must_use]
    pub fn enable_feedback(mut self, enabled: bool) -> Self {
        self.enable_feedback = enabled;
        self
    }

    #[must_use]
    pub fn feedback_enabled(&self) -> bool {
        self.enable_feedback
    }

    #[must_use]
    pub fn on_triggered(mut self, callback: impl Fn() + 'static) -> Self {
        self.on_triggered = Some(Rc::new(callback));
        self
    }

    /// Supplies the accessible tooltip text. An explicitly empty value
    /// disables the visual tooltip; use [Self::clear_semantics_tooltip]
    /// to keep the visual content without an annotation.
    #[must_use]
    pub fn semantics_tooltip(mut self, tooltip: impl Into<String>) -> Self {
        self.semantics_tooltip = SemanticsOverride::Set(tooltip.into());
        self
    }

    #[must_use]
    pub fn clear_semantics_tooltip(mut self) -> Self {
        self.semantics_tooltip = SemanticsOverride::Clear;
        self
    }

    #[must_use]
    pub fn exclude_from_semantics(mut self, exclude: bool) -> Self {
        self.exclude_from_semantics = exclude;
        self
    }

    #[must_use]
    pub fn without_semantics(self) -> Self {
        self.exclude_from_semantics(true)
    }

    #[must_use]
    pub fn prefer_below(mut self, prefer_below: bool) -> Self {
        self.prefer_below = prefer_below;
        self
    }

    #[must_use]
    pub fn vertical_offset(mut self, offset: f32) -> Self {
        self.vertical_offset = finite_or_zero(offset);
        self
    }

    /// Overrides the default, viewport-constrained tooltip placement.
    /// A position delegate takes precedence over Incular's anchor options.
    #[must_use]
    pub fn position_delegate(
        mut self,
        delegate: impl Fn(TooltipPositionContext) -> Offset + 'static,
    ) -> Self {
        self.position_delegate = Some(Rc::new(delegate));
        self
    }

    #[must_use]
    pub fn target_anchor(mut self, anchor: Alignment) -> Self {
        self.target_anchor = Some(anchor);
        self
    }

    #[must_use]
    pub fn follower_anchor(mut self, anchor: Alignment) -> Self {
        self.follower_anchor = Some(anchor);
        self
    }

    #[must_use]
    pub fn offset(mut self, offset: Offset) -> Self {
        self.offset = Some(offset);
        self
    }

    #[must_use]
    pub fn position_anchors(
        mut self,
        target_anchor: Alignment,
        follower_anchor: Alignment,
        offset: Offset,
    ) -> Self {
        self.target_anchor = Some(target_anchor);
        self.follower_anchor = Some(follower_anchor);
        self.offset = Some(offset);
        self
    }

    /// Marks the anchor with `link`, so the popup and any other
    /// [`CompositedTransformFollower`] can follow it.
    #[must_use]
    pub fn layer_link(mut self, link: LayerLink) -> Self {
        self.layer_link = link;
        self.explicit_layer_link = true;
        self
    }

    fn has_overlay_content(&self) -> bool {
        if matches!(&self.semantics_tooltip, SemanticsOverride::Set(text) if text.is_empty()) {
            return false;
        }
        self.animated_builder.is_some()
            || self.tooltip_builder.is_some()
            || self
                .message
                .as_deref()
                .is_some_and(|message| !message.is_empty())
            || self
                .rich_message
                .as_ref()
                .is_some_and(|message| !message.plain_text().is_empty())
    }

    fn semantic_value(&self) -> Option<String> {
        if self.exclude_from_semantics {
            return None;
        }
        let value = match &self.semantics_tooltip {
            SemanticsOverride::Clear => None,
            SemanticsOverride::Set(text) => Some(text.clone()),
            SemanticsOverride::Inherit => {
                if let Some(message) = self
                    .message
                    .as_deref()
                    .filter(|message| !message.is_empty())
                {
                    Some(message.to_owned())
                } else {
                    // An empty text message must not shadow the rich fallback:
                    // constructors store it as Some("") rather than None.
                    self.rich_message.as_ref().map(RichText::plain_text)
                }
            }
        };
        value.filter(|value| !value.is_empty())
    }

    fn overlay_content(&self) -> Widget {
        if let (Some(builder), Some(animation)) =
            (self.animated_builder.as_ref(), self.controller.animation())
        {
            builder(animation)
        } else if let Some(builder) = self.tooltip_builder.as_ref() {
            builder.build()
        } else if let Some(message) = self.rich_message.as_ref() {
            message.clone().into()
        } else if let Some(message) = self.message.as_ref() {
            Text::new(message.clone()).into()
        } else {
            crate::SizedBox::shrink().into()
        }
    }

    fn build(&self, context: &crate::BuildContext<'_>) -> Widget {
        if !self.enabled || !self.has_overlay_content() {
            return self.child.clone();
        }

        if self.trigger_mode == TooltipTriggerMode::Focus {
            let _ = self
                .controller
                .focus_changed_at(self.focus_node.has_focus(), incular_core::time::now());
        }

        let controller = self.controller.clone();
        let placed_in_overlay = self.position_delegate.is_some()
            || !(self.explicit_layer_link
                || self.target_anchor.is_some()
                || self.follower_anchor.is_some()
                || self.offset.is_some());
        let anchor_child = self.semantic_value().map_or_else(
            || self.child.clone(),
            |tooltip| Semantics::new(self.child.clone()).tooltip(tooltip).into(),
        );
        // The overlay places its popup from the anchor's geometry. A leader
        // layer nothing follows would only cost the scene its shortcuts.
        let mut anchor: Widget = if placed_in_overlay && !self.explicit_layer_link {
            anchor_child
        } else {
            CompositedTransformTarget::new(self.layer_link.clone(), anchor_child).into()
        };

        // RawTooltip listens for hover on every trigger mode. The same device
        // set is used by the overlay region below so moving into the popup
        // does not start the exit delay.
        let hover_controller = controller.clone();
        let exit_controller = controller.clone();
        anchor = MouseRegion::new(anchor)
            .tooltip_exclusive()
            .on_enter(move |event| {
                let _ = hover_controller.mouse_enter_at(event.device, event.time);
            })
            .on_exit(move |event| {
                let _ = exit_controller.mouse_exit_at(event.device, event.time);
            })
            .into();

        let uses_touch_gesture = matches!(
            self.trigger_mode,
            TooltipTriggerMode::Tap | TooltipTriggerMode::LongPress
        );
        if uses_touch_gesture || self.enable_tap_to_dismiss {
            let last_event_time = self.last_pointer_time.clone();
            let down_controller = controller.clone();
            let mode = self.trigger_mode;
            let dismissible = self.enable_tap_to_dismiss;
            let down_time = last_event_time.clone();
            let mut listener = Listener::new(anchor).behavior(HitTestBehavior::Opaque);
            listener = listener.on_pointer_down(move |event| {
                down_time.set(event.time);
                if dismissible
                    && is_trigger_pointer(mode, event.kind)
                    && event
                        .button
                        .is_none_or(|button| button == incular_core::PRIMARY_POINTER_BUTTON)
                {
                    down_controller.note_anchor_trigger_down(event);
                }
            });
            let up_time = last_event_time.clone();
            listener = listener
                .on_pointer_up(move |event| up_time.set(event.time))
                .on_pointer_cancel({
                    let cancel_time = last_event_time.clone();
                    let release = controller.clone();
                    move |event| {
                        cancel_time.set(event.time);
                        release.release_touch_at(event.time);
                    }
                });
            anchor = listener.into();

            if uses_touch_gesture {
                let mut gestures = GestureDetector::new(anchor)
                    .supported_devices([
                        PointerDeviceKind::Touch,
                        PointerDeviceKind::Stylus,
                        PointerDeviceKind::InvertedStylus,
                        PointerDeviceKind::Trackpad,
                        PointerDeviceKind::Unknown,
                    ])
                    .exclude_from_semantics(true)
                    .behavior(HitTestBehavior::DeferToChild);
                let trigger = controller.clone();
                let trigger_time = last_event_time.clone();
                let cancel = controller.clone();
                let cancel_time = last_event_time.clone();
                let dismiss_canceled = move || {
                    if dismissible {
                        let _ = cancel.dismiss_by_pointer_at(cancel_time.get());
                    }
                };
                let feedback = self
                    .enable_feedback
                    .then(|| TooltipGestureFeedback::of(context));
                if self.trigger_mode == TooltipTriggerMode::Tap {
                    gestures = gestures
                        .on_tap(move || {
                            if let Some(feedback) = &feedback {
                                feedback.play(&trigger, false);
                            }
                            let _ = trigger.trigger_tap_at(trigger_time.get());
                        })
                        .on_tap_cancel(dismiss_canceled);
                } else {
                    let release = controller.clone();
                    gestures = gestures
                        .on_long_press(move || {
                            if let Some(feedback) = &feedback {
                                feedback.play(&trigger, true);
                            }
                            let _ = trigger.trigger_touch_at(trigger_time.get(), true);
                        })
                        .on_long_press_up(move || release.release_touch_at(last_event_time.get()))
                        .on_long_press_cancel(dismiss_canceled);
                }
                anchor = gestures.into();
            }
        }

        if self.trigger_mode == TooltipTriggerMode::Focus {
            let focus_controller = controller.clone();
            let focus_node = self.focus_node.clone();
            anchor = FocusableActionDetector::new(anchor)
                .focus_node(focus_node)
                .enabled(self.enabled)
                .on_focus_change(move |focused| {
                    let _ = focus_controller.focus_changed_at(focused, incular_core::time::now());
                })
                .into();
        }

        let presented = controller.is_presenting();
        let dismiss_controller = controller.clone();
        let mut portal = OverlayPortal::new(anchor)
            .role(crate::TransientRole::Tooltip)
            .dismiss_policy(crate::TransientDismissPolicy {
                escape: true,
                ..crate::TransientDismissPolicy::tooltip()
            })
            .on_dismiss(move |_| dismiss_controller.hide())
            .tooltip_timer(controller.clone())
            .show(presented);
        if placed_in_overlay {
            portal = portal.presentation(TransientPresentation::Overlay);
        }
        // Showing the tooltip renews this builder, so a closed one needs
        // nothing beyond its anchor.
        if !presented {
            return portal.into();
        }

        let mut popup = self.overlay_content();
        let popup_hover_controller = controller.clone();
        let popup_exit_controller = controller.clone();
        popup = MouseRegion::new(popup)
            .tooltip_exclusive()
            .on_enter(move |event| {
                let _ = popup_hover_controller.mouse_enter_at(event.device, event.time);
            })
            .on_exit(move |event| {
                let _ = popup_exit_controller.mouse_exit_at(event.device, event.time);
            })
            .into();
        popup = IgnorePointer::new(popup)
            .ignoring(self.ignore_pointer)
            .into();
        if self.animated_builder.is_some() {
            // Keep an unlabeled semantic container for the visible portal
            // even at opacity zero. The fade still controls whether the
            // content contributes its own label. A measured overlay grafts
            // this branch under the anchor without merging the two labels.
            popup = popup.semantics(
                crate::ExplicitSemantics::new(incular_semantics::SemanticRole::GenericContainer)
                    .state(incular_semantics::SemanticState {
                        container: true,
                        ..Default::default()
                    }),
            );
        }

        if placed_in_overlay {
            let custom = self.position_delegate.clone();
            let prefer_below = self.prefer_below;
            let vertical_offset = self.vertical_offset;
            return portal
                .overlay_child_geometry_builder(move |context, geometry| {
                    let Some(geometry) = geometry.filter(|geometry| geometry.anchor_projectable)
                    else {
                        return crate::SizedBox::shrink().into();
                    };
                    let viewport = geometry.info.overlay_size;
                    let bottom_inset = context.media_query_view_insets().unwrap_or_default().bottom;
                    let available =
                        Size::new(viewport.width, (viewport.height - bottom_inset).max(0.0));
                    crate::CustomSingleChildLayout::new(
                        ViewportTooltipLayout {
                            overlay_size: available,
                            target: geometry.anchor_center,
                            target_size: geometry.info.child_size,
                            prefer_below,
                            vertical_offset,
                            custom: custom.clone(),
                        },
                        popup.clone(),
                    )
                    .into()
                })
                .into();
        }

        let target_anchor = self.target_anchor.unwrap_or(if self.prefer_below {
            Alignment::BOTTOM_CENTER
        } else {
            Alignment::TOP_CENTER
        });
        let follower_anchor = self.follower_anchor.unwrap_or(if self.prefer_below {
            Alignment::TOP_CENTER
        } else {
            Alignment::BOTTOM_CENTER
        });
        let popup_offset = self.offset.unwrap_or_else(|| {
            let vertical = if self.prefer_below {
                self.vertical_offset
            } else {
                -self.vertical_offset
            };
            Offset::new(0.0, vertical)
        });
        let follower = CompositedTransformFollower::new(self.layer_link.clone(), popup)
            .show_when_unlinked(false)
            .target_anchor(target_anchor)
            .follower_anchor(follower_anchor)
            .offset(popup_offset);

        portal.overlay_child(follower).into()
    }
}

struct TooltipMount {
    controller: RefCell<RawTooltipController>,
}

impl crate::tree::RetainedState for TooltipMount {
    const DISPOSE_ON_UNMOUNT: bool = true;

    fn rebind_revision(&self, _: Rc<Cell<u64>>) {}

    fn dispose(&self) {
        self.controller.borrow().dispose_mount();
    }
}

impl From<RawTooltip> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: RawTooltip) -> Self {
        let value = Rc::new(value);
        let initial_controller = value.controller.clone();
        Widget::mount_scoped_builder(
            move |_| TooltipMount {
                controller: RefCell::new(initial_controller.clone()),
            },
            move |mount, context| {
                let mut value = value.clone();
                if !value.explicit_controller {
                    let kept = mount.controller.borrow().clone();
                    if kept != value.controller {
                        Rc::make_mut(&mut value).controller = kept;
                    }
                }
                if *mount.controller.borrow() != value.controller {
                    mount
                        .controller
                        .replace(value.controller.clone())
                        .dispose_mount();
                }
                if value.enabled {
                    {
                        let mut state = value.controller.state.borrow_mut();
                        state.detached = false;
                        state.tap_to_dismiss = value.enable_tap_to_dismiss;
                        state.accessibility = if value.has_overlay_content() {
                            context
                                .find::<crate::tree::SemanticEventSink>()
                                .map(|sink| (sink, value.semantic_value().unwrap_or_default()))
                        } else {
                            state.pending_semantics.clear();
                            None
                        };
                    }
                    value.controller.set_durations(value.durations);
                    value
                        .controller
                        .set_triggered_callback(value.on_triggered.clone());
                    value
                        .controller
                        .configure_animation(value.animation_style.clone().or_else(|| {
                            value
                                .animated_builder
                                .is_some()
                                .then(AnimationStyle::default)
                        }));
                } else if !value.controller.state.borrow().detached {
                    // A disabled descriptor must not register a phantom
                    // open tooltip or waive another tooltip's hover delay.
                    value.controller.dispose_mount();
                }
                let revision = value.controller.revision_cell();
                Widget::stateful_builder(revision, move |context| value.build(context))
            },
        )
    }
}
