//! Progress indicators drawn by one painter.
//!
//! A bar is one render object: the track and what is done of it. An
//! indeterminate one repaints that picture as its controller ticks, without a
//! rebuild or a layout.

use crate::{direction::text_direction, theme::ControlTheme};
use incular_core::{Color, Offset, Rect, Size, TextDirection, reactivity::DependencySource};
use incular_rendering::{Canvas, DisplayList, RRect};
use incular_semantics::{Role as SemanticRole, SemanticState};
use incular_widgets::internal::{AnimationRetargetBridge, ExplicitSemantics};
use incular_widgets::{
    AnimationController, AnimationSource, Curve, CustomPaint, CustomPainter, SizedBox, Widget,
};
use smart_default::SmartDefault;
use std::{cell::Cell, rc::Rc, time::Duration};
use typed_builder::TypedBuilder;

#[derive(Clone, TypedBuilder, SmartDefault)]
pub struct Root {
    #[default(Some(0.))]
    #[builder(default = Some(0.), setter(strip_option))]
    value: Option<f32>,
    #[builder(default = 0.)]
    min: f32,
    #[default(1.)]
    #[builder(default = 1.)]
    max: f32,
    #[builder(default, setter(transform = |width: f32| Some(width.max(0.))))]
    width: Option<f32>,
    #[builder(default, setter(transform = |height: f32| Some(height.max(0.))))]
    height: Option<f32>,
    #[builder(default, setter(strip_option, into))]
    label: Option<String>,
    #[builder(default, setter(strip_option, into))]
    child: Option<Widget>,
}

impl Root {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn with_child(child: impl Into<Widget>) -> Self {
        Self::default().child(child)
    }

    /// Sets a determinate value. Values are clamped into the configured range.
    #[must_use]
    pub fn value(mut self, value: f32) -> Self {
        self.value = Some(value);
        self
    }

    /// Switches to a retained indeterminate indicator.
    #[must_use]
    pub fn indeterminate(mut self, value: bool) -> Self {
        if value {
            self.value = Some(f32::NAN);
        } else if self.value.is_none() || self.value.is_some_and(f32::is_nan) {
            self.value = Some(self.min);
        }
        self
    }

    #[must_use]
    pub fn range(mut self, min: f32, max: f32) -> Self {
        self.min = min.min(max);
        self.max = max.max(min);
        self
    }

    /// Fixes the width. A bar without one fills the width it may have.
    #[must_use]
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width.max(0.));
        self
    }

    #[must_use]
    pub fn height(mut self, height: f32) -> Self {
        self.height = Some(height.max(0.));
        self
    }

    #[must_use]
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// Replaces the visual indicator while retaining this descriptor's value
    /// and semantics. This is the equivalent of a component part slot.
    #[must_use]
    pub fn child(mut self, child: impl Into<Widget>) -> Self {
        self.child = Some(child.into());
        self
    }

    #[must_use]
    pub fn is_indeterminate(&self) -> bool {
        self.value.is_some_and(f32::is_nan)
    }

    #[must_use]
    pub fn normalized_value(&self) -> Option<f32> {
        let value = self.value?;
        if value.is_nan() {
            return None;
        }
        let span = (self.max - self.min).max(f32::EPSILON);
        Some(((value - self.min) / span).clamp(0., 1.))
    }

    /// Builds a bar that fills from left to right. As a widget, the bar
    /// follows the text direction around it.
    #[must_use]
    pub fn build(&self, theme: &ControlTheme) -> Widget {
        self.build_in(theme, TextDirection::Ltr)
    }

    pub(crate) fn build_in(&self, theme: &ControlTheme, direction: TextDirection) -> Widget {
        let visual = self.child.clone().unwrap_or_else(|| {
            Bar {
                value: self.normalized_value(),
                width: self.width,
                height: self.height.unwrap_or(theme.progress.height).max(1.),
                radius: theme.progress.radius.max(0.),
                track: with_alpha(theme.colors.border, theme.progress.track_alpha),
                indicator: theme.colors.accent,
                direction,
            }
            .into()
        });
        let value_text = self
            .normalized_value()
            .map(|value| format!("{:.0}%", value * 100.))
            .unwrap_or_else(|| "In progress".to_owned());
        let semantics = ExplicitSemantics::new(SemanticRole::ProgressBar)
            .label(self.label.clone().unwrap_or_else(|| "Progress".to_owned()))
            .value(value_text)
            .state(SemanticState {
                enabled: true,
                busy: self.is_indeterminate(),
                numeric_value: self.value.filter(|value| value.is_finite()).map(f64::from),
                numeric_min: Some(f64::from(self.min)),
                numeric_max: Some(f64::from(self.max)),
                ..SemanticState::default()
            });
        visual.semantics(semantics)
    }
}

