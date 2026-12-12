//! A standalone scrollbar painter sharing geometry and commands with mounted bars.

use std::sync::Arc;

use incular_animation::DoubleAnimation;
use incular_config::{AxisDirection, EdgeInsets, EdgeInsetsGeometry, TextDirection};
use incular_core::{
    ChangeNotifier, ChangeNotifierSubscription, Color, Offset, Size, reactivity::Subscription,
};
use incular_rendering::{Canvas, DisplayList, FillRule, Paint, PaintCommand, Path, RRect, Stroke};
use incular_scroll::ScrollMetrics;
use smart_default::SmartDefault;

use super::{
    RawScrollbarGeometry, RawScrollbarOrientation, RawScrollbarStyle,
    raw_scrollbar::{scrollbar_geometry, track_inner_edge},
};
use crate::{Radius, ShapeBorder};

pub(crate) fn paint_scrollbar(
    cache: &mut DisplayList,
    geometry: RawScrollbarGeometry,
    style: RawScrollbarStyle,
    (track, border): (Color, Color),
    inner_edge: (Offset, Offset),
    shape: Option<&dyn ShapeBorder>,
) {
    let faded = |mut color: Color| {
        color.alpha = (f32::from(color.alpha) * geometry.opacity).round() as u8;
        color
    };
    let paint_fill = |cache: &mut DisplayList, rect, radius: Option<crate::Radius>, color| {
        let color = faded(color);
        if color.alpha == 0 {
            return;
        }
        match radius {
            None => cache.push(PaintCommand::Rect { rect, color }),
            Some(radius) if radius.x == radius.y => cache.push(PaintCommand::RRect {
                rrect: RRect::uniform(rect, radius.x),
                brush: color.into(),
            }),
            Some(radius) => cache.push(PaintCommand::FillPath {
                path: Arc::new(crate::painting_effects::rrect_path(
                    rect,
                    crate::BorderRadius::all(radius),
                )),
                brush: color.into(),
                fill_rule: FillRule::NonZero,
            }),
        }
    };
    paint_fill(cache, geometry.track, style.track_radius, track);
    let border = faded(border);
    if border.alpha > 0 {
        let (start, end) = inner_edge;
        let mut line = Path::builder();
        line.move_to(start);
        line.line_to(end);
        cache.push(PaintCommand::StrokePath {
            path: Arc::new(line.build()),
            brush: border.into(),
            stroke: Stroke::default(),
        });
    }
    if let Some(shape) = shape.filter(|_| style.radius.is_none()) {
        let mut canvas = Canvas::default();
        let fill = faded(style.thumb_color);
        if fill.alpha > 0 {
            let paint = Paint::default().color(fill);
            if shape.prefer_paint_interior() {
                shape.paint_interior(&mut canvas, geometry.thumb, &paint, None);
            } else {
                let path = Arc::new(shape.outer_path(geometry.thumb));
                canvas.draw_path(path, &paint, FillRule::NonZero);
            }
        }
        // Flutter fades the fill, but leaves a configured side unchanged
        // while the scrollbar is visible.
        shape.paint(&mut canvas, geometry.thumb);
        cache.extend_from(&canvas.finish());
    } else {
        paint_fill(cache, geometry.thumb, style.radius, style.thumb_color);
    }
}

/// The fixed inputs to a standalone [`ScrollbarPainter`]. A missing
/// overscroll minimum inherits `min_length`.
#[derive(Clone, Copy, Debug, PartialEq, SmartDefault)]
pub struct ScrollbarPainterStyle {
    pub track_color: Color,
    pub track_border_color: Color,
    pub text_direction: Option<TextDirection>,
    #[default(6.0)]
    pub thickness: f32,
    #[default(EdgeInsets::ZERO.into())]
    pub padding: EdgeInsetsGeometry,
    pub main_axis_margin: f32,
    pub cross_axis_margin: f32,
    pub radius: Option<Radius>,
    pub track_radius: Option<Radius>,
    #[default(18.0)]
    pub min_length: f32,
    pub min_overscroll_length: Option<f32>,
    pub orientation: RawScrollbarOrientation,
    pub ignore_pointer: bool,
}

impl ScrollbarPainterStyle {
    fn overscroll_length(self) -> f32 {
        self.min_overscroll_length.unwrap_or(self.min_length)
    }

    fn as_raw(self, color: Color) -> RawScrollbarStyle {
        RawScrollbarStyle {
            thickness: self.thickness,
            min_thumb_extent: self.min_length,
            min_overscroll_thumb_extent: self.overscroll_length(),
            main_axis_margin: self.main_axis_margin,
            cross_axis_margin: self.cross_axis_margin,
            padding: Some(self.padding),
            radius: self.radius,
            track_radius: self.track_radius,
            orientation: self.orientation,
            thumb_color: color,
            ..RawScrollbarStyle::default()
        }
    }
}

/// Unsafe-to-paint inputs detected before emitting scrollbar commands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ScrollbarPaintError {
    #[error("A TextDirection must be provided before a Scrollbar can be painted.")]
    MissingTextDirection,
    #[error(
        "The given ScrollbarOrientation: {orientation} is incompatible with the current AxisDirection: {direction}."
    )]
    IncompatibleOrientation {
        orientation: &'static str,
        direction: &'static str,
    },
}

