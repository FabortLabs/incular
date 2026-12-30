//! Where everything in a chart stands: the axes, the plot area between them
//! and the points in it.

use super::{
    axis::{ChartAxis, Step},
    data::{ChartData, Extent},
    series::{Series, SeriesKind},
    style::ChartStyle,
};
use incular_config::TextDirection;
use incular_core::{Color, Offset, Rect, Size};
use incular_rendering::GlyphRun;
use incular_text::{TextPainter, TextScaler, TextSpan, TextStyle};
use std::{cell::RefCell, collections::BTreeSet, ops::Range, rc::Rc, sync::Arc};

/// The space between the plot area and a label, and between labels.
const GAP: f32 = 8.0;
/// The least room for each tick, before the labels are measured.
const TICK_WIDTH: f32 = 56.0;
const TICK_HEIGHT: f32 = 44.0;
/// Longer labels of ticks end in an ellipsis.
const LONGEST_LABEL: f32 = 160.0;
/// Data longer than this does not move from its old values to its new ones.
const MOVING: usize = 4096;

/// One line of text, shaped and measured.
#[derive(Clone, Debug, Default)]
pub(super) struct Label {
    pub(super) runs: Vec<Arc<GlyphRun>>,
    pub(super) origin: Offset,
    pub(super) size: Size,
}

impl Label {
    fn new(
        text: String,
        style: &TextStyle,
        scaler: TextScaler,
        direction: TextDirection,
        widest: f32,
    ) -> Self {
        let mut painter =
            TextPainter::with_span(TextSpan::new(text).style(style.clone()), direction);
        painter.set_text_scaler(scaler);
        let mut label = Self::default();
        // A chart without a font still shows its marks.
        let laid_out = painter
            .set_max_lines(Some(1))
            .and_then(|()| painter.set_ellipsis(Some("…".into())))
            .and_then(|()| painter.layout(0.0, widest.max(1.0)));
        if laid_out.is_err() {
            return label;
        }
        label.size = painter.size().unwrap_or_default();
        let _ = painter.paint_with(Offset::ZERO, |layout, offset| {
            label.origin = offset;
            label.runs = layout
                .lines
                .iter()
                .flat_map(|line| line.runs.iter().cloned())
                .collect();
        });
        label
    }
}

/// A label and where it goes.
#[derive(Clone, Debug)]
pub(super) struct Placed {
    pub(super) label: Label,
    pub(super) at: Offset,
    /// The value it stands beside.
    tick: Option<Tick>,
}

#[derive(Clone, Copy, Debug)]
enum Tick {
    X(f64),
    Y(f64),
}

/// Turns values into positions along one direction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Scale {
    pub(super) values: Extent,
    pub(super) start: f32,
    pub(super) end: f32,
}

impl Scale {
    pub(super) fn at(&self, value: f64) -> f32 {
        let part = (value - self.values.min) / self.values.length();
        (f64::from(self.start) + part * f64::from(self.end - self.start)) as f32
    }

    pub(super) fn value(&self, position: f32) -> f64 {
        let part = f64::from(position - self.start) / f64::from(self.end - self.start);
        self.values.min + part * self.values.length()
    }

    /// How much the value changes over one logical pixel.
    pub(super) fn per_pixel(&self) -> f64 {
        self.values.length() / f64::from((self.end - self.start).abs().max(1.0))
    }
}

/// The marks of one visible series.
#[derive(Clone, Debug)]
pub(super) struct Layer {
    /// The place of the series in the chart.
    pub(super) series: usize,
    pub(super) name: Rc<str>,
    pub(super) kind: SeriesKind,
    pub(super) color: Color,
    /// The values of the series.
    pub(super) values: ChartData,
    /// Where its marks end: the values, or their running sum when stacked.
    pub(super) top: ChartData,
    /// Where its marks start when they stand on another series.
    pub(super) base: Option<ChartData>,
    /// Which of the bars side by side these are, and how many there are.
    pub(super) slot: (usize, usize),
    /// Whether another series stands on this one.
    pub(super) covered: bool,
    /// How far the marks have grown from the baseline, up to 1.
    pub(super) rise: f32,
}

