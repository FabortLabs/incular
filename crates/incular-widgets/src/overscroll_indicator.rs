//! Flutter's `StretchEffect` (`widgets/stretch_effect.dart`) and its
//! `StretchingOverscrollIndicator` and `GlowingOverscrollIndicator`
//! (`widgets/overscroll_indicator.dart`).

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use incular_animation::{
    AnimationController, AnimationStatus,
    physics::{SpringDescription, SpringSimulation, Tolerance},
};
use incular_config::{Alignment, Axis, AxisDirection, Clip};
use incular_core::time::Instant;
use incular_core::{Color, Offset, Rect, Size, Transform as CoreTransform};
use incular_scroll::{ScrollDragDetails, ScrollNotification, ScrollNotificationType};

use crate::scroll_behavior::OverscrollStyle;
use crate::tree::RetainedState;
use crate::{ClipRect, NotificationDispatcher, NotificationListener, Stack, Transform, Widget};

/// Confirmation raised when a glow or stretch is about to start.
#[derive(Debug)]
pub struct OverscrollIndicatorNotification {
    pub leading: bool,
    paint_offset: Cell<f32>,
    accepted: Cell<bool>,
}

impl OverscrollIndicatorNotification {
    #[must_use]
    pub const fn new(leading: bool) -> Self {
        Self {
            leading,
            paint_offset: Cell::new(0.),
            accepted: Cell::new(true),
        }
    }

    /// How far the glow paints inward from the affected edge.
    #[must_use]
    pub fn paint_offset(&self) -> f32 {
        self.paint_offset.get()
    }

    /// Offsets a glowing indicator; stretching ignores this value.
    pub fn set_paint_offset(&self, offset: f32) {
        self.paint_offset
            .set(if offset.is_finite() { offset } else { 0. });
    }

    #[must_use]
    pub fn accepted(&self) -> bool {
        self.accepted.get()
    }

    /// Vetoes this delivery, independently of stopping notification bubbling.
    pub fn disallow_indicator(&self) {
        self.accepted.set(false);
    }
}

/// Flutter's `StretchEffect`: stretches its child along `axis` by
/// `stretch_strength` (from -1 to 1), anchored at the edge it is pulled
/// from. Native Android and iOS use the nonlinear paint-only filter.
/// Other targets default to Flutter's matrix fallback, which scales by
/// `1 + |strength|` along the axis.
#[derive(Clone)]
pub struct StretchEffect {
    stretch_strength: f32,
    axis: Axis,
    shader_filter: bool,
    child: Widget,
}

pub(crate) const fn default_stretch_shader() -> bool {
    cfg!(any(target_os = "android", target_os = "ios"))
}

impl StretchEffect {
    #[must_use]
    pub fn new(stretch_strength: f32, axis: Axis, child: impl Into<Widget>) -> Self {
        Self {
            stretch_strength: if stretch_strength.is_finite() {
                stretch_strength.clamp(-1., 1.)
            } else {
                0.
            },
            axis,
            shader_filter: default_stretch_shader(),
            child: child.into(),
        }
    }

    /// Selects the wgpu nonlinear filter or Flutter's matrix fallback.
    /// The shader affects paint only, leaving the child's hit area in
    /// its original layout coordinates.
    #[must_use]
    pub fn shader_filter(mut self, enabled: bool) -> Self {
        self.shader_filter = enabled;
        self
    }
}

impl From<StretchEffect> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: StretchEffect) -> Self {
        let strength = value.stretch_strength;
        if value.shader_filter {
            // Keep one retained child and layer through the zero-strength
            // bypass; do not remount content as overscroll starts or ends.
            return Widget::from_kind(crate::tree::WidgetKind::ViewportStretch {
                axis: value.axis,
                strength,
                child: value.child,
            });
        }
        let forward = strength > 0.;
        let scale = 1. + strength.abs();
        // Flutter swaps centerStart/centerEnd in RTL, then resolves the
        // directional alignment. The two reversals cancel: a positive
        // strength always anchors at the physical top or left.
        let (transform, pivot) = match value.axis {
            Axis::Vertical => (
                CoreTransform::scale_non_uniform(1., scale),
                if forward {
                    Alignment::TOP_CENTER
                } else {
                    Alignment::BOTTOM_CENTER
                },
            ),
            Axis::Horizontal => (
                CoreTransform::scale_non_uniform(scale, 1.),
                if forward {
                    Alignment::CENTER_LEFT
                } else {
                    Alignment::CENTER_RIGHT
                },
            ),
        };
        // Keep this wrapper even at identity so scroll contents, position,
        // and gestures stay mounted during the transition.
        let mut effect = Transform::new(transform, value.child).alignment(pivot);
        if strength != 0. {
            effect = effect.filter_quality(incular_rendering::FilterQuality::Medium);
        }
        effect.into()
    }
}

/// Flutter's `StretchingOverscrollIndicator`: overscrolling its scroll view
/// stretches the content (the Material 3 Android behavior).
#[derive(Clone)]
pub struct StretchingOverscrollIndicator {
    axis_direction: AxisDirection,
    clip_behavior: Clip,
    shader_filter: bool,
    notification_predicate: Rc<dyn Fn(&ScrollNotification) -> bool>,
    child: Widget,
}

