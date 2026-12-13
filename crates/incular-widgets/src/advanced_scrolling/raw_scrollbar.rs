//! `RawScrollbar` geometry and pointer interaction.
//!
//! Flutter's raw scrollbar is an overlay render object rather than a second
//! scroll position. The implementation here keeps that distinction: the
//! existing [`ScrollController`] remains the source of truth and this module
//! only derives a track/thumb pair and maps pointer motion back to its offset.

use incular_core::time::Instant;
use std::{cell::Cell, fmt, rc::Rc, time::Duration};

use incular_animation::Curve;
use incular_config::{Axis, EdgeInsets, EdgeInsetsGeometry, TargetPlatform, TextDirection};
use incular_core::{Color, Offset, Rect, Size};
use incular_core::{finite_non_negative, finite_or_zero};
use incular_gestures::VelocityTracker;
use incular_scroll::{
    ActivityOrigin, BoundaryPhysics, FlingSimulation, OwnedActivity, ScrollController,
    ScrollMetrics, ScrollNotification, ScrollNotificationType,
};
use smart_default::SmartDefault;

use crate::gestures::PointerDeviceKind;
use crate::{MouseCursor, Radius, ShapeBorder};

/// Flutter `_kScrollbarFadeDuration` (`widgets/scrollbar.dart:43`).
pub(crate) const SCROLLBAR_FADE_DURATION: Duration = Duration::from_millis(300);
/// Flutter `_kScrollbarTimeToFade` (`widgets/scrollbar.dart:44`).
pub(crate) const SCROLLBAR_TIME_TO_FADE: Duration = Duration::from_millis(600);
/// Flutter `_kMinInteractiveSize` (`widgets/scrollbar.dart:41`): the touch and
/// hover target around a thumb is at least this large.
const MIN_INTERACTIVE_SIZE: f32 = 48.0;

/// A request recorded between frames and applied with the next frame's time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum ScrollbarFadeCommand {
    /// `_fadeoutAnimationController.forward()`.
    Forward,
    /// `_fadeoutTimer?.cancel()`.
    CancelTimer,
    /// `_maybeStartFadeoutTimer()`: restart the timer that reverses the fade.
    StartTimer,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct FadeAnimation {
    from: f32,
    to: f32,
    started: Instant,
    duration: Duration,
}

/// The fade of Flutter's `RawScrollbarState`: an `AnimationController` of
/// `fadeDuration` whose value runs through `Curves.fastOutSlowIn` to give the
/// thumb's opacity, and the `timeToFade` timer that reverses it.
///
/// Time only enters through [`Self::advance`], so user input can be recorded
/// without a clock and still replay deterministically on the next frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ScrollbarFade {
    /// `RawScrollbar.fadeDuration`.
    fade_duration: Duration,
    /// `RawScrollbar.timeToFade`.
    time_to_fade: Duration,
    value: f32,
    animation: Option<FadeAnimation>,
    timer_deadline: Option<Instant>,
    /// Requests since the last frame, oldest first. A frame sees at most a
    /// handful of pointer and scroll events; the newest replaces the last slot
    /// beyond that, which only ever coalesces repeated identical requests.
    commands: [Option<ScrollbarFadeCommand>; 4],
    showing: bool,
}

impl Default for ScrollbarFade {
    fn default() -> Self {
        Self {
            fade_duration: SCROLLBAR_FADE_DURATION,
            time_to_fade: SCROLLBAR_TIME_TO_FADE,
            value: 0.0,
            animation: None,
            timer_deadline: None,
            commands: [None; 4],
            showing: false,
        }
    }
}

impl ScrollbarFade {
    /// Sets `fadeDuration` and `timeToFade`; a running fade keeps its timing.
    pub(crate) fn set_durations(&mut self, fade_duration: Duration, time_to_fade: Duration) {
        self.fade_duration = fade_duration;
        self.time_to_fade = time_to_fade;
    }

    /// `_fadeoutOpacityAnimation.value`.
    pub(crate) fn opacity(&self) -> f32 {
        Curve::FastOutSlowIn.apply(self.value)
    }

    /// A delay alone needs a single timed wake, not continuous animation.
    pub(crate) fn frame_demand(&self) -> (bool, Option<Instant>) {
        (self.animation.is_some(), self.timer_deadline)
    }

    pub(crate) fn queue(&mut self, command: ScrollbarFadeCommand) {
        let slot = self
            .commands
            .iter()
            .position(Option::is_none)
            .unwrap_or(self.commands.len() - 1);
        self.commands[slot] = Some(command);
    }

    /// `AnimationStatus.isForwardOrCompleted`.
    fn is_forward_or_completed(&self) -> bool {
        match self.animation {
            Some(animation) => animation.to > animation.from,
            None => self.value >= 1.0,
        }
    }

    fn animate_to(&mut self, target: f32, now: Instant) {
        if self.value == target {
            self.animation = None;
            return;
        }
        // AnimationController.animateTo scales the duration by the distance
        // left to travel.
        let fraction = (target - self.value).abs();
        self.animation = Some(FadeAnimation {
            from: self.value,
            to: target,
            started: now,
            duration: self.fade_duration.mul_f32(fraction),
        });
    }

    /// Moves the running animation to `at`.
    fn step(&mut self, at: Instant) {
        let Some(animation) = self.animation else {
            return;
        };
        let elapsed = at.saturating_duration_since(animation.started);
        let progress = if animation.duration.is_zero() {
            1.0
        } else {
            (elapsed.as_secs_f32() / animation.duration.as_secs_f32()).clamp(0.0, 1.0)
        };
        self.value = animation.from + (animation.to - animation.from) * progress;
        if progress >= 1.0 {
            self.value = animation.to;
            self.animation = None;
        }
    }

    /// Drops pending animation work for a scrollbar that cannot paint.
    /// The returned flag indicates existing thumb pixels need repaint.
    pub(crate) fn reset_hidden(&mut self) -> bool {
        let had_pixels = self.value != 0.;
        self.value = 0.;
        self.animation = None;
        self.timer_deadline = None;
        self.commands.fill(None);
        self.showing = false;
        had_pixels
    }

    /// Applies recorded requests and the scrollbar's visibility policy at
    /// `now`, then steps the animation and timer. Returns whether the fade
    /// still needs frames (it is animating or a timer is pending).
    ///
    /// `show_scrollbar` is `RawScrollbar.thumbVisibility ?? false` and
    /// `scrollable` whether the content can scroll at all
    /// (`maxScrollExtent > minScrollExtent`).
    pub(crate) fn advance(&mut self, now: Instant, show_scrollbar: bool, scrollable: bool) -> bool {
        for command in std::mem::take(&mut self.commands).into_iter().flatten() {
            match command {
                ScrollbarFadeCommand::Forward => {
                    if !self.is_forward_or_completed() {
                        self.animate_to(1.0, now);
                    }
                }
                ScrollbarFadeCommand::CancelTimer => self.timer_deadline = None,
                ScrollbarFadeCommand::StartTimer => {
                    // `_maybeStartFadeoutTimer` only arms without
                    // thumbVisibility; a visible thumb never fades out.
                    if !show_scrollbar {
                        self.timer_deadline = Some(now + self.time_to_fade);
                    }
                }
            }
        }
        if show_scrollbar != self.showing {
            // didUpdateWidget: thumbVisibility changed.
            self.showing = show_scrollbar;
            if show_scrollbar {
                self.timer_deadline = None;
                self.animate_to(1.0, now);
            } else {
                self.animate_to(0.0, now);
            }
        } else if show_scrollbar && !self.is_forward_or_completed() {
            // _handleScrollMetricsNotification.
            self.animate_to(1.0, now);
        }
        if !scrollable && self.is_forward_or_completed() {
            // _handleScrollNotification: nothing to scroll hides the bar.
            self.animate_to(0.0, now);
        }
        if let Some(deadline) = self.timer_deadline
            && now >= deadline
        {
            // The timer fires at its deadline, not at the frame that notices
            // it: bring the animation to that instant, then reverse from it.
            self.timer_deadline = None;
            self.step(deadline);
            self.animate_to(0.0, deadline);
        }
        self.step(now);
        self.animation.is_some() || self.timer_deadline.is_some()
    }
}