impl Layer {
    /// The points that `extent` shows, with one more on each side for lines
    /// that enter from outside.
    pub(super) fn visible(&self, extent: Extent) -> Range<usize> {
        let start = self.top.lower_bound(extent.min).saturating_sub(1);
        let end = (self.top.upper_bound(extent.max) + 1).min(self.top.len());
        start..end.max(start)
    }

    pub(super) fn is_stacked(&self) -> bool {
        self.base.is_some() || self.covered
    }
}

/// A chart laid out at one size.
#[derive(Clone, Debug)]
pub(super) struct Plot {
    /// Tells the charts that share a controller apart.
    pub(super) chart: usize,
    pub(super) size: Size,
    pub(super) area: Rect,
    pub(super) x: Scale,
    pub(super) y: Scale,
    pub(super) layers: Vec<Layer>,
    pub(super) grid: Vec<f64>,
    pub(super) labels: Vec<Placed>,
    /// The distance between the middles of neighboring groups of bars.
    pub(super) band: f64,
    /// Whether there are more bars than pixels for them.
    pub(super) dense_bars: bool,
    max_bar_width: f32,
    /// The directions of the labels of both axes.
    pub(super) directions: [TextDirection; 2],
    /// The height of a label.
    pub(super) line: f32,
}

/// What a plot is made from.
pub(super) struct Source<'a> {
    pub(super) chart: usize,
    pub(super) series: &'a [Series],
    pub(super) hidden: &'a BTreeSet<Rc<str>>,
    pub(super) axes: [&'a ChartAxis; 2],
    pub(super) stacked: bool,
    pub(super) style: &'a ChartStyle,
    pub(super) scaler: TextScaler,
    pub(super) direction: TextDirection,
    /// The stacks of the plot before, for series that have not changed.
    pub(super) stacks: &'a RefCell<Vec<Stacks>>,
}

impl Source<'_> {
    fn layers(&self) -> Vec<Layer> {
        let mut layers: Vec<Layer> = self
            .series
            .iter()
            .enumerate()
            .filter(|(_, series)| !self.hidden.contains(&series.name))
            .map(|(index, series)| Layer {
                series: index,
                name: series.name.clone(),
                kind: series.kind,
                color: series
                    .color
                    .unwrap_or_else(|| self.style.series_color(index)),
                values: series.data.clone(),
                top: series.data.clone(),
                base: None,
                slot: (0, 1),
                covered: false,
                rise: 1.0,
            })
            .collect();
        if self.stacked {
            let old = self.stacks.take();
            let new = [SeriesKind::Bar, SeriesKind::Area]
                .into_iter()
                .filter_map(|kind| stack(&mut layers, kind, &old))
                .collect();
            self.stacks.replace(new);
        } else {
            let bars = |layer: &&mut Layer| layer.kind == SeriesKind::Bar;
            let count = layers.iter_mut().filter(bars).count();
            for (slot, layer) in layers.iter_mut().filter(bars).enumerate() {
                layer.slot = (slot, count);
            }
        }
        layers
    }

    fn label(&self, text: String, widest: f32, direction: TextDirection) -> Label {
        Label::new(text, &self.style.label, self.scaler, direction, widest)
    }
}

/// Series of one kind that stand on each other.
pub(super) struct Stacks {
    kind: SeriesKind,
    values: Vec<ChartData>,
    /// Where the marks of each series start and end.
    parts: Vec<(ChartData, ChartData)>,
}

/// Puts the series of one kind on top of each other.
fn stack(layers: &mut [Layer], kind: SeriesKind, old: &[Stacks]) -> Option<Stacks> {
    let mut members: Vec<&mut Layer> = layers
        .iter_mut()
        .filter(|layer| layer.kind == kind && !layer.values.is_empty())
        .collect();
    if members.len() < 2 {
        return None;
    }
    let values: Vec<ChartData> = members.iter().map(|layer| layer.values.clone()).collect();
    let same = old.iter().find(|old| {
        old.kind == kind
            && old.values.len() == values.len()
            && old
                .values
                .iter()
                .zip(&values)
                .all(|(a, b)| a.is_clone_of(b))
    });
    let parts = same.map_or_else(|| stacked(kind, &values), |same| same.parts.clone());
    let last = members.len() - 1;
    for (place, (layer, (base, top))) in members.iter_mut().zip(&parts).enumerate() {
        layer.base = Some(base.clone());
        layer.top = top.clone();
        layer.covered = place < last;
    }
    Some(Stacks {
        kind,
        values,
        parts,
    })
}

