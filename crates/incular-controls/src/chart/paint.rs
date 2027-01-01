//! Draws a laid out chart. The work follows the width of the chart, not the
//! number of points: where several points share a pixel, a line passes
//! through the smallest and the largest of them.

use super::{
    data::ChartData,
    layout::{Layer, Plot, Scale},
    reading::Reading,
    series::SeriesKind,
    style::ChartStyle,
};
use incular_core::{Color, Offset, Rect, Size, reactivity::DependencySource};
use incular_rendering::{
    Border, Canvas, CornerRadii, DisplayList, FillRule, LineCap, LineJoin, Path, PathBuilder,
    RRect, Stroke,
};
use incular_widgets::{AnimationController, AnimationSource, Curve, CustomPainter};
use std::{cell::RefCell, collections::BTreeMap, ops::Range, rc::Rc, sync::Arc};

/// How much of its color an area shows below its line.
const WASH: f32 = 0.12;
/// The line in the color of the surface that keeps marks apart.
const RING: f32 = 2.0;
/// Past this many marks, a scatter series draws one mark for those that would
/// cover each other.
const THINNED: usize = 2000;

/// The change a chart is in the middle of.
#[derive(Clone)]
pub(super) struct Transition {
    /// The plot it comes from, until it has arrived.
    pub(super) from: Rc<RefCell<Option<Rc<Plot>>>>,
    pub(super) progress: AnimationController,
}

impl Transition {
    /// What `to` looks like now.
    pub(super) fn now(&self, to: &Rc<Plot>) -> Rc<Plot> {
        let t = self.progress.value();
        if t >= 1.0 {
            // Its data may be long.
            self.from.take();
            return to.clone();
        }
        let t = Curve::EaseOut.transform(t);
        Rc::new(to.between(self.from.borrow().as_deref(), t))
    }
}

pub(super) struct PlotPainter {
    pub(super) plot: Rc<Plot>,
    pub(super) style: Rc<ChartStyle>,
    pub(super) transition: Transition,
}

impl CustomPainter for PlotPainter {
    fn paint(&self, _: Size) -> DisplayList {
        let plot = self.transition.now(&self.plot);
        let mut canvas = Canvas::default();
        paint_axes(&mut canvas, &plot, &self.style);
        // Lines and marks on the edge of the plot area stay whole.
        let room = self.style.mark_radius + RING;
        canvas.save_clip(Rect::from_origin_size(
            plot.area.origin - Offset::new(room, room),
            Size::new(
                plot.area.size.width + 2.0 * room,
                plot.area.size.height + 2.0 * room,
            ),
        ));
        // Lines stay readable on top of bars, and marks on top of lines.
        for kind in [
            SeriesKind::Area,
            SeriesKind::Bar,
            SeriesKind::Line,
            SeriesKind::Scatter,
        ] {
            if kind == SeriesKind::Bar && plot.dense_bars {
                paint_dense_bars(&mut canvas, &plot);
                continue;
            }
            for layer in plot.layers.iter().filter(|layer| layer.kind == kind) {
                match kind {
                    SeriesKind::Area => paint_area(&mut canvas, &plot, layer, &self.style),
                    SeriesKind::Bar => paint_bars(&mut canvas, &plot, layer, &self.style),
                    SeriesKind::Line => {
                        paint_line(
                            &mut canvas,
                            &trace(&plot, layer, &layer.top),
                            layer.color,
                            &self.style,
                        );
                    }
                    SeriesKind::Scatter => paint_marks(&mut canvas, &plot, layer, &self.style),
                }
            }
        }
        canvas.restore();
        paint_baseline(&mut canvas, &plot, &self.style);
        for placed in &plot.labels {
            let at = placed.at + placed.label.origin;
            canvas.save();
            canvas.translate(at.x, at.y);
            for run in &placed.label.runs {
                canvas.glyph_run(run.clone(), self.style.label.color);
            }
            canvas.restore();
        }
        canvas.finish()
    }

    fn should_repaint(&self, old: &Self) -> bool {
        !Rc::ptr_eq(&self.plot, &old.plot) || self.style != old.style
    }

    fn repaint_source(&self) -> Option<DependencySource> {
        Some(self.transition.progress.changes())
    }

    fn hit_test(&self, _: Offset) -> Option<bool> {
        Some(true)
    }
}