/// Which edge receives the scrollbar overlay.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum RawScrollbarOrientation {
    /// Infer the edge from the scroll axis and ambient text direction.
    #[default]
    Auto,
    /// Place a vertical scrollbar on the right edge.
    Right,
    /// Place a vertical scrollbar on the left edge.
    Left,
    /// Place a horizontal scrollbar on the bottom edge.
    Bottom,
    /// Place a horizontal scrollbar on the top edge.
    Top,
}

impl RawScrollbarOrientation {
    pub(super) fn resolve(self, axis: Axis, text_direction: TextDirection) -> (Self, Axis) {
        match self {
            Self::Auto => match (axis, text_direction) {
                (Axis::Horizontal, _) => (Self::Bottom, axis),
                (Axis::Vertical, TextDirection::Ltr) => (Self::Right, axis),
                (Axis::Vertical, TextDirection::Rtl) => (Self::Left, axis),
            },
            Self::Left | Self::Right => (self, Axis::Vertical),
            Self::Top | Self::Bottom => (self, Axis::Horizontal),
        }
    }
}

/// The renderer-independent style inputs used by [`RawScrollbar`].
#[derive(Clone, Copy, Debug, PartialEq, SmartDefault)]
pub struct RawScrollbarStyle {
    /// Thickness of the track and thumb in the cross axis.
    #[default(6.0)]
    pub thickness: f32,
    /// Minimum thumb extent when the content is larger than the viewport.
    #[default(18.0)]
    pub min_thumb_extent: f32,
    /// Thumb floor used while overscrolling (Flutter's `minOverscrollLength`).
    /// The thumb minimum shrinks toward this floor over the first 20% of
    /// overscroll.
    #[default(18.0)]
    pub min_overscroll_thumb_extent: f32,
    /// Empty space inset from both ends of the main axis.
    pub main_axis_margin: f32,
    /// Empty space inset from the overlay edge in the cross axis.
    pub cross_axis_margin: f32,
    /// Insets around the track. When absent, mounted bars inherit the
    /// nearest MediaQuery's safe-area padding.
    pub padding: Option<EdgeInsetsGeometry>,
    /// Legacy track fill: nontransparent ink opts into painting a track
    /// without a border unless `track_visibility` is explicitly set.
    pub track_color: Color,
    /// With a permanently visible thumb, opts into Flutter's track and border.
    pub track_visibility: Option<bool>,
    /// Overrides the track fill when `track_visibility` is true.
    pub track_fill_color: Option<Color>,
    /// Overrides the one-pixel inner track edge when `track_visibility` is true.
    pub track_border_color: Option<Color>,
    /// Rounded track corners, independent of the thumb's radius.
    pub track_radius: Option<Radius>,
    /// Rounded thumb corners. An omitted radius draws a square thumb.
    pub radius: Option<Radius>,
    /// Thumb paint color.
    #[default(Color::rgba(188, 188, 188, 102))]
    pub thumb_color: Color,
    /// Overlay edge.
    pub orientation: RawScrollbarOrientation,
    /// Whether pointer interaction is enabled.
    #[default(true)]
    pub interactive: bool,
    /// Flutter's `RawScrollbar.thumbVisibility`. `Some(true)` keeps the thumb
    /// visible; `None` and `Some(false)` hide it at rest, revealing it while
    /// the content scrolls or the pointer hovers it and fading it out
    /// `time_to_fade` after the last activity.
    pub thumb_visibility: Option<bool>,
    /// Flutter `fadeDuration`: how long the thumb takes to fade in or out.
    #[default(SCROLLBAR_FADE_DURATION)]
    pub fade_duration: Duration,
    /// Flutter `timeToFade`: how long the thumb stays after the last
    /// activity before fading out.
    #[default(SCROLLBAR_TIME_TO_FADE)]
    pub time_to_fade: Duration,
}

impl RawScrollbarStyle {
    fn assert_valid_visibility(self) {
        debug_assert!(
            !(self.thumb_visibility == Some(false) && self.track_visibility == Some(true)),
            "RawScrollbar: a visible track requires a visible thumb",
        );
    }

    fn normalized(self) -> Self {
        Self {
            thickness: finite_positive(self.thickness, 1.0),
            // Zero is a valid configured floor; infinity is capped by
            // the available track when calculating its geometry.
            min_thumb_extent: self.min_thumb_extent.max(0.0),
            min_overscroll_thumb_extent: self.min_overscroll_thumb_extent.max(0.0),
            main_axis_margin: finite_or_zero(self.main_axis_margin),
            cross_axis_margin: finite_non_negative(self.cross_axis_margin),
            ..self
        }
    }
}

/// The computed scrollbar geometry for one viewport size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RawScrollbarGeometry {
    /// Whether the track/thumb are painted: the content can scroll and the
    /// fade has not hidden them (Flutter paints nothing at opacity 0).
    pub visible: bool,
    /// The thumb's opacity from the fade, `Curves.fastOutSlowIn` applied.
    pub opacity: f32,
    /// Track rectangle in viewport coordinates.
    pub track: Rect,
    /// Thumb rectangle in viewport coordinates.
    pub thumb: Rect,
    /// Current minimum logical scroll offset: zero unless the viewport has
    /// content before its center.
    pub min_scroll_extent: f32,
    /// Current maximum logical scroll offset.
    pub max_scroll_extent: f32,
    /// Distance available to move the thumb's leading edge.
    pub thumb_travel: f32,
    /// Content extent reported by the controller.
    pub content_extent: f32,
    /// Viewport extent reported by the controller.
    pub viewport_extent: f32,
}

impl RawScrollbarGeometry {
    /// The scroll range the thumb travels across.
    #[must_use]
    pub fn scroll_range(&self) -> f32 {
        self.max_scroll_extent - self.min_scroll_extent
    }

    /// The scroll offset at `fraction` of the thumb's travel.
    #[must_use]
    pub fn offset_at(&self, fraction: f32) -> f32 {
        self.min_scroll_extent + self.scroll_range() * fraction
    }