/// Where the marks of each series start and end when they stand on those
/// before.
///
/// A bar that is missing takes no room. An area goes straight on where only
/// other series have a point. Between its values around a gap it is not drawn,
/// but what stands on it does not fall.
fn stacked(kind: SeriesKind, series: &[ChartData]) -> Vec<(ChartData, ChartData)> {
    let first = &series[0];
    let same = series.iter().all(|values| {
        values.len() == first.len()
            && (0..first.len()).all(|index| values.x(index) == first.x(index))
    });
    let mut xs: Vec<f64> = if same {
        (0..first.len()).map(|index| first.x(index)).collect()
    } else {
        let mut xs: Vec<f64> = series
            .iter()
            .flat_map(|values| (0..values.len()).map(|index| values.x(index)))
            .collect();
        xs.sort_by(f64::total_cmp);
        xs
    };
    xs.dedup();
    // Negative bars hang below zero, on a sum of their own.
    let mut up = vec![0.0_f64; xs.len()];
    let mut down = vec![0.0_f64; xs.len()];
    series
        .iter()
        .map(|values| {
            let mut parts = Parts::new(values);
            let (base, top) = xs
                .iter()
                .enumerate()
                .map(|(index, x)| {
                    let (value, is_shown) = match kind {
                        SeriesKind::Bar => (parts.at(*x).0.unwrap_or(0.0), true),
                        _ => parts.along(*x),
                    };
                    let sum = if value < 0.0 && kind == SeriesKind::Bar {
                        &mut down[index]
                    } else {
                        &mut up[index]
                    };
                    let base = *sum;
                    *sum += value;
                    if is_shown {
                        (base, *sum)
                    } else {
                        (f64::NAN, f64::NAN)
                    }
                })
                .unzip();
            (
                ChartData::from_sorted(xs.clone(), base),
                ChartData::from_sorted(xs.clone(), top),
            )
        })
        .collect()
}

/// Reads a series at positions that only grow.
struct Parts<'a> {
    values: &'a ChartData,
    /// The first point that has not been passed.
    next: usize,
    /// The first of those that is not a gap.
    ahead: usize,
    /// The last value that has been passed.
    last: Option<(f64, f64)>,
    after_gap: bool,
}

impl<'a> Parts<'a> {
    fn new(values: &'a ChartData) -> Self {
        Self {
            values,
            next: 0,
            ahead: 0,
            last: None,
            after_gap: false,
        }
    }

    /// The first value at `x`, and whether there is a point at all.
    fn at(&mut self, x: f64) -> (Option<f64>, bool) {
        let mut value = None;
        let start = self.next;
        while self.next < self.values.len() && self.values.x(self.next) <= x {
            let y = self.values.y(self.next);
            if value.is_none() && !y.is_nan() {
                value = Some(y);
            }
            self.next += 1;
        }
        (value, self.next > start)
    }

    /// The height of an area at `x`, and whether it is drawn there.
    fn along(&mut self, x: f64) -> (f64, bool) {
        let (value, is_point) = self.at(x);
        if let Some(value) = value {
            self.last = Some((x, value));
            self.after_gap = false;
            return (value, true);
        }
        self.after_gap |= is_point;
        self.ahead = self.ahead.max(self.next);
        while self.ahead < self.values.len() && self.values.y(self.ahead).is_nan() {
            self.ahead += 1;
        }
        let Some((from, low)) = self.last.filter(|_| self.ahead < self.values.len()) else {
            return (0.0, false);
        };
        let (to, high) = (self.values.x(self.ahead), self.values.y(self.ahead));
        let value = low + (high - low) * (x - from) / (to - from);
        (value, !self.after_gap && self.ahead == self.next)
    }
}

/// Makes room around a single value, so that it has a scale.
fn widened(extent: Extent, axis: &ChartAxis) -> Extent {
    if extent.is_empty() {
        return Extent { min: 0.0, max: 1.0 };
    }
    // The scale of an axis has to survive the rounding of its ends.
    let least = (extent.min.abs().max(extent.max.abs()) * 1e-12).max(1e-300);
    if extent.length() > least {
        return extent;
    }
    let room = axis.room_around(extent.min);
    Extent {
        min: extent.min - room,
        max: extent.max + room,
    }
}