fn paint_axes(canvas: &mut Canvas, plot: &Plot, style: &ChartStyle) {
    for value in &plot.grid {
        let y = plot.y.at(*value);
        // A tick can be outside while the axis moves.
        if y >= plot.area.origin.y - 0.5 && y <= plot.bottom() + 0.5 {
            canvas.rect(horizontal(plot, y), style.grid_line);
        }
    }
}

fn paint_baseline(canvas: &mut Canvas, plot: &Plot, style: &ChartStyle) {
    let stands = |layer: &Layer| matches!(layer.kind, SeriesKind::Bar | SeriesKind::Area);
    let y = if plot.layers.iter().any(stands) {
        plot.baseline()
    } else {
        plot.bottom()
    };
    canvas.rect(horizontal(plot, y), style.baseline);
}

/// A sharp line across the plot area.
fn horizontal(plot: &Plot, y: f32) -> Rect {
    Rect::from_origin_size(
        Offset::new(plot.area.origin.x, (y - 0.5).round()),
        Size::new(plot.area.size.width, 1.0),
    )
}

/// The parts of a line between its gaps.
type Trace = Vec<Vec<Offset>>;

fn trace(plot: &Plot, layer: &Layer, data: &ChartData) -> Trace {
    let mut parts: Trace = Vec::new();
    let mut open = false;
    let mut add = |x: f32, value: f64| {
        if value.is_nan() {
            open = false;
            return;
        }
        if !open {
            parts.push(Vec::new());
            open = true;
        }
        if let Some(part) = parts.last_mut() {
            part.push(Offset::new(x, plot.y_at(layer, value)));
        }
    };
    let visible = layer.visible(plot.x.values);
    if visible.len() <= 4 * plot.area.size.width as usize {
        for index in visible {
            add(plot.x.at(data.x(index)), data.y(index));
        }
        return parts;
    }
    for (x, range) in Columns::new(plot.x, data, visible) {
        let extent = data.y_extent(range.clone());
        if extent.is_empty() {
            add(x, f64::NAN);
            continue;
        }
        let (first, last) = (data.y(range.start), data.y(range.end - 1));
        if !first.is_nan() {
            add(x, first);
        }
        // The order that gives the shorter line.
        let rising = first.is_nan() || last.is_nan() || first <= last;
        let (near, far) = if rising {
            (extent.min, extent.max)
        } else {
            (extent.max, extent.min)
        };
        if near != first {
            add(x, near);
        }
        if far != near {
            add(x, far);
        }
        if !last.is_nan() && last != far {
            add(x, last);
        }
    }
    parts
}

/// The points of `data` grouped by the pixel they fall on, with the middle of
/// each pixel that has any.
struct Columns<'a> {
    scale: Scale,
    data: &'a ChartData,
    rest: Range<usize>,
}

impl<'a> Columns<'a> {
    fn new(scale: Scale, data: &'a ChartData, rest: Range<usize>) -> Self {
        Self { scale, data, rest }
    }
}

impl Iterator for Columns<'_> {
    type Item = (f32, Range<usize>);

    fn next(&mut self) -> Option<Self::Item> {
        if self.rest.is_empty() {
            return None;
        }
        let start = self.rest.start;
        let left = self.scale.at(self.data.x(start)).floor();
        let limit = self.scale.value(left + 1.0);
        // The next pixel starts near, so widen the search from here.
        let mut reach = 16;
        while start + reach < self.rest.end && self.data.x(start + reach) < limit {
            reach *= 2;
        }
        let near = start + 1..(start + reach + 1).min(self.rest.end).max(start + 1);
        let end = self.data.bound(near, |x| x < limit);
        self.rest.start = end;
        Some((left + 0.5, start..end))
    }
}

fn paint_line(canvas: &mut Canvas, parts: &Trace, color: Color, style: &ChartStyle) {
    let mut path = Path::builder();
    let mut dots = Vec::new();
    for part in parts {
        match part.as_slice() {
            [] => {}
            // A value between two gaps has no line to be seen by.
            [only] => dots.push(*only),
            [first, rest @ ..] => {
                path.move_to(*first);
                for point in rest {
                    path.line_to(*point);
                }
            }
        }
    }
    if dots.len() < parts.len() {
        canvas.stroke_path(
            Arc::new(path.build()),
            color,
            Stroke {
                width: style.line_width,
                cap: LineCap::Round,
                join: LineJoin::Round,
                ..Stroke::default()
            },
        );
    }
    for dot in dots {
        canvas.rrect(circle(dot, style.mark_radius), color);
    }
}