    fn offset_at_track_distance(&self, distance: f32) -> f32 {
        let min = f64::from(self.min_scroll_extent);
        let range = f64::from(self.max_scroll_extent) - min;
        // Match ScrollbarPainter.getTrackToScroll: multiply before dividing
        // and narrow once, so an exact 10px move at a 2:1 ratio stays 20px.
        (min + range * f64::from(distance) / f64::from(self.thumb_travel)) as f32
    }

    /// Returns whether a point is inside the painted thumb.
    #[must_use]
    pub fn thumb_contains(self, point: Offset) -> bool {
        self.visible && scrollbar_rect_contains(self.thumb, point)
    }

    /// Returns whether a point is inside the painted track.
    #[must_use]
    pub fn track_contains(self, point: Offset) -> bool {
        self.visible && scrollbar_rect_contains(self.track, point)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RawScrollbarPart {
    Thumb,
    Track,
}

/// Press-relative motion in the traversable part of the track. Its origin
/// does not include media padding, so moving the track under a held pointer
/// cannot be mistaken for a gesture sample.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ThumbDragMotion {
    start_pointer: f32,
    pub(crate) last_pointer: f32,
    start_track_offset: f64,
}

impl ThumbDragMotion {
    pub(crate) fn new(pointer: f32, pixels: f32, range: f64, travel: f32) -> Self {
        let start_track_offset = if range > 0. {
            f64::from(pixels) / range * f64::from(travel)
        } else {
            0.
        };
        Self {
            start_pointer: pointer,
            last_pointer: pointer,
            start_track_offset,
        }
    }

    pub(crate) fn target(
        self,
        pointer: f32,
        reverse: bool,
        range: f64,
        travel: f32,
        previous: f32,
    ) -> Option<f32> {
        if pointer == self.last_pointer || range <= 0. || travel <= 0. {
            return None;
        }
        let direction = if reverse { -1. } else { 1. };
        let total = f64::from((pointer - self.start_pointer) * direction);
        let step = f64::from((pointer - self.last_pointer) * direction);
        let scale = range / f64::from(travel);
        let mapped = ((self.start_track_offset + total) * scale) as f32;
        // If changing travel would reverse the drag, use only the latest
        // pointer step from the current offset.
        Some(
            if total > 0. && mapped < previous || total < 0. && mapped > previous {
                (f64::from(previous) + step * scale) as f32
            } else {
                mapped
            },
        )
    }
}

#[derive(Debug)]
struct ThumbDrag {
    motion: ThumbDragMotion,
    velocity_tracker: Option<VelocityTracker>,
    /// The bracket this drag owns. Release closes exactly this activity;
    /// a newer takeover makes the token stale so cleanup stays silent.
    /// Non-cloneable with the token: clones never inherit gestures.
    activity: OwnedActivity,
}

/// Interaction state for resolving the cursor of an explicit scrollbar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScrollbarCursorState {
    pub hovered: bool,
    pub dragged: bool,
    pub disabled: bool,
}

#[derive(Clone)]
pub(crate) enum ScrollbarCursor {
    Fixed(MouseCursor),
    Resolved(Rc<dyn Fn(ScrollbarCursorState) -> Option<MouseCursor>>),
}

impl fmt::Debug for ScrollbarCursor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Fixed(cursor) => f.debug_tuple("Fixed").field(cursor).finish(),
            Self::Resolved(_) => f.write_str("Resolved(..)"),
        }
    }
}

impl PartialEq for ScrollbarCursor {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Fixed(a), Self::Fixed(b)) => a == b,
            (Self::Resolved(a), Self::Resolved(b)) => Rc::ptr_eq(a, b),
            _ => false,
        }
    }
}

impl ScrollbarCursor {
    pub(crate) fn resolve(&self, state: ScrollbarCursorState) -> Option<MouseCursor> {
        match self {
            Self::Fixed(cursor) => Some(*cursor),
            Self::Resolved(resolve) => resolve(state),
        }
        .filter(|cursor| *cursor != MouseCursor::Defer)
    }
}

#[doc(hidden)]
#[derive(Clone)]
pub struct ScrollbarThumbShape(pub(crate) Rc<dyn ShapeBorder>);

impl PartialEq for ScrollbarThumbShape {
    fn eq(&self, other: &Self) -> bool {
        self.0.as_ref() == other.0.as_ref()
    }
}

impl fmt::Debug for ScrollbarThumbShape {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ScrollbarThumbShape")
            .finish_non_exhaustive()
    }
}

#[derive(Clone)]
pub(crate) struct ScrollbarPredicate(Rc<dyn Fn(ScrollNotification) -> bool>);

impl fmt::Debug for ScrollbarPredicate {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ScrollbarPredicate")
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum ScrollbarControllerSource {
    #[default]
    Explicit,
    Primary,
    MissingPrimary,
}

#[derive(Default, Debug)]
struct ScrollbarNotificationState {
    metrics: Cell<Option<ScrollMetrics>>,
    unbacked_motion: Cell<bool>,
}

#[doc(hidden)]
#[derive(Clone, Debug)]
pub struct ScrollbarNotificationSnapshot {
    state: Rc<ScrollbarNotificationState>,
    paint_from_notifications: bool,
    source: ScrollbarControllerSource,
}

impl PartialEq for ScrollbarNotificationSnapshot {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.state, &other.state)
    }
}

impl ScrollbarNotificationSnapshot {
    pub(crate) fn new(paint_from_notifications: bool, source: ScrollbarControllerSource) -> Self {
        Self {
            state: Rc::default(),
            paint_from_notifications,
            source,
        }
    }

    // Only the debug-build check of unbacked scrollbar motion reads these.
    #[cfg(debug_assertions)]
    pub(crate) fn uses_default_predicate(&self) -> bool {
        !self.paint_from_notifications
    }

    fn mark_unbacked_motion(
        &self,
        controller: &ScrollController,
        kind: ScrollNotificationType,
        metrics: ScrollMetrics,
    ) {
        if cfg!(debug_assertions)
            && self.source != ScrollbarControllerSource::MissingPrimary
            && matches!(
                kind,
                ScrollNotificationType::Update | ScrollNotificationType::Overscroll
            )
            && metrics.max_scroll_extent > metrics.min_scroll_extent
            && !controller.has_scrollbar_position()
        {
            self.state.unbacked_motion.set(true);
        }
    }

    #[cfg(debug_assertions)]
    pub(crate) fn accept_default(
        &self,
        controller: &ScrollController,
        notification: ScrollNotification,
    ) {
        if notification.depth == 0 {
            self.mark_unbacked_motion(controller, notification.kind, notification.metrics);
        }
    }

    pub(crate) fn accept(
        &self,
        controller: &ScrollController,
        predicate: &ScrollbarPredicate,
        mut notification: ScrollNotification,
    ) {
        let kind = notification.kind;
        if kind == ScrollNotificationType::Metrics {
            // Flutter sends ScrollMetricsNotification.asScrollUpdate to
            // the same predicate as ordinary scroll notifications.
            notification.kind = ScrollNotificationType::Update;
        }
        if (predicate.0)(notification)
            && matches!(
                kind,
                ScrollNotificationType::Metrics
                    | ScrollNotificationType::Update
                    | ScrollNotificationType::Overscroll
            )
            && (!controller.has_scrollbar_position()
                || controller.metrics().axis == notification.metrics.axis)
        {
            self.mark_unbacked_motion(controller, kind, notification.metrics);
            self.state.metrics.set(Some(notification.metrics));
        }
    }