/// Moves the ends the application has fixed.
fn fixed(mut extent: Extent, axis: &ChartAxis) -> Extent {
    if let Some(min) = axis.min {
        extent.min = min;
        extent.max = extent.max.max(min);
    }
    if let Some(max) = axis.max {
        extent.max = max;
        extent.min = extent.min.min(max);
    }
    extent
}

impl Plot {
    pub(super) fn new(source: &Source<'_>, size: Size) -> Self {
        let [x_axis, y_axis] = source.axes;
        let directions = source
            .axes
            .map(|axis| axis.label_direction(source.direction));
        let layers = source.layers();
        let has = |kind| layers.iter().any(|layer| layer.kind == kind);
        let band = layers
            .iter()
            .filter(|layer| layer.kind == SeriesKind::Bar)
            .map(|layer| layer.top.gap())
            .fold(f64::INFINITY, f64::min);

        let x_values = Self::x_values(x_axis, &layers, band);
        let band = if band.is_finite() {
            band
        } else {
            x_values.length()
        };
        let mut y_values = Extent::EMPTY;
        for layer in &layers {
            let inside = layer.top.lower_bound(x_values.min)..layer.top.upper_bound(x_values.max);
            let inside = inside.start.min(inside.end)..inside.end;
            y_values.merge(layer.top.y_extent(inside.clone()));
            if let Some(base) = &layer.base {
                y_values.merge(base.y_extent(inside));
            }
            if matches!(layer.kind, SeriesKind::Line | SeriesKind::Area) {
                // The line also crosses the edges, even with no point between.
                for data in layer.base.iter().chain([&layer.top]) {
                    y_values.include(data.between(x_values.min));
                    y_values.include(data.between(x_values.max));
                }
            }
        }
        // The length of a bar and the height of an area only mean something
        // from zero.
        if has(SeriesKind::Bar) || has(SeriesKind::Area) || y_values.is_empty() {
            y_values.include(0.0);
        }
        let y_values = widened(fixed(y_values, y_axis), y_axis);

        let title = |axis: &ChartAxis| {
            axis.title
                .as_ref()
                .map(|title| source.label(title.to_string(), size.width, source.direction))
        };
        let (x_title, y_title) = (title(x_axis), title(y_axis));
        let line = source
            .label("0".into(), size.width, TextDirection::Ltr)
            .size
            .height;
        let top = y_title
            .as_ref()
            .map_or(line / 2.0, |title| title.size.height + line / 2.0 + GAP);
        let below = GAP
            + line
            + x_title
                .as_ref()
                .map_or(0.0, |title| title.size.height + GAP / 2.0);
        let height = (size.height - top - below).max(1.0);

        let count = ((height / TICK_HEIGHT.max(line * 2.0)) as usize).clamp(2, 10);
        let y_step = y_axis.step(y_values, count);
        let y_values = match y_step {
            // The ends that follow the data move out to a tick.
            Step::Number { step, .. } => Extent {
                min: y_axis
                    .min
                    .unwrap_or_else(|| (y_values.min / step + 1e-9).floor() * step),
                max: y_axis
                    .max
                    .unwrap_or_else(|| (y_values.max / step - 1e-9).ceil() * step),
            },
            _ => y_values,
        };
        let y_values = widened(y_values, y_axis);
        let y_ticks = y_axis.ticks(y_values, y_step);
        let widest = (size.width / 2.0 - GAP).min(LONGEST_LABEL);
        let y_labels: Vec<Label> = y_ticks
            .iter()
            .map(|value| source.label(y_axis.tick_label(*value, y_step), widest, directions[1]))
            .collect();
        let widest = y_labels
            .iter()
            .map(|label| label.size.width)
            .fold(0.0, f32::max);
        let left = (widest + GAP).min(size.width / 2.0);
        let width = (size.width - left - GAP).max(1.0);
        let area = Rect::from_origin_size(Offset::new(left, top), Size::new(width, height));
        let x = Scale {
            values: x_values,
            start: left,
            end: left + width,
        };
        let y = Scale {
            values: y_values,
            start: top + height,
            end: top,
        };

        let mut labels = Vec::with_capacity(y_labels.len() + 12);
        for (label, value) in y_labels.into_iter().zip(&y_ticks) {
            let at = Offset::new(
                left - GAP - label.size.width,
                y.at(*value) - label.size.height / 2.0,
            );
            labels.push(Placed {
                label,
                at,
                tick: Some(Tick::Y(*value)),
            });
        }
        Self::place_x_labels(source, x, top + height + GAP, size.width, &mut labels);
        if let Some(label) = x_title {
            let at = Offset::new(
                left + (width - label.size.width) / 2.0,
                size.height - label.size.height,
            );
            labels.push(Placed {
                label,
                at,
                tick: None,
            });
        }
        if let Some(label) = y_title {
            labels.push(Placed {
                label,
                at: Offset::ZERO,
                tick: None,
            });
        }
        let dense_bars = layers
            .iter()
            .filter(|layer| layer.kind == SeriesKind::Bar)
            .any(|layer| layer.visible(x_values).len() * layer.slot.1 > width as usize);
        Self {
            chart: source.chart,
            size,
            area,
            x,
            y,
            layers,
            grid: y_ticks,
            labels,
            band,
            dense_bars,
            max_bar_width: source.style.max_bar_width,
            directions,
            line,
        }
    }