impl StretchingOverscrollIndicator {
    #[must_use]
    pub fn new(axis_direction: AxisDirection, child: impl Into<Widget>) -> Self {
        Self {
            axis_direction,
            clip_behavior: Clip::HardEdge,
            shader_filter: default_stretch_shader(),
            // `defaultScrollNotificationPredicate`: the nearest scroll view.
            notification_predicate: Rc::new(|notification| notification.depth == 0),
            child: child.into(),
        }
    }

    /// Builds an indicator with Flutter's absent-child layout.
    #[must_use]
    pub fn empty(axis_direction: AxisDirection) -> Self {
        Self::new(axis_direction, crate::SizedBox::shrink())
    }

    /// Defaults to [`Clip::HardEdge`].
    #[must_use]
    pub fn clip_behavior(mut self, clip: Clip) -> Self {
        self.clip_behavior = clip;
        self
    }

    /// Selects the nonlinear paint-only path; see [`StretchEffect::shader_filter`].
    #[must_use]
    pub fn shader_filter(mut self, enabled: bool) -> Self {
        self.shader_filter = enabled;
        self
    }

    #[must_use]
    pub fn notification_predicate(
        mut self,
        predicate: impl Fn(&ScrollNotification) -> bool + 'static,
    ) -> Self {
        self.notification_predicate = Rc::new(predicate);
        self
    }

    fn axis(&self) -> Axis {
        match self.axis_direction {
            AxisDirection::Up | AxisDirection::Down => Axis::Vertical,
            AxisDirection::Left | AxisDirection::Right => Axis::Horizontal,
        }
    }
}

// Flutter's `_StretchController` constants, ported from Android's
// `EdgeEffect.java`.
const EXPONENTIAL_SCALAR: f32 = std::f32::consts::E / 0.33;
const STRETCH_INTENSITY: f32 = 0.016;
const FLING_VELOCITY_FRICTION: f32 = 1. / 6000.;
const ABSORB_IMPACT_VELOCITY_FRICTION: f32 = 1. / 3000.;
const MAX_FLING_VELOCITY: f32 = 0.5;
const MAX_ABSORB_IMPACT_VELOCITY: f32 = 1.25;
const NATURAL_FREQUENCY: f32 = 24.657;
const DAMPING_RATIO: f32 = 0.98;
const TIME_CORRECTION_FACTOR: f32 = 0.8;

/// Flutter's `_StretchController`.
struct StretchState {
    controller: AnimationController,
    animating: Cell<bool>,
    overscroll: Cell<f32>,
    interrupted_overscroll: Cell<f32>,
    total_overscroll: Cell<f32>,
    viewport_dimension: Cell<Option<f32>>,
    listening: Cell<bool>,
    accepted: Cell<bool>,
    revision: RefCell<Rc<Cell<u64>>>,
}

impl RetainedState for StretchState {
    fn rebind_revision(&self, revision: Rc<Cell<u64>>) {
        *self.revision.borrow_mut() = revision;
    }
}

impl StretchState {
    fn new(revision: Rc<Cell<u64>>) -> Self {
        Self {
            controller: AnimationController::unbounded(),
            animating: Cell::new(false),
            overscroll: Cell::new(0.),
            interrupted_overscroll: Cell::new(0.),
            total_overscroll: Cell::new(0.),
            viewport_dimension: Cell::new(None),
            listening: Cell::new(false),
            accepted: Cell::new(true),
            revision: RefCell::new(revision),
        }
    }

    fn set_overscroll(&self, value: f32) {
        let value = value.clamp(-1., 1.);
        if value != self.overscroll.replace(value) {
            let revision = self.revision.borrow().clone();
            revision.set(revision.get().wrapping_add(1));
        }
    }

    fn animate(&self, velocity: f32) {
        let stiffness = NATURAL_FREQUENCY * NATURAL_FREQUENCY;
        let spring = SpringDescription::with_damping_ratio(
            1.,
            stiffness * TIME_CORRECTION_FACTOR * TIME_CORRECTION_FACTOR,
            DAMPING_RATIO,
        );
        self.animating.set(true);
        self.controller.animate_with(SpringSimulation::new(
            spring,
            self.overscroll.get(),
            0.,
            velocity * TIME_CORRECTION_FACTOR,
            Tolerance::DEFAULT,
        ));
    }

    fn absorb_impact(&self, velocity: f32) {
        if velocity == 0. {
            return;
        }
        self.animate(
            (velocity * ABSORB_IMPACT_VELOCITY_FRICTION)
                .clamp(-MAX_ABSORB_IMPACT_VELOCITY, MAX_ABSORB_IMPACT_VELOCITY),
        );
    }

    fn scroll_end(&self, velocity: f32) {
        if velocity == 0. && self.overscroll.get() == 0. {
            return;
        }
        if !self.animating.get() {
            self.animate(
                (-(velocity * FLING_VELOCITY_FRICTION))
                    .clamp(-MAX_FLING_VELOCITY, MAX_FLING_VELOCITY),
            );
        }
    }

    fn pull(&self, normalized: f32) {
        if self.animating.replace(false) {
            self.interrupted_overscroll.set(self.controller.value());
            self.controller.stop();
        }
        let distance = normalized.abs();
        let linear = STRETCH_INTENSITY * distance;
        let exponential = STRETCH_INTENSITY * (1. - (-distance * EXPONENTIAL_SCALAR).exp());
        self.set_overscroll(
            normalized.signum() * (linear + exponential) + self.interrupted_overscroll.get(),
        );
    }