    fn current(&self) -> Option<ScrollMetrics> {
        self.state.metrics.get()
    }
}

/// A stateful raw scrollbar overlay attached to an existing scroll controller.
///
/// Pointer methods use viewport coordinates and preserve Flutter's thumb
/// mapping: the pointer's grab point stays under the pointer and logical
/// offset is reversed when the controller's physical axis direction is
/// reversed.
///
/// Dropping a mid-drag scrollbar needs no manual cleanup: the drag
/// state's activity token aborts silently when still current.
///
/// Cloneable configuration, never cloneable ownership: clones share the
/// controller and style but start idle — an in-flight gesture is not
/// inherited and cannot be cancelled through a copy.
#[derive(Debug)]
pub struct RawScrollbar {
    controller: ScrollController,
    cursor: Option<ScrollbarCursor>,
    notification_predicate: Option<ScrollbarPredicate>,
    notification_snapshot: Option<ScrollbarNotificationSnapshot>,
    shape: Option<ScrollbarThumbShape>,
    style: RawScrollbarStyle,
    text_direction: TextDirection,
    target_platform: TargetPlatform,
    drag: Option<ThumbDrag>,
    fade: ScrollbarFade,
    /// `_hoverIsActive`.
    hover_active: bool,
    /// The offset the last [`Self::tick`] saw, to notice scrolling.
    last_offset: Option<f32>,
    /// Whether the controller had an activity at the last tick.
    was_active: bool,
}

impl Clone for RawScrollbar {
    fn clone(&self) -> Self {
        let mut fade = ScrollbarFade::default();
        fade.set_durations(self.style.fade_duration, self.style.time_to_fade);
        Self {
            controller: self.controller.clone(),
            cursor: self.cursor.clone(),
            notification_predicate: self.notification_predicate.clone(),
            notification_snapshot: None,
            shape: self.shape.clone(),
            style: self.style,
            text_direction: self.text_direction,
            target_platform: self.target_platform,
            drag: None,
            fade,
            hover_active: false,
            last_offset: None,
            was_active: false,
        }
    }
}

impl RawScrollbar {
    /// Creates a raw overlay for `controller` using the default style.
    #[must_use]
    pub fn new(controller: ScrollController) -> Self {
        Self {
            controller,
            cursor: None,
            notification_predicate: None,
            notification_snapshot: None,
            shape: None,
            style: RawScrollbarStyle::default(),
            text_direction: TextDirection::Ltr,
            target_platform: TargetPlatform::current(),
            drag: None,
            fade: ScrollbarFade::default(),
            hover_active: false,
            last_offset: None,
            was_active: false,
        }
    }

    /// Chooses which descendant scroll notifications can update this bar.
    /// The callback sees viewport depth, including metrics changes treated
    /// as scroll updates. An explicitly attached controller still owns the
    /// axis and handles the resulting thumb and track input.
    #[must_use]
    pub fn notification_predicate(
        mut self,
        predicate: impl Fn(ScrollNotification) -> bool + 'static,
    ) -> Self {
        self.notification_predicate = Some(ScrollbarPredicate(Rc::new(predicate)));
        self
    }

    pub(crate) fn notification_predicate_callback(&self) -> Option<ScrollbarPredicate> {
        self.notification_predicate.clone()
    }

    pub(crate) fn set_notification_snapshot(
        &mut self,
        snapshot: Option<ScrollbarNotificationSnapshot>,
    ) {
        if let (Some(previous), Some(next)) = (&self.notification_snapshot, &snapshot)
            && previous != next
            && next.current().is_none()
        {
            next.state.metrics.set(previous.current());
        }
        self.notification_snapshot = snapshot;
    }

    fn painter_metrics(&self) -> Option<ScrollMetrics> {
        match &self.notification_snapshot {
            Some(snapshot) if snapshot.paint_from_notifications => snapshot.current(),
            _ => Some(self.controller.metrics()),
        }
    }

    #[cfg(debug_assertions)]
    pub(crate) fn take_unbacked_motion(&self) -> bool {
        self.notification_snapshot
            .as_ref()
            .is_some_and(|snapshot| snapshot.state.unbacked_motion.take())
    }

    #[cfg(debug_assertions)]
    pub(crate) fn controller_source(&self) -> ScrollbarControllerSource {
        self.notification_snapshot
            .as_ref()
            .map_or(ScrollbarControllerSource::Explicit, |snapshot| {
                snapshot.source
            })
    }

    /// Overrides the mouse cursor over this bar or during its thumb drag.
    #[must_use]
    pub fn mouse_cursor(mut self, cursor: MouseCursor) -> Self {
        self.cursor = Some(ScrollbarCursor::Fixed(cursor));
        self
    }

    /// Resolves an optional cursor from current scrollbar interaction.
    /// Returning None or Defer leaves ordinary pointer cursor routing intact.
    #[must_use]
    pub fn mouse_cursor_with_states(
        mut self,
        resolve: impl Fn(ScrollbarCursorState) -> Option<MouseCursor> + 'static,
    ) -> Self {
        self.cursor = Some(ScrollbarCursor::Resolved(Rc::new(resolve)));
        self
    }

    pub(crate) fn cursor_resolver(&self) -> Option<ScrollbarCursor> {
        self.cursor.clone()
    }

    pub(crate) fn captures_cursor(&self, size: Size) -> bool {
        self.drag.is_some() && self.cursor_enabled(size)
    }

    pub(crate) fn cursor_enabled(&self, size: Size) -> bool {
        self.style.interactive && self.scrollable_geometry(size).is_some()
    }

    /// Overrides the inherited inset. Directional edges follow reading order.
    #[must_use]
    pub fn padding(mut self, padding: impl Into<EdgeInsetsGeometry>) -> Self {
        self.style.padding = Some(padding.into());
        self
    }

    /// Configures the thumb minimum and uses it during overscroll as well.
    #[must_use]
    pub fn min_thumb_length(self, minimum: f32) -> Self {
        self.min_lengths(minimum, None)
    }

    /// Sets both Flutter minimum length inputs atomically. When no overscroll
    /// minimum is supplied, it inherits the configured normal minimum.
    #[must_use]
    pub fn min_lengths(mut self, minimum: f32, overscroll_minimum: Option<f32>) -> Self {
        let floor = overscroll_minimum.unwrap_or(minimum);
        debug_assert!(
            minimum >= 0.0,
            "the thumb minimum length cannot be negative"
        );
        debug_assert!(
            floor >= 0.0 && floor <= minimum,
            "the overscroll minimum must be nonnegative and no greater than the thumb minimum",
        );
        self.style.min_thumb_extent = minimum;
        self.style.min_overscroll_thumb_extent = floor;
        self
    }

    /// Keeps the thumb visible at rest. An explicitly hidden thumb cannot
    /// be combined with an explicitly visible track.
    #[must_use]
    pub fn thumb_visibility(mut self, visible: bool) -> Self {
        self.style.thumb_visibility = Some(visible);
        self.style.assert_valid_visibility();
        self
    }

