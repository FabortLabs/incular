use std::time::Duration;

use crate::feedback::{ProgressIndicatorStrokeCap, current_progress_indicator_theme};
use crate::material_theme::{
    CoreThemeData,
    helpers::{finite_non_negative, normalized, with_alpha},
};
use incular_config::Constraints;
use incular_controls::{ControlTheme, current_control_theme, progress};
use incular_core::{Color, Offset, Rect, Size, TextDirection, reactivity::DependencySource};
use incular_rendering::{Canvas, DisplayList, LineCap, LineJoin, Paint, Stroke};
use incular_semantics::{Role as SemanticRole, SemanticState};
use incular_widgets::internal::ExplicitSemantics;
use incular_widgets::{
    AnimationController, AnimationSource, Builder, Container, Curve, CustomPaint, CustomPainter,
    Directionality, Widget,
};
use typed_builder::TypedBuilder;

/// Material linear progress indicator.
///
/// It is indeterminate without a value, and as wide as its parent lets it be.
#[derive(Clone, TypedBuilder)]
pub struct LinearProgressIndicator {
    #[builder(default, setter(strip_option))]
    value: Option<f32>,
    #[builder(default = 0.0)]
    min: f32,
    #[builder(default = 1.0)]
    max: f32,
    #[builder(default, setter(transform = |value: f32| Some(finite_non_negative(value))))]
    width: Option<f32>,
    #[builder(default, setter(transform = |value: f32| Some(finite_non_negative(value))))]
    height: Option<f32>,
    #[builder(default, setter(strip_option, into))]
    label: Option<String>,
}

impl Default for LinearProgressIndicator {
    fn default() -> Self {
        Self::new()
    }
}

impl LinearProgressIndicator {
    /// Creates an indeterminate indicator, matching Flutter's default.
    #[must_use]
    pub fn new() -> Self {
        Self {
            value: None,
            min: 0.0,
            max: 1.0,
            width: None,
            height: None,
            label: None,
        }
    }

    /// Sets a determinate value.
    #[must_use]
    pub fn value(mut self, value: f32) -> Self {
        self.value = Some(value);
        self
    }

    /// Sets the indicator to indeterminate mode.
    #[must_use]
    pub fn indeterminate(mut self, value: bool) -> Self {
        if value {
            self.value = None;
        } else if self.value.is_none() {
            self.value = Some(self.min);
        }
        self
    }

    /// Sets the value directly, with `None` meaning indeterminate.
    #[must_use]
    pub fn value_option(mut self, value: Option<f32>) -> Self {
        self.value = value;
        self
    }

    #[must_use]
    pub fn range(mut self, min: f32, max: f32) -> Self {
        if min.is_finite() && max.is_finite() {
            self.min = min.min(max);
            self.max = max.max(min);
        }
        self
    }

    /// Fixes the width. An indicator without one fills the width it may have.
    #[must_use]
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(finite_non_negative(width));
        self
    }

    #[must_use]
    pub fn height(mut self, height: f32) -> Self {
        self.height = Some(finite_non_negative(height));
        self
    }

    #[must_use]
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    #[must_use]
    pub fn build(
        &self,
        context: &incular_widgets::BuildContext<'_>,
        theme: &ControlTheme,
    ) -> Widget {
        let indicator_theme = current_progress_indicator_theme(context).unwrap_or_default();
        let track = indicator_theme.linear_track_color.unwrap_or_else(|| {
            context.depend_on_shared::<CoreThemeData>().map_or_else(
                || with_alpha(theme.colors.border, theme.progress.track_alpha),
                |core| core.color_scheme.secondary_container,
            )
        });
        let value = normalized(self.value, self.min, self.max);
        // `_LinearProgressIndicatorDefaultsM3Year2023`: a height of 4, and
        // corners that are square unless a border radius is given.
        let bar = progress::Bar {
            value,
            width: self.width,
            height: self
                .height
                .or(indicator_theme.linear_track_height)
                .unwrap_or(4.0),
            radius: indicator_theme.border_radius.map_or(0.0, |radius| {
                radius.top_left.x.max(radius.top_left.y).max(0.0)
            }),
            track,
            indicator: indicator_theme.color.unwrap_or(theme.colors.accent),
            direction: Directionality::maybe_of(context).unwrap_or(TextDirection::Ltr),
        };
        let mut widget = Widget::from(bar);
        if let Some(padding) = indicator_theme.padding {
            widget = Container::with_child(widget).padding(padding).into();
        }
        if let Some(size) = indicator_theme.constraints {
            widget = Container::with_child(widget)
                .constraints(Constraints::tight(size))
                .into();
        }
        widget.semantics(progress_semantics(
            self.label.as_deref(),
            self.value,
            value,
            self.min,
            self.max,
        ))
    }
}