    /// The spring's value while it runs (`_StretchController` listener).
    fn on_animation_value(&self, value: f32) {
        if !self.animating.get() {
            return;
        }
        if self.controller.status() == AnimationStatus::Completed {
            self.animating.set(false);
            self.interrupted_overscroll.set(0.);
            self.set_overscroll(0.);
        } else {
            self.set_overscroll(value);
        }
    }

    /// `_handleScrollNotification` for a notification already filtered to
    /// this indicator's axis and predicate.
    fn handle(&self, notification: &ScrollNotification, dispatcher: &NotificationDispatcher) {
        if notification.kind == ScrollNotificationType::Metrics {
            return;
        }
        match notification.kind {
            ScrollNotificationType::Start => {
                self.accepted.set(true);
                self.total_overscroll.set(0.);
            }
            ScrollNotificationType::Overscroll => {
                self.viewport_dimension
                    .set(Some(notification.metrics.viewport_dimension));
                // In the pinned Flutter implementation the guard compares
                // a runtime Type with an OverscrollNotification instance,
                // so each delivered overscroll sends a fresh confirmation.
                let confirmation =
                    OverscrollIndicatorNotification::new(notification.overscroll < 0.);
                dispatcher.dispatch(&confirmation);
                self.accepted.set(confirmation.accepted());
                if !confirmation.accepted() {
                    return;
                }
                self.total_overscroll
                    .set(self.total_overscroll.get() + notification.overscroll);
                if notification.velocity != 0. {
                    self.absorb_impact(notification.velocity);
                } else if notification.overscroll != 0.
                    && (notification.drag_details.is_some() || notification.drag_position.is_some())
                {
                    let viewport = notification.metrics.viewport_dimension;
                    let distance = if viewport > 0. {
                        self.total_overscroll.get() / viewport
                    } else {
                        0.
                    };
                    self.pull(distance.clamp(-1., 1.));
                }
            }
            ScrollNotificationType::End => {
                self.total_overscroll.set(0.);
                if self.accepted.get() {
                    let mut velocity = match notification.drag_details {
                        Some(ScrollDragDetails::End { velocity, .. }) => {
                            match notification.metrics.axis {
                                Axis::Vertical => velocity.y,
                                Axis::Horizontal => velocity.x,
                            }
                        }
                        _ => 0.,
                    };
                    if matches!(
                        notification.metrics.axis_direction,
                        AxisDirection::Up | AxisDirection::Left
                    ) {
                        velocity = -velocity;
                    }
                    self.scroll_end(velocity);
                }
            }
            ScrollNotificationType::Update => {
                self.total_overscroll.set(0.);
                self.scroll_end(0.);
            }
            _ => {}
        }
    }
}

impl From<StretchingOverscrollIndicator> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: StretchingOverscrollIndicator) -> Self {
        let config = Rc::new(value);
        Widget::retained_builder(
            StretchState::new,
            move |state, context, _| {
                if !state.listening.replace(true) {
                    let weak = Rc::downgrade(state);
                    state.controller.add_listener(move |value| {
                        let Some(state) = weak.upgrade() else {
                            return;
                        };
                        state.on_animation_value(value);
                    });
                }
                let stretch = state.overscroll.get();
                let axis = config.axis();
                // Flutter compares the scroll viewport with the enclosing
                // MediaQuery's axis size, which may override the host view.
                let main_axis = match axis {
                    Axis::Horizontal => crate::MediaQuery::maybe_width_of(context)
                        .unwrap_or_else(|| context.viewport().width),
                    Axis::Vertical => crate::MediaQuery::maybe_height_of(context)
                        .unwrap_or_else(|| context.viewport().height),
                };
                let viewport = state.viewport_dimension.get().unwrap_or(main_axis);
                let mut strength = -stretch;
                if matches!(
                    config.axis_direction,
                    AxisDirection::Up | AxisDirection::Left
                ) {
                    strength = -strength;
                }
                // Clipping matters only when the viewport is smaller than
                // the screen along the axis.
                let clip = if stretch != 0. && viewport != main_axis {
                    config.clip_behavior
                } else {
                    Clip::None
                };
                let effect = StretchEffect::new(strength, axis, config.child.clone())
                    .shader_filter(config.shader_filter);
                let content = ClipRect::new(effect).clip_behavior(clip);
                let ticked = Widget::animation_ticker_with_revision(
                    state.controller.clone(),
                    false,
                    state.revision.borrow().clone(),
                    content,
                );
                let dispatcher = NotificationDispatcher::of(context);
                let handler = Rc::downgrade(state);
                let handler_config = config.clone();
                NotificationListener::new(ticked)
                    .on_notification(move |notification| {
                        if let Some(state) = handler.upgrade()
                            && (handler_config.notification_predicate)(&notification)
                            && notification.metrics.axis == handler_config.axis()
                        {
                            state.handle(&notification, &dispatcher);
                        }
                        false
                    })
                    .into()
            },
            false,
        )
    }
}

/// Flutter `_GlowState`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum GlowState {
    Idle,
    Absorb,
    Pull,
    Recede,
}