/// Renders a scrollbar independently of a widget, using explicit scroll
/// metrics and an externally clocked opacity animation. No position or
/// pointer gesture is owned by the painter.
pub struct ScrollbarPainter {
    color: Color,
    fade: DoubleAnimation,
    style: ScrollbarPainterStyle,
    shape: Option<Box<dyn ShapeBorder>>,
    metrics: Option<ScrollMetrics>,
    notifications: ChangeNotifier,
    _fade_subscription: Subscription,
}

impl ScrollbarPainter {
    /// Creates a painter with Flutter's default metrics-independent style.
    #[must_use]
    pub fn new(color: Color, fade: DoubleAnimation) -> Self {
        let notifications = ChangeNotifier::new();
        let notify = notifications.clone();
        let fade_subscription = fade.observe(move |_| notify.notify_listeners());
        Self {
            color,
            fade,
            style: ScrollbarPainterStyle::default(),
            shape: None,
            metrics: None,
            notifications,
            _fade_subscription: fade_subscription,
        }
    }

    #[must_use]
    pub fn with_style(mut self, style: ScrollbarPainterStyle) -> Self {
        self.style = style;
        self
    }

    #[must_use]
    pub fn with_shape(mut self, shape: impl ShapeBorder + 'static) -> Self {
        self.shape = Some(Box::new(shape));
        self
    }

    /// Observes changed scroll geometry and opacity until the registration is dropped.
    pub fn add_listener(&self, listener: impl Fn() + 'static) -> ChangeNotifierSubscription {
        self.notifications.add_listener(listener)
    }

    /// Updates the painter's snapshot. Only a change to the direction or
    /// one of the three extents can make the painter notify.
    pub fn update(&mut self, mut metrics: ScrollMetrics, direction: AxisDirection) {
        metrics.axis_direction = direction;
        metrics.axis = direction.axis();
        if self.metrics.is_some_and(|old| {
            old.axis_direction == direction
                && old.extent_before() == metrics.extent_before()
                && old.extent_inside() == metrics.extent_inside()
                && old.extent_after() == metrics.extent_after()
        }) {
            return;
        }
        let previous = self.metrics.replace(metrics);
        if previous.is_some_and(has_scroll_range) || has_scroll_range(metrics) {
            self.notifications.notify_listeners();
        }
    }

    /// Tests the paint configuration rather than comparing live metrics
    /// or current animation values. A different animation can later
    /// diverge even if it presently has the same opacity.
    #[must_use]
    pub fn should_repaint(&self, old: &Self) -> bool {
        let resolved_style = |mut style: ScrollbarPainterStyle| {
            style.min_overscroll_length = Some(style.overscroll_length());
            style
        };
        self.color != old.color
            || self.fade != old.fade
            || resolved_style(self.style) != resolved_style(old.style)
            || self.shape.as_deref() != old.shape.as_deref()
    }

    /// Emits the visible track, optional border, and thumb in that order.
    /// Empty, infinite, or as-yet-unknown ranges emit no commands. A
    /// valid transparent scrollbar also emits no paint.
    pub fn paint(&self, cache: &mut DisplayList, size: Size) -> Result<(), ScrollbarPaintError> {
        let Some(metrics) = self.metrics.filter(|metrics| has_scroll_range(*metrics)) else {
            return Ok(());
        };
        let style = self.style.as_raw(self.color);
        let provisional_direction = self.style.text_direction.unwrap_or(TextDirection::Ltr);
        let mut geometry = scrollbar_geometry(
            metrics,
            metrics.extent_total(),
            style,
            provisional_direction,
            size,
        );
        if !geometry.visible {
            return Ok(());
        }
        let direction = self
            .style
            .text_direction
            .ok_or(ScrollbarPaintError::MissingTextDirection)?;
        let axis = metrics.axis_direction.axis();
        let (orientation, orientation_axis) = style.orientation.resolve(axis, direction);
        if orientation_axis != axis {
            return Err(orientation_error(orientation, metrics.axis_direction));
        }
        geometry.opacity = self.fade.value().clamp(0., 1.);
        if geometry.opacity > 0. {
            paint_scrollbar(
                cache,
                geometry,
                style,
                (self.style.track_color, self.style.track_border_color),
                track_inner_edge(orientation, geometry.track),
                self.shape.as_deref(),
            );
        }
        Ok(())
    }
}

fn has_scroll_range(metrics: ScrollMetrics) -> bool {
    metrics.max_scroll_extent - metrics.min_scroll_extent > 1e-10
}

fn orientation_error(
    orientation: RawScrollbarOrientation,
    direction: AxisDirection,
) -> ScrollbarPaintError {
    use RawScrollbarOrientation as Orientation;
    ScrollbarPaintError::IncompatibleOrientation {
        orientation: match orientation {
            Orientation::Left => "ScrollbarOrientation.left",
            Orientation::Right => "ScrollbarOrientation.right",
            Orientation::Top => "ScrollbarOrientation.top",
            Orientation::Bottom => "ScrollbarOrientation.bottom",
            Orientation::Auto => unreachable!("orientation was resolved"),
        },
        direction: match direction {
            AxisDirection::Up => "AxisDirection.up",
            AxisDirection::Right => "AxisDirection.right",
            AxisDirection::Down => "AxisDirection.down",
            AxisDirection::Left => "AxisDirection.left",
        },
    }
}