impl From<LinearProgressIndicator> for Widget {
    fn from(value: LinearProgressIndicator) -> Self {
        Widget::from(Builder::new(move |context| {
            value.build(context, &current_control_theme(context))
        }))
    }
}

/// Material circular progress indicator, indeterminate without a value.
///
/// As in Flutter, the stroke is centered on the edge of the box, and there is
/// a track only if a background color is given.
#[derive(Clone, TypedBuilder)]
pub struct CircularProgressIndicator {
    #[builder(default, setter(strip_option))]
    value: Option<f32>,
    #[builder(default = 0.0)]
    min: f32,
    #[builder(default = 1.0)]
    max: f32,
    /// `_CircularProgressIndicatorDefaultsM3Year2023.constraints`: 36.
    #[builder(default = 36.0, setter(transform = |value: f32| finite_non_negative(value)))]
    size: f32,
    #[builder(default, setter(transform = |value: f32| Some(finite_non_negative(value))))]
    stroke_width: Option<f32>,
    #[builder(default, setter(strip_option))]
    color: Option<Color>,
    #[builder(default, setter(strip_option))]
    background_color: Option<Color>,
    #[builder(default, setter(strip_option, into))]
    label: Option<String>,
}

impl Default for CircularProgressIndicator {
    fn default() -> Self {
        Self::new()
    }
}

impl CircularProgressIndicator {
    /// Creates an indeterminate circular indicator.
    #[must_use]
    pub fn new() -> Self {
        Self {
            value: None,
            min: 0.0,
            max: 1.0,
            size: 36.0,
            stroke_width: None,
            color: None,
            background_color: None,
            label: None,
        }
    }

    #[must_use]
    pub fn value(mut self, value: f32) -> Self {
        self.value = Some(value);
        self
    }

    #[must_use]
    pub fn value_option(mut self, value: Option<f32>) -> Self {
        self.value = value;
        self
    }

    #[must_use]
    pub fn indeterminate(mut self, value: bool) -> Self {
        if value {
            self.value = None;
        } else if self.value.is_none() {
            self.value = Some(self.min);
        }
        self
    }

    #[must_use]
    pub fn range(mut self, min: f32, max: f32) -> Self {
        if min.is_finite() && max.is_finite() {
            self.min = min.min(max);
            self.max = max.max(min);
        }
        self
    }

    #[must_use]
    pub fn size(mut self, size: f32) -> Self {
        self.size = finite_non_negative(size);
        self
    }

    #[must_use]
    pub fn stroke_width(mut self, stroke_width: f32) -> Self {
        self.stroke_width = Some(finite_non_negative(stroke_width));
        self
    }

    #[must_use]
    pub fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }

    #[must_use]
    pub fn background_color(mut self, color: Color) -> Self {
        self.background_color = Some(color);
        self
    }

    #[must_use]
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    #[must_use]
    pub fn build(
        &self,
        context: &incular_widgets::BuildContext<'_>,
        theme: &ControlTheme,
    ) -> Widget {
        let indicator_theme = current_progress_indicator_theme(context).unwrap_or_default();
        let value = normalized(self.value, self.min, self.max);
        // `_CircularProgressIndicatorDefaultsM3Year2023`.
        let ring = Ring {
            value,
            width: self
                .stroke_width
                .or(indicator_theme.stroke_width)
                .unwrap_or(4.0),
            align: indicator_theme.stroke_align.unwrap_or(0.0),
            cap: match (indicator_theme.stroke_cap, value) {
                (Some(ProgressIndicatorStrokeCap::Square), _) | (None, None) => LineCap::Square,
                (Some(ProgressIndicatorStrokeCap::Round), _) => LineCap::Round,
                (Some(ProgressIndicatorStrokeCap::Butt), _) | (None, Some(_)) => LineCap::Butt,
            },
            track: self
                .background_color
                .or(indicator_theme.circular_track_color),
            color: self
                .color
                .or(indicator_theme.color)
                .unwrap_or(theme.colors.accent),
        };
        let paint = |motion| {
            CustomPaint::from_painter(
                Size::new(self.size, self.size),
                RingPainter { ring, motion },
            )
            .into()
        };
        let mut visual: Widget = match value {
            Some(_) => paint(None),
            None => progress::repainted_forever(RING_CYCLE, |motion| paint(Some(motion))),
        };
        if let Some(padding) = indicator_theme.padding {
            visual = Container::with_child(visual).padding(padding).into();
        }
        if let Some(constraints) = indicator_theme.constraints {
            visual = Container::with_child(visual)
                .constraints(Constraints::tight(constraints))
                .into();
        }
        visual.semantics(progress_semantics(
            self.label.as_deref(),
            self.value,
            value,
            self.min,
            self.max,
        ))
    }
}