fn paint_area(canvas: &mut Canvas, plot: &Plot, layer: &Layer, style: &ChartStyle) {
    let top = trace(plot, layer, &layer.top);
    let base = layer.base.as_ref().map(|base| trace(plot, layer, base));
    let baseline = plot.baseline();
    let mut path = Path::builder();
    for (index, part) in top.iter().enumerate().filter(|(_, part)| part.len() > 1) {
        path.move_to(part[0]);
        for point in &part[1..] {
            path.line_to(*point);
        }
        // Both lines of a stacked area have the same gaps.
        match base.as_ref().and_then(|base| base.get(index)) {
            Some(base) => {
                for point in base.iter().rev() {
                    path.line_to(*point);
                }
            }
            None => {
                path.line_to(Offset::new(part[part.len() - 1].x, baseline));
                path.line_to(Offset::new(part[0].x, baseline));
            }
        }
        path.close();
    }
    let path = Arc::new(path.build());
    if layer.is_stacked() {
        canvas.fill_path(path, layer.color, FillRule::NonZero);
        paint_line(canvas, &top, style.surface, style);
    } else {
        canvas.fill_path(path, faded(layer.color, WASH), FillRule::NonZero);
        paint_line(canvas, &top, layer.color, style);
    }
}

/// The rectangle of a bar between two values, whichever is higher.
fn bar_rect(left: f32, width: f32, from: f32, to: f32) -> Rect {
    Rect::from_origin_size(
        Offset::new(left, from.min(to)),
        Size::new(width, (from - to).abs()),
    )
}

/// Draws bars narrower than a pixel as one column for each pixel. The columns of
/// several series stand in the same place, the shorter in front of the longer.
fn paint_dense_bars(canvas: &mut Canvas, plot: &Plot) {
    let layers: Vec<&Layer> = plot
        .layers
        .iter()
        .filter(|layer| layer.kind == SeriesKind::Bar)
        .collect();
    let mut columns: BTreeMap<i32, Vec<(usize, Rect)>> = BTreeMap::new();
    for (place, layer) in layers.iter().enumerate() {
        let visible = layer.visible(plot.x.values);
        for (x, range) in Columns::new(plot.x, &layer.top, visible) {
            let mut extent = layer.top.y_extent(range.clone());
            if extent.is_empty() {
                continue;
            }
            match &layer.base {
                Some(base) => extent.merge(base.y_extent(range)),
                None => extent.include(0.0),
            }
            let (from, to) = (plot.y_at(layer, extent.min), plot.y_at(layer, extent.max));
            let column = bar_rect(x - 0.5, 1.0, from, to);
            columns.entry(x as i32).or_default().push((place, column));
        }
    }
    for column in columns.values_mut() {
        column.sort_by(|a, b| b.1.size.height.total_cmp(&a.1.size.height));
    }
    for depth in 0..layers.len() {
        for (place, layer) in layers.iter().enumerate() {
            let mut path = Path::builder();
            let mut is_empty = true;
            for column in columns.values() {
                if let Some((_, rect)) = column.get(depth).filter(|(owner, _)| *owner == place) {
                    path.add_rect(*rect);
                    is_empty = false;
                }
            }
            if !is_empty {
                canvas.fill_path(Arc::new(path.build()), layer.color, FillRule::NonZero);
            }
        }
    }
}

fn paint_bars(canvas: &mut Canvas, plot: &Plot, layer: &Layer, style: &ChartStyle) {
    let visible = layer.visible(plot.x.values);
    let baseline = plot.baseline();
    for index in visible {
        let value = layer.top.y(index);
        if value.is_nan() {
            continue;
        }
        let (left, width) = plot.bar(layer, layer.top.x(index));
        let to = plot.y_at(layer, value);
        let mut from = match &layer.base {
            Some(base) => plot.y_at(layer, base.y(index)),
            None => baseline,
        };
        // A bar that stands on another one leaves a gap to it.
        if (from - baseline).abs() > 0.5 && (from - to).abs() > RING {
            from += RING.copysign(to - from);
        }
        let rect = bar_rect(left, width, from, to);
        if rect.size.height <= 0.0 {
            continue;
        }
        let radius = if layer.covered {
            0.0
        } else {
            style.bar_radius.min(width / 2.0).min(rect.size.height)
        };
        let radii = if to <= from {
            CornerRadii {
                top_left: radius,
                top_right: radius,
                ..CornerRadii::ZERO
            }
        } else {
            CornerRadii {
                bottom_left: radius,
                bottom_right: radius,
                ..CornerRadii::ZERO
            }
        };
        canvas.rrect(RRect::new(rect, radii), layer.color);
    }
}