    /// Shows the track and its inner edge when the thumb is always visible.
    #[must_use]
    pub fn track_visibility(mut self, visible: bool) -> Self {
        self.style.track_visibility = Some(visible);
        self.style.assert_valid_visibility();
        self
    }

    /// Overrides the opted-in track fill, including fully transparent ink.
    #[must_use]
    pub fn track_color(mut self, color: Color) -> Self {
        self.style.track_fill_color = Some(color);
        self
    }

    /// Overrides the opted-in inner track edge.
    #[must_use]
    pub fn track_border_color(mut self, color: Color) -> Self {
        self.style.track_border_color = Some(color);
        self
    }

    /// Sets the rounded corners of the track.
    #[must_use]
    pub fn track_radius(mut self, radius: Radius) -> Self {
        self.style.track_radius = Some(radius);
        self
    }

    /// Sets the rounded corners of the thumb.
    #[must_use]
    pub fn radius(mut self, radius: Radius) -> Self {
        debug_assert!(
            self.shape.is_none(),
            "a scrollbar thumb cannot have both a shape and radius",
        );
        self.style.radius = Some(radius);
        self
    }

    /// Sets the thumb outline and optionally paints the shape's own border.
    /// This is mutually exclusive with a separately configured thumb radius.
    #[must_use]
    pub fn shape(mut self, shape: impl ShapeBorder + 'static) -> Self {
        debug_assert!(
            self.style.radius.is_none(),
            "a scrollbar thumb cannot have both a shape and radius",
        );
        self.shape = Some(ScrollbarThumbShape(Rc::new(shape)));
        self
    }

    pub(crate) fn thumb_shape(&self) -> Option<ScrollbarThumbShape> {
        self.shape.clone()
    }

    pub(crate) fn track_paint_colors(&self) -> (Color, Color) {
        match self.style.track_visibility {
            Some(true) if self.show_scrollbar() => (
                self.style.track_fill_color.unwrap_or_else(|| {
                    if self.style.track_color.alpha == 0 {
                        Color::rgba(0, 0, 0, 8)
                    } else {
                        self.style.track_color
                    }
                }),
                self.style
                    .track_border_color
                    .unwrap_or(Color::rgba(0, 0, 0, 26)),
            ),
            None => (self.style.track_color, Color::TRANSPARENT),
            _ => (Color::TRANSPARENT, Color::TRANSPARENT),
        }
    }

    /// Inner edge of the physical track, centered on the boundary.
    pub(crate) fn track_inner_edge(&self, track: Rect) -> (Offset, Offset) {
        let axis = self.controller.metrics().axis_direction.axis();
        let (orientation, _) = self.style.orientation.resolve(axis, self.text_direction);
        track_inner_edge(orientation, track)
    }

    /// `RawScrollbar.thumbVisibility ?? false`.
    fn show_scrollbar(&self) -> bool {
        self.style.thumb_visibility.unwrap_or(false)
    }

    /// The thumb's current opacity (`fadeoutOpacityAnimation.value`).
    #[must_use]
    pub fn opacity(&self) -> f32 {
        self.fade.opacity()
    }

    /// Advances the fade to `now` and reports whether it needs another frame.
    ///
    /// Scrolling since the previous tick reveals the scrollbar and holds it
    /// (Flutter's `ScrollUpdateNotification`); when the controller goes idle,
    /// or the thumb drag or hover ends, the fade-out timer starts.
    pub fn tick(&mut self, now: Instant) -> bool {
        let metrics = self.painter_metrics();
        self.record_scroll_activity_for_fade(metrics.map(|metrics| metrics.pixels));
        // A centered sliver viewport can have a zero maximum and a negative
        // minimum. Its scrollbar is governed by the span, not the sign.
        let scrollable =
            metrics.is_some_and(|metrics| metrics.max_scroll_extent > metrics.min_scroll_extent);
        let show = self.show_scrollbar();
        self.fade.advance(now, show, scrollable)
    }

    pub(crate) fn fade_frame_demand(&self) -> (bool, Option<Instant>) {
        self.fade.frame_demand()
    }

    fn record_scroll_activity_for_fade(&mut self, offset: Option<f32>) {
        let active = self.controller.current_activity_id().is_some();
        let scrolled = self
            .last_offset
            .zip(offset)
            .is_some_and(|(last, now)| last != now);
        self.last_offset = offset;
        if scrolled {
            self.fade.queue(ScrollbarFadeCommand::Forward);
            self.fade.queue(ScrollbarFadeCommand::CancelTimer);
        }
        if (scrolled || self.was_active) && !active && self.drag.is_none() {
            // ScrollEndNotification.
            self.fade.queue(ScrollbarFadeCommand::StartTimer);
        }
        self.was_active = active;
    }

    /// `RawScrollbarState.handleHover`: a mouse over the (padded) scrollbar
    /// brings it into view and holds it; leaving restarts the fade-out timer.
    pub fn pointer_hover(&mut self, viewport_size: Size, point: Offset, kind: PointerDeviceKind) {
        if self.over_scrollbar(viewport_size, point, kind, true) {
            self.hold_hover();
        } else if self.hover_active {
            self.pointer_exit();
        }
    }

    pub(crate) fn hold_hover(&mut self) {
        // A content drag can end before this hover but in the same frame.
        // Observe that completed scroll activity before cancelling its timer,
        // so the next tick cannot re-arm it out of event order.
        self.record_scroll_activity_for_fade(self.painter_metrics().map(|metrics| metrics.pixels));
        self.hover_active = true;
        self.fade.queue(ScrollbarFadeCommand::Forward);
        self.fade.queue(ScrollbarFadeCommand::CancelTimer);
    }

    /// `RawScrollbarState.handleHoverExit`.
    pub fn pointer_exit(&mut self) {
        self.record_scroll_activity_for_fade(self.painter_metrics().map(|metrics| metrics.pixels));
        self.hover_active = false;
        self.fade.queue(ScrollbarFadeCommand::StartTimer);
    }

    /// `ScrollbarPainter.hitTestInteractive`: the track, padded to the minimum
    /// interactive size around the thumb for touch and hover. A transparent
    /// scrollbar can only be hit by a mouse hovering it, which brings it in.
    pub(crate) fn over_scrollbar(
        &self,
        viewport_size: Size,
        point: Offset,
        kind: PointerDeviceKind,
        for_hover: bool,
    ) -> bool {
        if !self.style.normalized().interactive {
            return false;
        }
        let Some(geometry) = self.scrollable_geometry(viewport_size) else {
            return false;
        };
        let padded = padded_interactive_rect(geometry.track, geometry.thumb);
        if self.fade.opacity() == 0.0 {
            return for_hover
                && kind == PointerDeviceKind::Mouse
                && scrollbar_rect_contains(padded, point);
        }
        match kind {
            PointerDeviceKind::Touch | PointerDeviceKind::Trackpad => {
                scrollbar_rect_contains(padded, point)
            }
            _ => scrollbar_rect_contains(geometry.track, point),
        }
    }