// Flutter's `_GlowController` constants.
const RECEDE_TIME: Duration = Duration::from_millis(600);
const PULL_TIME: Duration = Duration::from_millis(167);
const PULL_HOLD_TIME: Duration = Duration::from_millis(167);
const PULL_DECAY_TIME: Duration = Duration::from_millis(2000);
/// `_crossAxisHalfTime`: a sixtieth of a second, in microseconds.
const CROSS_AXIS_HALF_TIME_MICROS: f32 = 16_667.0;
const MAX_OPACITY: f32 = 0.5;
const PULL_OPACITY_GLOW_FACTOR: f32 = 0.8;
const VELOCITY_GLOW_FACTOR: f32 = 0.00006;
const SQRT3: f32 = 1.732_050_8;
const WIDTH_TO_HEIGHT_FACTOR: f32 = (3.0 / 4.0) * (2.0 - SQRT3);
const MIN_VELOCITY: f32 = 100.0;
const MAX_VELOCITY: f32 = 10_000.0;
/// `Tolerance.defaultTolerance.distance`.
const DISPLACEMENT_TOLERANCE: f32 = 1e-3;
/// The displacement ticker's clock runs on a long controller.
const DISPLACEMENT_CLOCK: Duration = Duration::from_secs(3_600);

/// Flutter's `Curves.decelerate`.
fn decelerate(t: f32) -> f32 {
    let t = 1.0 - t;
    1.0 - t * t
}

/// Flutter `_GlowController`: one edge's glow.
struct GlowController {
    state: Cell<GlowState>,
    glow: AnimationController,
    /// The glow animation's completion was handled (`_changePhase`).
    glow_settled: Cell<bool>,
    opacity: Cell<(f32, f32)>,
    size: Cell<(f32, f32)>,
    /// `_pullRecedeTimer`, as a controller whose completion fires it.
    pull_timer: AnimationController,
    pull_timer_armed: Cell<bool>,
    displacement_ticker: AnimationController,
    displacement_last_elapsed: Cell<Option<f32>>,
    displacement_target: Cell<f32>,
    displacement: Cell<f32>,
    pull_distance: Cell<f32>,
    paint_offset: Cell<f32>,
    paint_offset_scroll_pixels: Cell<f32>,
}

impl GlowController {
    fn new() -> Self {
        Self {
            state: Cell::new(GlowState::Idle),
            glow: AnimationController::new(Duration::ZERO),
            glow_settled: Cell::new(true),
            opacity: Cell::new((0.0, 0.0)),
            size: Cell::new((0.0, 0.0)),
            pull_timer: AnimationController::new(PULL_HOLD_TIME),
            pull_timer_armed: Cell::new(false),
            displacement_ticker: AnimationController::new(DISPLACEMENT_CLOCK),
            displacement_last_elapsed: Cell::new(None),
            displacement_target: Cell::new(0.5),
            displacement: Cell::new(0.5),
            pull_distance: Cell::new(0.0),
            paint_offset: Cell::new(0.),
            paint_offset_scroll_pixels: Cell::new(0.0),
        }
    }

    fn tweened(&self, tween: (f32, f32)) -> f32 {
        let t = decelerate(self.glow.value());
        tween.0 + (tween.1 - tween.0) * t
    }

    fn glow_opacity(&self) -> f32 {
        self.tweened(self.opacity.get())
    }

    fn glow_size(&self) -> f32 {
        self.tweened(self.size.get())
    }

    /// `_glowController.forward(from: 0.0)`.
    fn restart(&self, duration: Duration) {
        self.glow.set_duration(duration);
        self.glow.set_value(0.0);
        self.glow_settled.set(false);
        self.glow.forward_on_next_tick();
    }

    fn cancel_pull_timer(&self) {
        self.pull_timer_armed.set(false);
        self.pull_timer.stop();
    }

    fn absorb_impact(&self, velocity: f32) {
        self.cancel_pull_timer();
        let velocity = velocity.clamp(MIN_VELOCITY, MAX_VELOCITY);
        let begin = if self.state.get() == GlowState::Idle {
            0.3
        } else {
            self.glow_opacity()
        };
        let end = (velocity * VELOCITY_GLOW_FACTOR).clamp(begin, MAX_OPACITY);
        self.opacity.set((begin, end));
        self.size.set((
            self.glow_size(),
            (0.025 + 7.5e-7 * velocity * velocity).min(1.0),
        ));
        self.restart(Duration::from_millis(
            (0.15 + velocity * 0.02).round() as u64
        ));
        self.displacement.set(0.5);
        self.state.set(GlowState::Absorb);
    }

    fn pull(&self, overscroll: f32, extent: f32, cross_axis_offset: f32, cross_extent: f32) {
        if extent <= 0. || cross_extent <= 0. {
            return;
        }
        self.cancel_pull_timer();
        // Flutter's magic factor matching Android.
        self.pull_distance
            .set(self.pull_distance.get() + overscroll / 200.0);
        // Flutter mutates Tween.begin before reading the tween to choose
        // Tween.end. During a pull the controller may already be partway
        // through the tween, so the second read sees the new beginning
        // and the old end. Reusing the first value makes repeated pulls
        // too dim and too small.
        let opacity = self.glow_opacity();
        let rebound_opacity = self.tweened((opacity, self.opacity.get().1));
        self.opacity.set((
            opacity,
            (rebound_opacity + overscroll / extent * PULL_OPACITY_GLOW_FACTOR).min(MAX_OPACITY),
        ));
        let height = extent.min(cross_extent * WIDTH_TO_HEIGHT_FACTOR);
        let size = self.glow_size();
        let rebound_size = self.tweened((size, self.size.get().1));
        self.size.set((
            size,
            (1.0 - 1.0 / (0.7 * (self.pull_distance.get() * height).sqrt())).max(rebound_size),
        ));
        self.displacement_target
            .set(cross_axis_offset / cross_extent);
        if self.displacement_target.get() == self.displacement.get() {
            self.displacement_ticker.stop();
            self.displacement_last_elapsed.set(None);
        } else if !self.displacement_ticker.is_active() {
            self.displacement_ticker.set_value(0.0);
            self.displacement_ticker.forward_on_next_tick();
        }
        if self.state.get() == GlowState::Pull {
            // A completed pull holds its values.
            if !self.glow.is_active() {
                self.glow.set_duration(PULL_TIME);
                self.glow.set_value(1.0);
            }
        } else {
            self.restart(PULL_TIME);
            self.state.set(GlowState::Pull);
        }
        self.pull_timer.set_value(0.0);
        self.pull_timer_armed.set(true);
        self.pull_timer.forward_on_next_tick();
    }