fn paint_marks(canvas: &mut Canvas, plot: &Plot, layer: &Layer, style: &ChartStyle) {
    let visible = layer.visible(plot.x.values);
    let points = visible
        .clone()
        .filter(|index| !layer.top.y(*index).is_nan())
        .map(|index| {
            Offset::new(
                plot.x.at(layer.top.x(index)),
                plot.y_at(layer, layer.top.y(index)),
            )
        });
    let marks = if visible.len() > THINNED {
        thinned(points, plot, style.mark_radius)
    } else {
        points.collect()
    };
    // A ring keeps a few marks apart; many show how dense they are instead.
    let ringed = marks.len() <= THINNED / 4;
    let color = if ringed {
        layer.color
    } else {
        faded(layer.color, 0.7)
    };
    for mark in marks {
        if ringed {
            paint_mark(
                canvas,
                layer.series,
                mark,
                style.mark_radius + RING,
                style.surface,
            );
        }
        paint_mark(canvas, layer.series, mark, style.mark_radius, color);
    }
}

/// Keeps one of the points that fall into the same small square.
fn thinned(points: impl Iterator<Item = Offset>, plot: &Plot, radius: f32) -> Vec<Offset> {
    let cell = (radius * 0.75).max(1.0);
    let across = (plot.size.width / cell) as usize + 1;
    let down = (plot.size.height / cell) as usize + 1;
    let mut taken = vec![false; across * down];
    points
        .filter(|point| {
            if point.x < 0.0 || point.y < 0.0 {
                return false;
            }
            let (column, row) = ((point.x / cell) as usize, (point.y / cell) as usize);
            column < across
                && row < down
                && !std::mem::replace(&mut taken[row * across + column], true)
        })
        .collect()
}

/// Draws the mark of a series. The shape tells series apart without color.
pub(super) fn paint_mark(
    canvas: &mut Canvas,
    series: usize,
    at: Offset,
    radius: f32,
    color: Color,
) {
    // The shapes reach out to look as large as the circle.
    let polygon = |canvas: &mut Canvas, points: &[Offset]| {
        let mut path: PathBuilder = Path::builder();
        path.add_polygon(points, true);
        canvas.fill_path(Arc::new(path.build()), color, FillRule::NonZero);
    };
    match series % 4 {
        0 => canvas.rrect(circle(at, radius), color),
        1 => {
            let reach = radius * 0.9;
            let rect = Rect::from_origin_size(
                at - Offset::new(reach, reach),
                Size::new(2.0 * reach, 2.0 * reach),
            );
            canvas.rect(rect, color);
        }
        2 => {
            let (up, side) = (radius * 1.3, radius * 1.2);
            polygon(
                canvas,
                &[
                    at - Offset::new(0.0, up),
                    at + Offset::new(side, up * 0.75),
                    at + Offset::new(-side, up * 0.75),
                ],
            );
        }
        _ => {
            let reach = radius * 1.3;
            polygon(
                canvas,
                &[
                    at - Offset::new(0.0, reach),
                    at + Offset::new(reach, 0.0),
                    at + Offset::new(0.0, reach),
                    at - Offset::new(reach, 0.0),
                ],
            );
        }
    }
}

fn faded(color: Color, opacity: f32) -> Color {
    let alpha = (f32::from(color.alpha) * opacity).round() as u8;
    Color::rgba(color.red, color.green, color.blue, alpha)
}

fn circle(at: Offset, radius: f32) -> RRect {
    RRect::uniform(
        Rect::from_origin_size(
            at - Offset::new(radius, radius),
            Size::new(2.0 * radius, 2.0 * radius),
        ),
        radius,
    )
}

/// Draws what the pointer or the keyboard is on, and the focus ring.
pub(super) struct ReadingPainter {
    pub(super) plot: Rc<Plot>,
    pub(super) style: Rc<ChartStyle>,
    pub(super) reading: Option<Rc<Reading>>,
    pub(super) ring: bool,
}