    /// Closes the live drag's bracket, if any. Only the still-current
    /// token emits `End`: track clicks, stray releases, and takeovers
    /// stay silent. Shared with release, cancellation, and style drops.
    fn end_drag_activity(&mut self) {
        if let Some(drag) = self.drag.take() {
            let position = self.controller.metrics();
            let was_overscrolled = drag.activity.is_current()
                && (position.pixels < position.min_scroll_extent
                    || position.pixels > position.max_scroll_extent);
            drag.activity.finish();
            if was_overscrolled {
                self.controller
                    .request_ballistic(0., self.controller.attached_physics());
            }
            // handleThumbPressEnd: the fade-out timer restarts.
            self.fade.queue(ScrollbarFadeCommand::StartTimer);
        }
    }

    /// Returns the attached controller.
    #[must_use]
    pub fn controller(&self) -> ScrollController {
        self.controller.clone()
    }

    /// Returns the current style.
    #[must_use]
    pub fn style(&self) -> RawScrollbarStyle {
        self.style
    }

    /// Replaces the style, closing a live drag's bracket first: only the
    /// still-current token emits `End`, so a taken-over bracket stays
    /// silent here.
    pub fn set_style(&mut self, style: RawScrollbarStyle) {
        style.assert_valid_visibility();
        debug_assert!(
            style.radius.is_none() || self.shape.is_none(),
            "a scrollbar thumb cannot have both a shape and radius",
        );
        self.end_drag_activity();
        self.style = style.normalized();
        self.fade
            .set_durations(self.style.fade_duration, self.style.time_to_fade);
    }

    pub(crate) fn set_text_direction(&mut self, direction: TextDirection) {
        self.text_direction = direction;
    }

    pub(crate) fn set_target_platform(&mut self, platform: TargetPlatform) {
        self.target_platform = platform;
    }

    fn resolved_axis(&self) -> Axis {
        self.style
            .orientation
            .resolve(
                self.controller.metrics().axis_direction.axis(),
                self.text_direction,
            )
            .1
    }

    /// Computes track and thumb rectangles for `viewport_size`. The
    /// geometry is `visible` while the content scrolls and the fade has not
    /// hidden the scrollbar.
    #[must_use]
    pub fn geometry(&self, viewport_size: Size) -> RawScrollbarGeometry {
        let mut geometry = self.layout_geometry(viewport_size);
        let opacity = self.fade.opacity();
        geometry.opacity = opacity;
        geometry.visible = geometry.visible && opacity > 0.0;
        geometry
    }

    /// The geometry when the content can scroll, regardless of the fade.
    fn scrollable_geometry(&self, viewport_size: Size) -> Option<RawScrollbarGeometry> {
        let geometry = self.layout_geometry(viewport_size);
        geometry.visible.then_some(geometry)
    }

    /// Track and thumb for the current scroll metrics; `visible` here only
    /// says the content is scrollable.
    fn layout_geometry(&self, viewport_size: Size) -> RawScrollbarGeometry {
        let style = self.style.normalized();
        let Some(metrics) = self.painter_metrics() else {
            return RawScrollbarGeometry {
                visible: false,
                opacity: 0.,
                track: Rect::from_origin_size(Offset::ZERO, Size::ZERO),
                thumb: Rect::from_origin_size(Offset::ZERO, Size::ZERO),
                min_scroll_extent: 0.,
                max_scroll_extent: 0.,
                thumb_travel: 0.,
                content_extent: 0.,
                viewport_extent: 0.,
            };
        };
        let content_extent = if self
            .notification_snapshot
            .as_ref()
            .is_some_and(|snapshot| snapshot.paint_from_notifications)
        {
            metrics.extent_total().max(0.)
        } else {
            self.controller.content_extent().max(0.)
        };
        scrollbar_geometry(
            metrics,
            content_extent,
            style,
            self.text_direction,
            viewport_size,
        )
    }

    /// Starts a mouse thumb drag or performs a one-shot page step.
    /// Mounted taps instead defer their page step until pointer release.
    pub fn pointer_down(&mut self, viewport_size: Size, point: Offset) -> bool {
        match self.press_part(viewport_size, point, PointerDeviceKind::Mouse) {
            Some(RawScrollbarPart::Thumb) => {
                self.begin_thumb_drag(viewport_size, point);
                true
            }
            Some(RawScrollbarPart::Track) => {
                self.page_track(viewport_size, point);
                true
            }
            None => false,
        }
    }

    pub(crate) fn press_part(
        &self,
        viewport_size: Size,
        point: Offset,
        kind: PointerDeviceKind,
    ) -> Option<RawScrollbarPart> {
        let geometry = self.geometry(viewport_size);
        if !self.style.interactive || !geometry.visible {
            return None;
        }
        let (thumb, track) = match kind {
            PointerDeviceKind::Touch | PointerDeviceKind::Trackpad => (
                padded_interactive_rect(geometry.thumb, geometry.thumb),
                padded_interactive_rect(geometry.track, geometry.thumb),
            ),
            _ => (geometry.thumb, geometry.track),
        };
        if scrollbar_rect_contains(thumb, point) {
            Some(RawScrollbarPart::Thumb)
        } else if scrollbar_rect_contains(track, point) {
            Some(RawScrollbarPart::Track)
        } else {
            None
        }
    }

    pub(crate) fn begin_thumb_drag(&mut self, viewport_size: Size, point: Offset) {
        let geometry = self.geometry(viewport_size);
        let start_pointer = self.resolved_axis().main_extent_of(point);
        let range = f64::from(geometry.scroll_range());
        let metrics = self.controller.metrics();
        self.drag = Some(ThumbDrag {
            motion: ThumbDragMotion::new(
                start_pointer,
                metrics
                    .pixels
                    .clamp(geometry.min_scroll_extent, geometry.max_scroll_extent),
                range,
                geometry.thumb_travel,
            ),
            velocity_tracker: None,
            activity: self
                .controller
                .start_owned_activity(ActivityOrigin::Scrollbar),
        });
        // An owned thumb press holds the scrollbar in view until it ends.
        self.fade.queue(ScrollbarFadeCommand::CancelTimer);
        self.fade.queue(ScrollbarFadeCommand::Forward);
    }

    pub(crate) fn begin_thumb_drag_at(&mut self, viewport_size: Size, point: Offset, now: Instant) {
        self.begin_thumb_drag(viewport_size, point);
        if self.allows_thumb_fling()
            && let Some(drag) = &mut self.drag
        {
            let mut tracker = VelocityTracker::default();
            let _ = tracker.try_add_position(now, point);
            drag.velocity_tracker = Some(tracker);
        }
    }

    fn allows_thumb_fling(&self) -> bool {
        matches!(
            self.target_platform,
            TargetPlatform::Android | TargetPlatform::Ios
        )
    }

    fn track_page_direction(&self, viewport_size: Size, point: Offset) -> Option<f32> {
        let geometry = self.geometry(viewport_size);
        let axis = self.resolved_axis();
        let along = axis.main_extent_of(point);
        let start = axis.main_extent_of(geometry.thumb.origin);
        let direction = if along < start {
            -1.0
        } else if along >= start + axis.main_extent(geometry.thumb.size) {
            1.0
        } else {
            return None;
        };
        let reversed = self.controller.metrics().axis_direction.is_reversed();
        Some(if reversed { -direction } else { direction })
    }