impl From<Root> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: Root) -> Self {
        Widget::from(incular_widgets::Builder::new(move |context| {
            let theme = crate::theme::current_control_theme(context);
            value.build_in(&theme, text_direction(context))
        }))
    }
}

/// The bar of a progress indicator, as Flutter's `LinearProgressIndicator`
/// draws and moves it. It fills the width it may have.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bar {
    /// How much is done, from 0 to 1. `None` keeps moving.
    pub value: Option<f32>,
    pub width: Option<f32>,
    pub height: f32,
    pub radius: f32,
    pub track: Color,
    pub indicator: Color,
    pub direction: TextDirection,
}

impl From<Bar> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(bar: Bar) -> Self {
        let paint = |motion| {
            SizedBox::new()
                .width(bar.width.unwrap_or(f32::INFINITY))
                .height(bar.height)
                .child(CustomPaint::from_painter(
                    Size::ZERO,
                    BarPainter { bar, motion },
                ))
                .into()
        };
        match bar.value {
            Some(_) => paint(None),
            None => repainted_forever(BAR_CYCLE, |motion| paint(Some(motion))),
        }
    }
}

/// Runs a controller from 0 to 1 every `cycle` for the painter of `child`,
/// which repaints on its ticks. The controller of a rebuilt widget goes on
/// where the one before it was.
#[doc(hidden)]
pub fn repainted_forever(
    cycle: Duration,
    child: impl FnOnce(AnimationController) -> Widget,
) -> Widget {
    let controller = AnimationController::new(cycle);
    let replacement = controller.clone();
    let bridge = AnimationRetargetBridge::new(Rc::new(controller.clone()), move |previous| {
        replacement.adopt_timeline_from(previous);
    });
    Widget::animation_ticker_repeating_with_retarget(
        controller.clone(),
        false,
        Rc::new(Cell::new(0)),
        Some(bridge),
        child(controller),
    )
}

/// Flutter's `_kIndeterminateLinearDuration`.
const BAR_CYCLE: Duration = Duration::from_millis(1800);

/// The start and end of the two lines that run along an indeterminate bar,
/// at `t` of a cycle: `_LinearProgressIndicatorPainter`'s four intervals.
fn moving_lines(t: f32) -> [(f32, f32); 2] {
    let at = |begin: f32, length: f32, x1, y1, x2, y2| {
        let t = ((t * 1800. - begin) / length).clamp(0., 1.);
        Curve::CubicBezier { x1, y1, x2, y2 }.transform(t)
    };
    [
        (
            at(333., 750., 0.4, 0., 1., 1.),
            at(0., 750., 0.2, 0., 0.8, 1.),
        ),
        (
            at(1267., 533., 0.1, 0., 0.45, 1.),
            at(1000., 567., 0., 0., 0.65, 1.),
        ),
    ]
}

struct BarPainter {
    bar: Bar,
    motion: Option<AnimationController>,
}

impl CustomPainter for BarPainter {
    fn paint(&self, size: Size) -> DisplayList {
        let bar = self.bar;
        let mut canvas = Canvas::default();
        let mut line = |start: f32, end: f32, color: Color| {
            if end <= start || color.alpha == 0 {
                return;
            }
            let left = match bar.direction {
                TextDirection::Ltr => start,
                TextDirection::Rtl => 1. - end,
            };
            canvas.rrect(
                RRect::uniform(
                    Rect::from_origin_size(
                        Offset::new(left * size.width, 0.),
                        Size::new((end - start) * size.width, size.height),
                    ),
                    bar.radius,
                ),
                color,
            );
        };
        line(0., 1., bar.track);
        match (bar.value, &self.motion) {
            (Some(value), _) => line(0., value.clamp(0., 1.), bar.indicator),
            (None, Some(motion)) => {
                for (start, end) in moving_lines(motion.value()) {
                    line(start, end, bar.indicator);
                }
            }
            (None, None) => {}
        }
        canvas.finish()
    }

    fn should_repaint(&self, old: &Self) -> bool {
        self.bar != old.bar || self.motion.is_some()
    }

    fn repaint_source(&self) -> Option<DependencySource> {
        self.motion.as_ref().map(AnimationSource::changes)
    }
}

fn with_alpha(color: Color, alpha: u8) -> Color {
    Color::rgba(color.red, color.green, color.blue, alpha)
}