    fn scroll_end(&self) {
        if self.state.get() == GlowState::Pull {
            self.recede(RECEDE_TIME);
        }
    }

    /// `_changePhase` when the glow animation completes.
    fn change_phase(&self) {
        match self.state.get() {
            GlowState::Absorb => self.recede(RECEDE_TIME),
            GlowState::Recede => {
                self.state.set(GlowState::Idle);
                self.pull_distance.set(0.0);
            }
            GlowState::Pull | GlowState::Idle => {}
        }
    }

    /// The glow's animation completed (`_glowController` status listener):
    /// moves on to the next phase once.
    fn settle_glow(&self) {
        if self.glow.status() == AnimationStatus::Completed && !self.glow_settled.replace(true) {
            self.change_phase();
        }
    }

    /// Whether the pull's hold timer completed and armed the decay: the
    /// glow then recedes slowly (`_pullRecedeTimer`).
    fn pull_timer_fired(&self) -> bool {
        if self.pull_timer.status() == AnimationStatus::Completed
            && self.pull_timer_armed.replace(false)
        {
            self.recede(PULL_DECAY_TIME);
            return true;
        }
        false
    }

    fn recede(&self, duration: Duration) {
        if matches!(self.state.get(), GlowState::Recede | GlowState::Idle) {
            return;
        }
        self.cancel_pull_timer();
        self.opacity.set((self.glow_opacity(), 0.0));
        self.size.set((self.glow_size(), 0.0));
        self.restart(duration);
        self.state.set(GlowState::Recede);
    }

    /// `_tickDisplacement` at `elapsed` seconds on the ticker.
    fn tick_displacement(&self, elapsed: f32) {
        if let Some(last) = self.displacement_last_elapsed.get() {
            let t = (elapsed - last) * 1_000_000.0;
            let target = self.displacement_target.get();
            self.displacement.set(
                target
                    - (target - self.displacement.get())
                        * 2f32.powf(-t / CROSS_AXIS_HALF_TIME_MICROS),
            );
        }
        if (self.displacement_target.get() - self.displacement.get()).abs()
            <= DISPLACEMENT_TOLERANCE
        {
            self.displacement_ticker.stop();
            self.displacement_last_elapsed.set(None);
        } else {
            self.displacement_last_elapsed.set(Some(elapsed));
        }
    }

    /// `_GlowController.paint` into `canvas`, already in this edge's frame
    /// (`transform`) with the edge's `size`.
    fn paint(
        &self,
        canvas: &mut incular_rendering::Canvas,
        transform: CoreTransform,
        size: Size,
        color: Color,
    ) {
        let opacity = self.glow_opacity();
        if opacity == 0.0 {
            return;
        }
        let base_glow_scale = if size.width > size.height {
            size.height / size.width
        } else {
            1.0
        };
        let radius = size.width * 3.0 / 2.0;
        let height = size.height.min(size.width * WIDTH_TO_HEIGHT_FACTOR);
        let scale_y = self.glow_size() * base_glow_scale;
        let center = Offset::new(
            (size.width / 2.0) * (0.5 + self.displacement.get()),
            height - radius,
        );
        let transform = transform
            .then(CoreTransform::translation(Offset::new(
                0.0,
                self.paint_offset.get() + self.paint_offset_scroll_pixels.get(),
            )))
            .then(CoreTransform::scale_non_uniform(1.0, scale_y));
        canvas.save_transform(transform);
        canvas.save_clip(Rect::from_origin_size(
            Offset::ZERO,
            Size::new(size.width, height),
        ));
        let alpha = (255. * opacity).round().clamp(0.0, 255.0) as u8;
        canvas.fill_path(
            Arc::new(circle(center, radius)),
            Color::rgba(color.red, color.green, color.blue, alpha),
            incular_rendering::FillRule::NonZero,
        );
        canvas.restore();
        canvas.restore();
    }
}

/// A circle as four conic quarter arcs.
fn circle(center: Offset, radius: f32) -> incular_rendering::Path {
    let weight = std::f32::consts::FRAC_1_SQRT_2;
    let point = |x: f32, y: f32| Offset::new(center.x + x * radius, center.y + y * radius);
    let mut builder = incular_rendering::Path::builder();
    builder
        .move_to(point(1.0, 0.0))
        .conic_to(point(1.0, 1.0), point(0.0, 1.0), weight)
        .conic_to(point(-1.0, 1.0), point(-1.0, 0.0), weight)
        .conic_to(point(-1.0, -1.0), point(0.0, -1.0), weight)
        .conic_to(point(1.0, -1.0), point(1.0, 0.0), weight)
        .close();
    builder.build()
}