impl From<CircularProgressIndicator> for Widget {
    fn from(value: CircularProgressIndicator) -> Self {
        Builder::new(move |context| value.build(context, &current_control_theme(context))).into()
    }
}

fn progress_semantics(
    label: Option<&str>,
    value: Option<f32>,
    normalized: Option<f32>,
    min: f32,
    max: f32,
) -> ExplicitSemantics {
    ExplicitSemantics::new(SemanticRole::ProgressBar)
        .label(label.unwrap_or("Progress"))
        .value(normalized.map_or_else(
            || "In progress".to_owned(),
            |value| format!("{:.0}%", value * 100.0),
        ))
        .state(SemanticState {
            enabled: true,
            busy: normalized.is_none(),
            numeric_value: value.filter(|value| value.is_finite()).map(f64::from),
            numeric_min: Some(f64::from(min)),
            numeric_max: Some(f64::from(max)),
            ..SemanticState::default()
        })
}

/// What a circular indicator looks like.
#[derive(Clone, Copy, PartialEq)]
struct Ring {
    value: Option<f32>,
    width: f32,
    align: f32,
    cap: LineCap,
    track: Option<Color>,
    color: Color,
}

/// Flutter's `_CircularProgressIndicatorPainter`.
struct RingPainter {
    ring: Ring,
    motion: Option<AnimationController>,
}

/// The arc of an indeterminate ring grows and shrinks in this time.
const ARC_MILLIS: f64 = 1333.0;
/// The ring turns once in this time.
const TURN_MILLIS: f64 = 2222.0;
/// Flutter's `_kIndeterminateCircularDuration`, in which both come out even.
const RING_CYCLE: Duration = Duration::from_millis((ARC_MILLIS * TURN_MILLIS) as u64);

/// Where the arc of an indeterminate ring starts, clockwise from the right,
/// and how far it sweeps.
fn moving_arc(cycle: f64) -> (f32, f32) {
    use std::f32::consts::{FRAC_PI_2, PI, TAU};
    let millis = cycle * ARC_MILLIS * TURN_MILLIS;
    let arc = (millis / ARC_MILLIS).fract() as f32;
    let turn = (millis / TURN_MILLIS).fract() as f32;
    let head = Curve::FastOutSlowIn.transform((arc * 2.0).min(1.0));
    let tail = Curve::FastOutSlowIn.transform((arc * 2.0 - 1.0).max(0.0));
    let start = -FRAC_PI_2 + tail * 1.5 * PI + turn * TAU + arc * FRAC_PI_2;
    (start, ((head - tail) * 1.5 * PI).max(0.001))
}

impl CustomPainter for RingPainter {
    fn paint(&self, size: Size) -> DisplayList {
        const FULL_SWEEP: f32 = std::f32::consts::TAU - 0.001;
        let ring = self.ring;
        let inset = -ring.align * ring.width * 0.5;
        let oval = Rect::from_origin_size(
            Offset::new(inset, inset),
            Size::new(
                (size.width - inset * 2.0).max(0.0),
                (size.height - inset * 2.0).max(0.0),
            ),
        );
        let stroke = |color, cap| {
            Paint::new().stroke().color(color).stroke_settings(Stroke {
                width: ring.width,
                cap,
                join: LineJoin::Miter,
                miter_limit: 4.0,
            })
        };
        let mut canvas = Canvas::default();
        if let Some(track) = ring.track {
            canvas.draw_arc(oval, 0.0, FULL_SWEEP, false, &stroke(track, LineCap::Butt));
        }
        let (start, sweep) = match (ring.value, &self.motion) {
            (Some(value), _) => (-std::f32::consts::FRAC_PI_2, value * FULL_SWEEP),
            (None, motion) => {
                moving_arc(motion.as_ref().map_or(0.0, AnimationController::value_f64))
            }
        };
        canvas.draw_arc(oval, start, sweep, false, &stroke(ring.color, ring.cap));
        canvas.finish()
    }

    fn should_repaint(&self, old: &Self) -> bool {
        self.ring != old.ring || self.motion.is_some()
    }

    fn repaint_source(&self) -> Option<DependencySource> {
        self.motion.as_ref().map(AnimationSource::changes)
    }
}