impl CustomPainter for ReadingPainter {
    fn paint(&self, size: Size) -> DisplayList {
        let mut canvas = Canvas::default();
        if let Some(reading) = &self.reading {
            self.paint_reading(&mut canvas, reading);
        }
        if self.ring {
            let bounds = RRect::uniform(Rect::from_origin_size(Offset::ZERO, size), 4.0);
            canvas.border(bounds, Border::new(2.0, self.style.focus));
        }
        canvas.finish()
    }

    fn should_repaint(&self, old: &Self) -> bool {
        !Rc::ptr_eq(&self.plot, &old.plot)
            || self.style != old.style
            || self.reading != old.reading
            || self.ring != old.ring
    }

    fn hit_test(&self, _: Offset) -> Option<bool> {
        Some(false)
    }
}

impl ReadingPainter {
    fn paint_reading(&self, canvas: &mut Canvas, reading: &Reading) {
        let (plot, style) = (&self.plot, &self.style);
        let on_bars = reading
            .points
            .iter()
            .all(|point| point.kind == SeriesKind::Bar);
        if on_bars {
            let width = ((plot.band / plot.x.per_pixel()) as f32).max(1.0);
            let band = Rect::from_origin_size(
                Offset::new(reading.at.x - width / 2.0, plot.area.origin.y),
                Size::new(width, plot.area.size.height),
            );
            canvas.rect(band, faded(style.crosshair, 0.25));
        } else if !plot.is_scatter() {
            let line = Rect::from_origin_size(
                Offset::new((reading.at.x - 0.5).round(), plot.area.origin.y),
                Size::new(1.0, plot.area.size.height),
            );
            canvas.rect(line, style.crosshair);
        }
        for (index, point) in reading.points.iter().enumerate() {
            let chosen = reading.marked && index == reading.active;
            if point.kind == SeriesKind::Bar {
                let layer = plot
                    .layers
                    .iter()
                    .find(|layer| layer.series == point.series);
                if let Some(layer) = layer.filter(|_| chosen) {
                    let (left, width) = plot.bar(layer, reading.x);
                    let bar = bar_rect(left, width, point.base, point.at.y);
                    let around = Rect::from_origin_size(
                        bar.origin - Offset::new(RING, RING),
                        Size::new(width + 2.0 * RING, bar.size.height + 2.0 * RING),
                    );
                    let border = Border::new(RING, style.value.color);
                    canvas.border(RRect::uniform(around, style.bar_radius), border);
                }
                continue;
            }
            let series = if point.kind == SeriesKind::Scatter {
                point.series
            } else {
                0
            };
            let radius = match (reading.marked, chosen) {
                (false, _) => style.mark_radius + 1.0,
                (true, true) => style.mark_radius + 2.0,
                (true, false) => (style.mark_radius - 1.0).max(1.0),
            };
            paint_mark(canvas, series, point.at, radius + RING, style.surface);
            paint_mark(canvas, series, point.at, radius, point.color);
        }
    }
}

/// The key of a series in the legend and the readout: its mark, or a piece of
/// its line or area.
pub(super) struct KeyPainter {
    pub(super) kind: SeriesKind,
    pub(super) series: usize,
    pub(super) color: Color,
    /// A hidden series shows the outline of its key.
    pub(super) hollow: bool,
}

impl CustomPainter for KeyPainter {
    fn paint(&self, size: Size) -> DisplayList {
        let mut canvas = Canvas::default();
        let middle = Offset::new(size.width / 2.0, size.height / 2.0);
        if self.hollow {
            let bounds = Rect::from_origin_size(Offset::ZERO, size);
            canvas.border(RRect::uniform(bounds, 2.0), Border::new(1.0, self.color));
            return canvas.finish();
        }
        match self.kind {
            SeriesKind::Scatter => {
                paint_mark(
                    &mut canvas,
                    self.series,
                    middle,
                    size.width * 0.4,
                    self.color,
                );
            }
            SeriesKind::Line => canvas.rrect(
                RRect::uniform(
                    Rect::from_origin_size(
                        Offset::new(0.0, middle.y - 1.5),
                        Size::new(size.width, 3.0),
                    ),
                    1.5,
                ),
                self.color,
            ),
            SeriesKind::Area | SeriesKind::Bar => canvas.rrect(
                RRect::uniform(Rect::from_origin_size(Offset::ZERO, size), 2.0),
                self.color,
            ),
        }
        canvas.finish()
    }

    fn should_repaint(&self, old: &Self) -> bool {
        (self.kind, self.series, self.color, self.hollow)
            != (old.kind, old.series, old.color, old.hollow)
    }
}