/// Flutter's `GlowingOverscrollIndicator`: overscrolling its scroll view
/// glows at the edge (the Android behavior before Material 3).
#[derive(Clone)]
pub struct GlowingOverscrollIndicator {
    show_leading: bool,
    show_trailing: bool,
    axis_direction: AxisDirection,
    color: Color,
    notification_predicate: Rc<dyn Fn(&ScrollNotification) -> bool>,
    child: Widget,
}

impl GlowingOverscrollIndicator {
    #[must_use]
    pub fn new(axis_direction: AxisDirection, color: Color, child: impl Into<Widget>) -> Self {
        Self {
            show_leading: true,
            show_trailing: true,
            axis_direction,
            color,
            notification_predicate: Rc::new(|notification| notification.depth == 0),
            child: child.into(),
        }
    }

    /// Builds an indicator without scroll content.
    #[must_use]
    pub fn empty(axis_direction: AxisDirection, color: Color) -> Self {
        Self::new(axis_direction, color, crate::SizedBox::shrink())
    }

    /// Whether the leading edge glows. Defaults to true.
    #[must_use]
    pub fn show_leading(mut self, show: bool) -> Self {
        self.show_leading = show;
        self
    }

    /// Whether the trailing edge glows. Defaults to true.
    #[must_use]
    pub fn show_trailing(mut self, show: bool) -> Self {
        self.show_trailing = show;
        self
    }

    #[must_use]
    pub fn notification_predicate(
        mut self,
        predicate: impl Fn(&ScrollNotification) -> bool + 'static,
    ) -> Self {
        self.notification_predicate = Rc::new(predicate);
        self
    }

    fn axis(&self) -> Axis {
        axis_of(self.axis_direction)
    }
}

fn axis_of(direction: AxisDirection) -> Axis {
    match direction {
        AxisDirection::Up | AxisDirection::Down => Axis::Vertical,
        AxisDirection::Left | AxisDirection::Right => Axis::Horizontal,
    }
}

fn flipped(direction: AxisDirection) -> AxisDirection {
    match direction {
        AxisDirection::Up => AxisDirection::Down,
        AxisDirection::Down => AxisDirection::Up,
        AxisDirection::Left => AxisDirection::Right,
        AxisDirection::Right => AxisDirection::Left,
    }
}

/// `_GlowingOverscrollIndicatorState`.
struct GlowIndicatorState {
    leading: GlowController,
    trailing: GlowController,
    size: Cell<Size>,
    listening: Cell<bool>,
    revision: RefCell<Rc<Cell<u64>>>,
}

impl RetainedState for GlowIndicatorState {
    fn rebind_revision(&self, revision: Rc<Cell<u64>>) {
        *self.revision.borrow_mut() = revision;
    }
}

impl GlowIndicatorState {
    fn new(revision: Rc<Cell<u64>>) -> Self {
        Self {
            leading: GlowController::new(),
            trailing: GlowController::new(),
            size: Cell::new(Size::ZERO),
            listening: Cell::new(false),
            revision: RefCell::new(revision),
        }
    }

    fn bump(&self) {
        let revision = self.revision.borrow().clone();
        revision.set(revision.get().wrapping_add(1));
    }

    fn controllers(&self) -> [&GlowController; 2] {
        [&self.leading, &self.trailing]
    }

    /// `_handleScrollNotification`.
    fn handle(&self, notification: &ScrollNotification, dispatcher: &NotificationDispatcher) {
        if notification.kind == ScrollNotificationType::Metrics {
            return;
        }
        let metrics = notification.metrics;
        self.leading.paint_offset_scroll_pixels.set(
            -(metrics.pixels - metrics.min_scroll_extent).min(self.leading.paint_offset.get()),
        );
        self.trailing.paint_offset_scroll_pixels.set(
            -(metrics.max_scroll_extent - metrics.pixels).min(self.trailing.paint_offset.get()),
        );
        match notification.kind {
            ScrollNotificationType::Overscroll => {
                let is_leading = notification.overscroll < 0.;
                let controller = if is_leading {
                    &self.leading
                } else if notification.overscroll > 0.0 {
                    &self.trailing
                } else {
                    return;
                };
                // Like the stretch path, Flutter dispatches on every
                // overscroll: its guard examines a runtime Type.
                let confirmation = OverscrollIndicatorNotification::new(is_leading);
                dispatcher.dispatch(&confirmation);
                if !confirmation.accepted() {
                    return;
                }
                controller.paint_offset.set(confirmation.paint_offset());
                if notification.velocity != 0.0 {
                    controller.absorb_impact(notification.velocity.abs());
                } else if let Some(position) = notification.drag_position {
                    let size = self.size.get();
                    match metrics.axis {
                        Axis::Horizontal => controller.pull(
                            notification.overscroll.abs(),
                            size.width,
                            position.y.clamp(0.0, size.height),
                            size.height,
                        ),
                        Axis::Vertical => controller.pull(
                            notification.overscroll.abs(),
                            size.height,
                            position.x.clamp(0.0, size.width),
                            size.width,
                        ),
                    }
                }
                self.bump();
            }
            ScrollNotificationType::End => {
                self.leading.scroll_end();
                self.trailing.scroll_end();
                self.bump();
            }
            ScrollNotificationType::Update if notification.drag_position.is_some() => {
                self.leading.scroll_end();
                self.trailing.scroll_end();
                self.bump();
            }
            _ => {}
        }
    }