    fn page_track(&self, viewport_size: Size, point: Offset) {
        let metrics = self.controller.metrics();
        if self
            .controller
            .attached_physics()
            .should_accept_user_offset(
                metrics.pixels,
                metrics.min_scroll_extent,
                metrics.max_scroll_extent,
            )
            && let Some(direction) = self.track_page_direction(viewport_size, point)
        {
            self.controller
                .scroll_by(direction * self.geometry(viewport_size).viewport_extent);
        }
    }

    pub(crate) fn animate_track_page(&self, viewport_size: Size, point: Offset) -> bool {
        let Some(direction) = self.track_page_direction(viewport_size, point) else {
            return false;
        };
        animate_scrollbar_track_page(&self.controller, direction)
    }

    /// Updates a thumb drag and returns whether it moved the controller.
    pub fn pointer_move(&mut self, viewport_size: Size, point: Offset) -> bool {
        let Some(drag) = &self.drag else {
            return false;
        };
        let geometry = self.geometry(viewport_size);
        if !drag.activity.is_current()
            || geometry.thumb_travel <= 0.0
            || geometry.scroll_range() <= 0.0
        {
            return false;
        }
        let point_main = self.resolved_axis().main_extent_of(point);
        let metrics = self.controller.metrics();
        let physics = self.controller.attached_physics();
        if !physics.should_accept_user_offset(
            metrics.pixels,
            metrics.min_scroll_extent,
            metrics.max_scroll_extent,
        ) {
            return false;
        }
        let previous = metrics.pixels;
        let Some(mut target) = drag.motion.target(
            point_main,
            metrics.axis_direction.is_reversed(),
            f64::from(geometry.scroll_range()),
            geometry.thumb_travel,
            previous,
        ) else {
            return false;
        };
        let allows_overscroll = matches!(
            self.target_platform,
            TargetPlatform::Android | TargetPlatform::Ios
        ) && matches!(physics.boundary, BoundaryPhysics::Bouncing { .. });
        if !allows_overscroll {
            target = target.clamp(geometry.min_scroll_extent, geometry.max_scroll_extent);
        }
        if target != previous {
            self.drag
                .as_mut()
                .expect("live thumb drag")
                .motion
                .last_pointer = point_main;
        }
        // Keep the press-time activity in control. A jump to an out-of-range
        // value would start the spring before the user's thumb was released.
        self.controller
            .apply_physics(physics, target - previous)
            .position
            != previous
    }

    pub(crate) fn move_thumb_at(
        &mut self,
        viewport_size: Size,
        point: Offset,
        now: Instant,
    ) -> bool {
        if let Some(tracker) = self
            .drag
            .as_mut()
            .and_then(|drag| drag.velocity_tracker.as_mut())
        {
            let _ = tracker.try_add_position(now, point);
        }
        self.pointer_move(viewport_size, point)
    }

    /// Carries the same user activity into the viewport's ballistic driver.
    /// Touch velocity is expressed along the physical thumb axis and is not
    /// multiplied by the track-to-content ratio used for drag displacement.
    pub(crate) fn release_thumb_at(
        &mut self,
        now: Instant,
        cancelled: bool,
    ) -> Option<(OwnedActivity, FlingSimulation)> {
        let drag = self.drag.take()?;
        self.fade.queue(ScrollbarFadeCommand::StartTimer);
        if !drag.activity.is_current() {
            return None;
        }
        let physics = self.controller.attached_physics();
        let metrics = self.controller.metrics();
        let mut velocity = 0.;
        if !cancelled
            && self.allows_thumb_fling()
            && physics.should_accept_user_offset(
                metrics.pixels,
                metrics.min_scroll_extent,
                metrics.max_scroll_extent,
            )
            && let Some(velocity_tracker) = drag.velocity_tracker
            && let Ok(estimate) = velocity_tracker.try_velocity_at(now)
        {
            velocity = self
                .resolved_axis()
                .main_extent_of(estimate.pixels_per_second);
            if metrics.axis_direction.is_reversed() {
                velocity = -velocity;
            }
        }
        let simulation = (velocity != 0. || metrics.out_of_range())
            .then(|| physics.release_for_metrics(metrics, velocity))
            .flatten();
        if let Some(simulation) = simulation {
            drag.activity.release_drag_contact();
            Some((drag.activity, simulation))
        } else {
            drag.activity.finish();
            None
        }
    }

    /// Ends the active thumb drag, closing its activity with `End`. A
    /// release with no live drag — track clicks, stray releases — emits
    /// nothing.
    pub fn pointer_up(&mut self) {
        self.end_drag_activity();
    }

    /// Cancels the active thumb drag. Cancellation ends the genuine user
    /// interaction, so it closes the bracket exactly like a release.
    pub fn pointer_cancel(&mut self) {
        self.end_drag_activity();
    }

    /// Returns whether a thumb drag is active.
    #[must_use]
    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    pub(crate) fn has_current_thumb_drag(&self) -> bool {
        self.drag
            .as_ref()
            .is_some_and(|drag| drag.activity.is_current())
    }

    /// Maps a track coordinate directly into a logical offset.
    ///
    /// One-shot programmatic move like a track click: unbracketed by
    /// design, composable inside an activity the caller owns.
    pub fn scroll_to_thumb_position(&self, viewport_size: Size, main_position: f32) -> bool {
        let geometry = self.geometry(viewport_size);
        if !geometry.visible || geometry.thumb_travel <= 0.0 {
            return false;
        }
        let axis = self.resolved_axis();
        let track_start = axis.main_extent_of(geometry.track.origin) + self.style.main_axis_margin;
        let mut distance =
            (main_position - track_start - axis.main_extent_of(geometry.thumb.size) / 2.0)
                .clamp(0.0, geometry.thumb_travel);
        if self.controller.metrics().axis_direction.is_reversed() {
            distance = geometry.thumb_travel - distance;
        }
        self.controller
            .jump_to(geometry.offset_at_track_distance(distance))
    }

    /// Returns whether the given pointer is over the interactive thumb.
    #[must_use]
    pub fn hit_test(&self, viewport_size: Size, point: Offset) -> bool {
        self.geometry(viewport_size).thumb_contains(point)
    }
}

trait AxisGeometryExt {
    fn main_extent_of(self, value: impl MainExtentValue) -> f32;
}

trait MainExtentValue {
    fn main_extent(self, axis: Axis) -> f32;
}

impl MainExtentValue for Offset {
    fn main_extent(self, axis: Axis) -> f32 {
        match axis {
            Axis::Horizontal => self.x,
            Axis::Vertical => self.y,
        }
    }
}

impl MainExtentValue for Size {
    fn main_extent(self, axis: Axis) -> f32 {
        axis.main_extent(self)
    }
}

impl AxisGeometryExt for Axis {
    fn main_extent_of(self, value: impl MainExtentValue) -> f32 {
        value.main_extent(self)
    }
}

/// `ScrollbarPainter.hitTestInteractive`'s padded rectangle: the track
/// expanded to include a `_kMinInteractiveSize` square around the thumb.
/// Flutter Rect.contains does not include the right or bottom boundary.
/// At the trailing thumb edge only the surrounding track can own the tap.
pub(crate) fn scrollbar_rect_contains(rect: Rect, point: Offset) -> bool {
    point.x >= rect.origin.x
        && point.x < rect.origin.x + rect.size.width
        && point.y >= rect.origin.y
        && point.y < rect.origin.y + rect.size.height
}