    fn x_values(axis: &ChartAxis, layers: &[Layer], band: f64) -> Extent {
        let mut extent = Extent::EMPTY;
        for layer in layers {
            extent.merge(layer.top.x_extent());
        }
        let has = |kind| layers.iter().any(|layer| layer.kind == kind);
        if let Some(count) = axis.category_count().filter(|count| *count > 0) {
            extent.merge(Extent {
                min: 0.0,
                max: (count - 1) as f64,
            });
        }
        let alone = extent.length() == 0.0;
        // Marks that are wide need half their width beside the outer points.
        let margin = if has(SeriesKind::Bar) {
            if band.is_finite() {
                band / 2.0
            } else {
                axis.room_around(0.0)
            }
        } else if alone && axis.category_count().is_some() {
            0.5
        } else if has(SeriesKind::Scatter) {
            extent.length() * 0.03
        } else {
            0.0
        };
        if !extent.is_empty() {
            extent.min -= margin;
            extent.max += margin;
        }
        widened(fixed(extent, axis), axis)
    }

    /// Labels the horizontal axis as densely as the labels fit.
    fn place_x_labels(source: &Source<'_>, x: Scale, top: f32, end: f32, labels: &mut Vec<Placed>) {
        let axis = source.axes[0];
        let direction = axis.label_direction(source.direction);
        let width = x.end - x.start;
        let mut count = ((width / TICK_WIDTH) as usize).clamp(1, 12);
        if axis.category_count().is_some() {
            // Names may be short: start from all of them.
            count = ((width / 16.0) as usize).max(1);
        }
        loop {
            let step = axis.step(x.values, count);
            let ticks = axis.ticks(x.values, step);
            // Measuring stops at the first pair that is too close.
            let mut placed: Vec<Placed> = Vec::with_capacity(ticks.len());
            let mut fits = true;
            for value in ticks {
                let label = source.label(
                    axis.tick_label(value, step),
                    width.min(LONGEST_LABEL),
                    direction,
                );
                let left = (x.at(value) - label.size.width / 2.0)
                    .min(end - label.size.width)
                    .max(0.0);
                let clear = placed.last().is_none_or(|last: &Placed| {
                    last.at.x + last.label.size.width + GAP * 1.5 <= left
                });
                if !clear {
                    fits = false;
                    if count > 1 {
                        break;
                    }
                    continue;
                }
                placed.push(Placed {
                    at: Offset::new(left, top),
                    label,
                    tick: Some(Tick::X(value)),
                });
            }
            if fits || count == 1 {
                labels.append(&mut placed);
                return;
            }
            count = (count * 3 / 4).max(1);
        }
    }

    /// The lower edge of the plot area.
    pub(super) fn bottom(&self) -> f32 {
        self.area.origin.y + self.area.size.height
    }

    /// Where bars and areas start.
    pub(super) fn baseline(&self) -> f32 {
        let zero = 0.0_f64.clamp(self.y.values.min, self.y.values.max);
        self.y.at(zero)
    }

    /// Where the mark of a value ends while its layer grows.
    pub(super) fn y_at(&self, layer: &Layer, value: f64) -> f32 {
        let baseline = self.baseline();
        baseline + (self.y.at(value) - baseline) * layer.rise
    }