    /// `_GlowingOverscrollIndicatorPainter.paint`.
    fn paint(
        &self,
        show: (bool, bool),
        axis_direction: AxisDirection,
        color: Color,
        size: Size,
    ) -> incular_rendering::DisplayList {
        // Idle glows paint nothing, so skip the canvas allocation.
        if self.leading.glow_opacity() == 0.0 && self.trailing.glow_opacity() == 0.0 {
            return incular_rendering::DisplayList::default();
        }
        let mut canvas = incular_rendering::Canvas::default();
        let sides = [
            (show.0, &self.leading, flipped(axis_direction)),
            (show.1, &self.trailing, axis_direction),
        ];
        for (show, controller, direction) in sides {
            if !show {
                continue;
            }
            let quarter = std::f32::consts::FRAC_PI_2;
            let (transform, edge) = match direction {
                AxisDirection::Up => (CoreTransform::IDENTITY, size),
                AxisDirection::Down => (
                    CoreTransform::translation(Offset::new(0.0, size.height))
                        .then(CoreTransform::scale_non_uniform(1.0, -1.0)),
                    size,
                ),
                AxisDirection::Left => (
                    CoreTransform::rotation(quarter)
                        .then(CoreTransform::scale_non_uniform(1.0, -1.0)),
                    Size::new(size.height, size.width),
                ),
                AxisDirection::Right => (
                    CoreTransform::translation(Offset::new(size.width, 0.0))
                        .then(CoreTransform::rotation(quarter)),
                    Size::new(size.height, size.width),
                ),
            };
            controller.paint(&mut canvas, transform, edge, color);
        }
        canvas.finish()
    }
}

impl From<GlowingOverscrollIndicator> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: GlowingOverscrollIndicator) -> Self {
        let config = Rc::new(value);
        Widget::retained_builder(
            GlowIndicatorState::new,
            move |state, context, constraints| {
                if !state.listening.replace(true) {
                    for (index, controller) in state.controllers().into_iter().enumerate() {
                        let weak = Rc::downgrade(state);
                        controller.glow.add_listener({
                            let weak = weak.clone();
                            move |_| {
                                let Some(state) = weak.upgrade() else { return };
                                let controller = glow_side(&state, index);
                                controller.settle_glow();
                                state.bump();
                            }
                        });
                        controller.pull_timer.add_listener({
                            let weak = weak.clone();
                            move |_| {
                                let Some(state) = weak.upgrade() else { return };
                                let controller = glow_side(&state, index);
                                if controller.pull_timer_fired() {
                                    state.bump();
                                }
                            }
                        });
                        controller.displacement_ticker.add_listener(move |value| {
                            let Some(state) = weak.upgrade() else { return };
                            let controller = glow_side(&state, index);
                            controller.tick_displacement(value * DISPLACEMENT_CLOCK.as_secs_f32());
                            state.bump();
                        });
                    }
                }
                let size = Size::new(
                    if constraints.max_width().is_finite() {
                        constraints.max_width()
                    } else {
                        constraints.min_width()
                    },
                    if constraints.max_height().is_finite() {
                        constraints.max_height()
                    } else {
                        constraints.min_height()
                    },
                );
                state.size.set(size);
                let glow = crate::IgnorePointer::new(crate::CustomPaint::new(
                    size,
                    state.paint(
                        (config.show_leading, config.show_trailing),
                        config.axis_direction,
                        config.color,
                        size,
                    ),
                ));
                let mut content: Widget = Stack::new([config.child.clone(), glow.into()])
                    .fit(crate::StackFit::Passthrough)
                    .into();
                let revision = state.revision.borrow().clone();
                for controller in state.controllers() {
                    for animation in [
                        &controller.glow,
                        &controller.pull_timer,
                        &controller.displacement_ticker,
                    ] {
                        content = Widget::animation_ticker_with_revision(
                            animation.clone(),
                            false,
                            revision.clone(),
                            content,
                        );
                    }
                }
                let dispatcher = NotificationDispatcher::of(context);
                let handler = Rc::downgrade(state);
                let handler_config = config.clone();
                NotificationListener::new(content)
                    .on_notification(move |notification| {
                        if let Some(state) = handler.upgrade()
                            && (handler_config.notification_predicate)(&notification)
                            && notification.metrics.axis == handler_config.axis()
                        {
                            state.handle(&notification, &dispatcher);
                        }
                        false
                    })
                    .into()
            },
            true,
        )
    }
}

fn glow_side(state: &GlowIndicatorState, index: usize) -> &GlowController {
    if index == 0 {
        &state.leading
    } else {
        &state.trailing
    }
}

impl GlowController {
    /// Advances this edge's animations to `now`, handling their completions
    /// as the widget's listeners do. Returns whether any is still running.
    fn tick(&self, now: Instant) -> bool {
        self.glow.tick(now);
        self.settle_glow();
        self.pull_timer.tick(now);
        self.pull_timer_fired();
        if self.displacement_ticker.is_active() {
            // Its first tick establishes elapsed zero even when the
            // controller's value has not changed yet. Without that sample,
            // the first real displacement interval disappears.
            self.displacement_ticker.tick(now);
            self.tick_displacement(
                self.displacement_ticker.value() * DISPLACEMENT_CLOCK.as_secs_f32(),
            );
        }
        self.is_active()
    }

    fn is_active(&self) -> bool {
        self.glow.is_active() || self.pull_timer.is_active() || self.displacement_ticker.is_active()
    }
}