pub(crate) fn animate_scrollbar_track_page(controller: &ScrollController, direction: f32) -> bool {
    let metrics = controller.metrics();
    if !controller.attached_physics().should_accept_user_offset(
        metrics.pixels,
        metrics.min_scroll_extent,
        metrics.max_scroll_extent,
    ) {
        return false;
    }
    // Flutter ScrollAction pages by 80% of the viewport. RawScrollbar
    // uses ScrollPosition.moveTo, clamping the 100 ms ease-in-out target.
    let target = (metrics.pixels + direction * 0.8 * metrics.viewport_dimension)
        .clamp(metrics.min_scroll_extent, metrics.max_scroll_extent);
    target != metrics.pixels
        && controller.animate_to(target, Duration::from_millis(100), Curve::EaseInOut)
}

fn padded_interactive_rect(track: Rect, thumb: Rect) -> Rect {
    let center = Offset::new(
        thumb.origin.x + thumb.size.width / 2.0,
        thumb.origin.y + thumb.size.height / 2.0,
    );
    let half = MIN_INTERACTIVE_SIZE / 2.0;
    let left = track.origin.x.min(center.x - half);
    let top = track.origin.y.min(center.y - half);
    let right = (track.origin.x + track.size.width).max(center.x + half);
    let bottom = (track.origin.y + track.size.height).max(center.y + half);
    Rect::from_origin_size(
        Offset::new(left, top),
        Size::new(right - left, bottom - top),
    )
}

fn finite_positive(value: f32, fallback: f32) -> f32 {
    if value.is_finite() && value > 0.0 {
        value
    } else {
        fallback
    }
}

pub(super) fn track_inner_edge(
    orientation: RawScrollbarOrientation,
    track: Rect,
) -> (Offset, Offset) {
    let (x, y) = (track.origin.x, track.origin.y);
    let (right, bottom) = (x + track.size.width, y + track.size.height);
    match orientation {
        RawScrollbarOrientation::Left => (Offset::new(right, y), Offset::new(right, bottom)),
        RawScrollbarOrientation::Right => (track.origin, Offset::new(x, bottom)),
        RawScrollbarOrientation::Top => (Offset::new(x, bottom), Offset::new(right, bottom)),
        RawScrollbarOrientation::Bottom => (track.origin, Offset::new(right, y)),
        RawScrollbarOrientation::Auto => unreachable!("orientation already resolved"),
    }
}

pub(crate) fn scrollbar_geometry(
    metrics: ScrollMetrics,
    content_extent: f32,
    style: RawScrollbarStyle,
    text_direction: TextDirection,
    viewport_size: Size,
) -> RawScrollbarGeometry {
    let (orientation, axis) = style
        .orientation
        .resolve(metrics.axis_direction.axis(), text_direction);
    let viewport_extent = metrics.viewport_dimension.max(0.);
    let min_scroll_extent = metrics.min_scroll_extent;
    let max_scroll_extent = metrics.max_scroll_extent;
    let scroll_range = max_scroll_extent - min_scroll_extent;
    let cross_extent = axis.cross_extent(viewport_size);
    let padding = style
        .padding
        .map_or(EdgeInsets::ZERO, |padding| padding.resolve(text_direction));
    let (track_start, main_padding) = if axis.is_horizontal() {
        (padding.left, padding.horizontal())
    } else {
        (padding.top, padding.vertical())
    };
    let track_extent = (viewport_extent - main_padding).max(0.);
    let travel_extent = (track_extent - style.main_axis_margin * 2.).max(0.);
    let track_cross = style.thickness + style.cross_axis_margin * 2.;
    let cross_start = match orientation {
        RawScrollbarOrientation::Left => padding.left + style.cross_axis_margin,
        RawScrollbarOrientation::Top => padding.top + style.cross_axis_margin,
        RawScrollbarOrientation::Bottom => {
            cross_extent - padding.bottom - style.cross_axis_margin - style.thickness
        }
        RawScrollbarOrientation::Auto | RawScrollbarOrientation::Right => {
            cross_extent - padding.right - style.cross_axis_margin - style.thickness
        }
    };
    // Padding offsets the track and the thumb; the main-axis margin
    // additionally insets the thumb without shortening track paint.
    let track_origin = axis.offset(track_start, cross_start - style.cross_axis_margin);
    let track = Rect::from_origin_size(track_origin, axis.size(track_extent, track_cross));

    if cross_extent <= 0.0
        || !metrics.min_scroll_extent.is_finite()
        || !metrics.max_scroll_extent.is_finite()
        || content_extent <= viewport_extent
        || viewport_extent <= 0.0
        || track_extent <= 0.0
        || travel_extent <= 0.0
    {
        return RawScrollbarGeometry {
            visible: false,
            opacity: 0.0,
            track,
            thumb: Rect::from_origin_size(track_origin, Size::ZERO),
            min_scroll_extent,
            max_scroll_extent,
            thumb_travel: 0.0,
            content_extent,
            viewport_extent,
        };
    }

    // Flutter's ScrollbarPainter: the fraction of the viewport that is
    // overscrolled is `1 - extentInside / viewportDimension`, and the
    // thumb minimum shrinks linearly over its first 20%.
    let extent_inside = viewport_extent
        - (metrics.min_scroll_extent - metrics.pixels).clamp(0.0, viewport_extent)
        - (metrics.pixels - metrics.max_scroll_extent).clamp(0.0, viewport_extent);
    let fraction_overscrolled = 1.0 - extent_inside / viewport_extent;
    let fraction =
        ((extent_inside - main_padding) / (content_extent - main_padding)).clamp(0.0, 1.0);
    let min_extent = style.min_thumb_extent.min(travel_extent)
        * (1.0 - fraction_overscrolled.clamp(0.0, 0.2) / 0.2);
    let thumb_main = (travel_extent * fraction)
        .max(style.min_overscroll_thumb_extent.min(travel_extent))
        .max(min_extent);
    let thumb_travel = (travel_extent - thumb_main).max(0.0);
    let offset_fraction = if scroll_range > 0.0 {
        ((f64::from(metrics.pixels) - f64::from(min_scroll_extent))
            / (f64::from(max_scroll_extent) - f64::from(min_scroll_extent)))
        .clamp(0.0, 1.0)
    } else {
        0.0
    };
    let offset_fraction = if metrics.axis_direction.is_reversed() {
        1.0 - offset_fraction
    } else {
        offset_fraction
    };
    let thumb_origin = axis.offset(
        (f64::from(track_start)
            + f64::from(style.main_axis_margin)
            + f64::from(thumb_travel) * offset_fraction) as f32,
        cross_start,
    );
    RawScrollbarGeometry {
        visible: true,
        opacity: 1.0,
        track,
        thumb: Rect::from_origin_size(thumb_origin, axis.size(thumb_main, style.thickness)),
        min_scroll_extent,
        max_scroll_extent,
        thumb_travel,
        content_extent,
        viewport_extent,
    }
}