    /// The left edge and the width of the bar of `layer` at `x`.
    pub(super) fn bar(&self, layer: &Layer, x: f64) -> (f32, f32) {
        let band = (self.band / self.x.per_pixel()) as f32;
        let (slot, count) = (layer.slot.0 as f32, layer.slot.1 as f32);
        let each = (band * 0.8 / count).min(self.max_bar_width + 2.0);
        // Bars that touch are told apart by a gap, while there is room for it.
        let gap = if each >= 6.0 { 2.0 } else { each * 0.2 };
        let left = self.x.at(x) + (slot - count / 2.0) * each + gap / 2.0;
        (left, (each - gap).max(1.0))
    }

    /// Whether a readout shows a single point instead of all at one `x`.
    pub(super) fn is_scatter(&self) -> bool {
        self.layers
            .iter()
            .all(|layer| layer.kind == SeriesKind::Scatter)
    }

    /// Whether both plots show the same data in the same place of their axes.
    pub(super) fn shows_same(&self, other: &Self) -> bool {
        self.x.values == other.x.values
            && self.y.values == other.y.values
            && self.layers.len() == other.layers.len()
            && self.layers.iter().zip(&other.layers).all(|(a, b)| {
                a.name == b.name
                    && a.kind == b.kind
                    && a.slot == b.slot
                    && a.top.is_same(&b.top)
                    && match (&a.base, &b.base) {
                        (None, None) => true,
                        (Some(a), Some(b)) => a.is_same(b),
                        _ => false,
                    }
            })
    }

    /// The way from `from` to `self`, at `t` from 0 to 1. A series that
    /// `from` does not have grows from the baseline.
    pub(super) fn between(&self, from: Option<&Self>, t: f32) -> Self {
        let mut plot = self.clone();
        if let Some(from) = from.filter(|from| !from.layers.is_empty()) {
            let mix = |from: Extent, to: Extent| Extent {
                min: lerp(from.min, to.min, t),
                max: lerp(from.max, to.max, t),
            };
            plot.x.values = mix(from.x.values, self.x.values);
            plot.y.values = mix(from.y.values, self.y.values);
            plot.move_labels(self);
        }
        for layer in &mut plot.layers {
            let old = from.and_then(|from| {
                from.layers
                    .iter()
                    .find(|old| old.name == layer.name && old.kind == layer.kind)
            });
            let Some(old) = old else {
                layer.rise = t;
                continue;
            };
            layer.rise = old.rise + (1.0 - old.rise) * t;
            layer.top = moved(&old.top, &layer.top, t);
            layer.base = match (&old.base, &layer.base) {
                (Some(old), Some(base)) => Some(moved(old, base, t)),
                (_, base) => base.clone(),
            };
        }
        plot
    }
}

impl Plot {
    /// Keeps the labels beside their values while the axes move, and drops
    /// those whose value is outside.
    fn move_labels(&mut self, still: &Self) {
        let (x, y) = (self.x, self.y);
        let inside = |values: Extent, value| (values.min..=values.max).contains(&value);
        self.labels.retain_mut(|placed| match placed.tick {
            None => true,
            Some(Tick::X(value)) => {
                placed.at.x += x.at(value) - still.x.at(value);
                inside(x.values, value)
            }
            Some(Tick::Y(value)) => {
                placed.at.y += y.at(value) - still.y.at(value);
                inside(y.values, value)
            }
        });
    }
}

fn lerp(from: f64, to: f64, t: f32) -> f64 {
    from + (to - from) * f64::from(t)
}

/// The values of `to`, part of the way from the values `from` has at the same
/// `x`. Points that only `to` has are where they belong at once.
fn moved(from: &ChartData, to: &ChartData, t: f32) -> ChartData {
    if t >= 1.0 || from.len() > MOVING || to.len() > MOVING || from.is_same(to) {
        return to.clone();
    }
    let xs: Vec<f64> = (0..to.len()).map(|index| to.x(index)).collect();
    let ys = xs
        .iter()
        .enumerate()
        .map(|(index, x)| {
            let y = to.y(index);
            from.at(*x).map_or(y, |old| lerp(from.y(old), y, t))
        })
        .collect();
    ChartData::from_sorted(xs, ys)
}