/// A scroll view's overscroll indicator, painted by its render object instead
/// of a wrapping widget. It holds the same stretch and glow state as the
/// [`StretchingOverscrollIndicator`] and [`GlowingOverscrollIndicator`]
/// widgets, fed by the view's own notifications.
pub(crate) struct ScrollOverscrollIndicator {
    style: Cell<OverscrollStyle>,
    axis_direction: Cell<AxisDirection>,
    stretch: StretchState,
    glow: GlowIndicatorState,
    dispatcher: RefCell<NotificationDispatcher>,
}

impl ScrollOverscrollIndicator {
    pub(crate) fn new(axis_direction: AxisDirection, style: OverscrollStyle) -> Self {
        // No widget repaints from this state: the render object does.
        let revision = Rc::new(Cell::new(0));
        Self {
            style: Cell::new(style),
            axis_direction: Cell::new(axis_direction),
            stretch: StretchState::new(revision.clone()),
            glow: GlowIndicatorState::new(revision),
            dispatcher: RefCell::new(NotificationDispatcher::default()),
        }
    }

    pub(crate) fn set_dispatcher(&self, dispatcher: NotificationDispatcher) {
        self.dispatcher.replace(dispatcher);
    }

    /// Updates paint options on the retained indicator. Switching kind
    /// instead requires a fresh registration, just like replacing the
    /// Flutter widget, so old pulls and receding animations are discarded.
    pub(crate) fn update_style(&self, style: OverscrollStyle) -> bool {
        if std::mem::discriminant(&self.style.get()) != std::mem::discriminant(&style) {
            return false;
        }
        self.style.set(style);
        true
    }

    pub(crate) fn set_axis_direction(&self, axis_direction: AxisDirection) {
        self.axis_direction.set(axis_direction);
    }

    /// Records the viewport size. A drag's pull is measured against it, so
    /// it must be current before the first overscroll arrives, not only
    /// after a paint.
    pub(crate) fn set_viewport(&self, viewport: Size) {
        self.glow.size.set(viewport);
    }

    /// Flutter's `_handleScrollNotification`, for a notification from the
    /// view's own controller.
    pub(crate) fn handle(&self, notification: &ScrollNotification) {
        if notification.metrics.axis != axis_of(self.axis_direction.get()) {
            return;
        }
        let dispatcher = self.dispatcher.borrow().clone();
        match self.style.get() {
            OverscrollStyle::None => {}
            OverscrollStyle::Stretch { .. } => self.stretch.handle(notification, &dispatcher),
            OverscrollStyle::Glow { .. } => self.glow.handle(notification, &dispatcher),
        }
    }

    /// Advances the animations to `now`. Returns whether any is still running.
    pub(crate) fn tick(&self, now: Instant) -> bool {
        if self.stretch.animating.get() {
            self.stretch.controller.tick(now);
            self.stretch
                .on_animation_value(self.stretch.controller.value());
        }
        self.glow.leading.tick(now);
        self.glow.trailing.tick(now);
        self.is_animating()
    }

    /// Whether an animation is running, so frames must continue.
    pub(crate) fn is_animating(&self) -> bool {
        self.stretch.animating.get()
            || self.glow.leading.is_active()
            || self.glow.trailing.is_active()
    }

    pub(crate) fn axis(&self) -> Axis {
        axis_of(self.axis_direction.get())
    }

    fn stretch_strength(&self) -> (Axis, f32) {
        let direction = self.axis_direction.get();
        let overscroll = self.stretch.overscroll.get();
        let strength = if matches!(direction, AxisDirection::Up | AxisDirection::Left) {
            overscroll
        } else {
            -overscroll
        };
        (axis_of(direction), strength)
    }

    pub(crate) fn shader_stretch(&self) -> Option<(Axis, f32)> {
        matches!(
            self.style.get(),
            OverscrollStyle::Stretch {
                shader_filter: true
            }
        )
        .then(|| self.stretch_strength())
    }

    /// The affine fallback, anchored at the pulled edge. It does not
    /// change layout. Once painted, its matrix also places hit targets.
    pub(crate) fn stretch_transform(&self, viewport: Size) -> Option<CoreTransform> {
        if !matches!(
            self.style.get(),
            OverscrollStyle::Stretch {
                shader_filter: false
            }
        ) {
            return None;
        }
        let (axis, strength) = self.stretch_strength();
        if strength == 0. {
            return None;
        }
        let scale = 1. + strength.abs();
        // The pulled edge stays put: the far edge for a backward stretch.
        let far_edge = strength <= 0.;
        let (scale, anchor) = match axis {
            Axis::Vertical => (
                CoreTransform::scale_non_uniform(1., scale),
                Offset::new(0., if far_edge { viewport.height } else { 0. }),
            ),
            Axis::Horizontal => (
                CoreTransform::scale_non_uniform(scale, 1.),
                Offset::new(if far_edge { viewport.width } else { 0. }, 0.),
            ),
        };
        Some(
            CoreTransform::translation(anchor)
                .then(scale)
                .then(CoreTransform::translation(Offset::new(
                    -anchor.x, -anchor.y,
                ))),
        )
    }

    /// Paints the glow of a viewport of `viewport` size into `output`, above
    /// the content. Nothing paints for a stretch or an idle glow.
    pub(crate) fn paint_glow(&self, output: &mut incular_rendering::DisplayList, viewport: Size) {
        let OverscrollStyle::Glow { color } = self.style.get() else {
            return;
        };
        output.extend_from(&self.glow.paint(
            (true, true),
            self.axis_direction.get(),
            color,
            viewport,
        ));
    }
}
