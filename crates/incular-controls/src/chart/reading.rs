//! Finds the points at a position and moves between them.

use super::{
    axis::ChartAxis,
    controller::Highlight,
    layout::{Layer, Plot},
    series::SeriesKind,
};
use incular_core::{Color, Offset};
use std::rc::Rc;

/// How close a pointer has to be to a scatter mark.
const REACH: f32 = 24.0;

/// A point the user has chosen.
#[derive(Clone, Debug, PartialEq)]
pub struct ChartHit {
    /// The place of the series in the chart, and its name.
    pub series: usize,
    pub name: Rc<str>,
    /// The place of the point in the data given for the series.
    pub index: usize,
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct ReadingPoint {
    pub(super) series: usize,
    pub(super) name: Rc<str>,
    pub(super) kind: SeriesKind,
    pub(super) color: Color,
    /// The place of the point in the values of its layer.
    pub(super) index: usize,
    pub(super) source: usize,
    pub(super) y: f64,
    pub(super) at: Offset,
    pub(super) label: String,
}

/// What the chart shows at one `x`.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Reading {
    pub(super) x: f64,
    pub(super) label: String,
    pub(super) points: Vec<ReadingPoint>,
    /// Which of the points the user is on.
    pub(super) active: usize,
    pub(super) at: Offset,
}

impl Reading {
    pub(super) fn hit(&self) -> Option<ChartHit> {
        let point = self.points.get(self.active)?;
        Some(ChartHit {
            series: point.series,
            name: point.name.clone(),
            index: point.source,
            x: self.x,
            y: point.y,
        })
    }

    /// All of it as one sentence, for screen readers.
    pub(super) fn text(&self) -> String {
        let mut text = self.label.clone();
        for (index, point) in self.points.iter().enumerate() {
            text.push_str(if index == 0 { ": " } else { ", " });
            text.push_str(&point.name);
            text.push(' ');
            text.push_str(&point.label);
        }
        text
    }
}

/// The nearest value from `index` on, going one way, that is not a gap.
fn without_gap(layer: &Layer, index: usize, forward: bool) -> Option<usize> {
    let is_value = |index: &usize| !layer.values.y(*index).is_nan();
    if forward {
        (index..layer.values.len()).find(is_value)
    } else {
        (0..index.min(layer.values.len())).rev().find(is_value)
    }
}

impl Plot {
    fn is_inside(&self, x: f64) -> bool {
        (self.x.values.min..=self.x.values.max).contains(&x)
    }

    /// The `x` on the axis nearest to `x` that has a value.
    fn nearest_x(&self, x: f64) -> Option<f64> {
        self.layers
            .iter()
            .flat_map(|layer| {
                let index = layer.values.lower_bound(x);
                [
                    without_gap(layer, index, true),
                    without_gap(layer, index, false),
                ]
                .into_iter()
                .flatten()
                .map(|index| layer.values.x(index))
            })
            .filter(|x| self.is_inside(*x))
            .min_by(|a, b| (a - x).abs().total_cmp(&(b - x).abs()))
    }

    /// Where the pointer is, as a value to show.
    pub(super) fn highlight_at(&self, at: Offset) -> Option<Highlight> {
        if self.is_scatter() {
            let (series, index, x) = self.nearest_mark(at)?;
            return Some(Highlight {
                x,
                chart: self.chart,
                point: Some((series, index)),
                keyboard: false,
            });
        }
        let x = self.nearest_x(self.x.value(at.x))?;
        let nearest = self
            .layers
            .iter()
            .filter_map(|layer| {
                let index = layer.values.at(x)?;
                Some((layer.series, index, self.distance(layer, x, index, at)))
            })
            .min_by(|a, b| a.2.total_cmp(&b.2));
        Some(Highlight {
            x,
            chart: self.chart,
            point: nearest.map(|(series, index, _)| (series, index)),
            keyboard: false,
        })
    }

    /// How far a point of a layer is from a position with about its `x`.
    fn distance(&self, layer: &Layer, x: f64, index: usize, at: Offset) -> f32 {
        let y = self.mark(layer, index).y;
        if layer.kind == SeriesKind::Bar && layer.slot.1 > 1 {
            // Bars side by side differ in where they are, not in how high.
            let band = (self.band / self.x.per_pixel()) as f32;
            let slot = layer.slot.0 as f32 + 0.5 - layer.slot.1 as f32 / 2.0;
            let each = (band * 0.8 / layer.slot.1 as f32).min(26.0);
            return (self.x.at(x) + slot * each - at.x).abs();
        }
        if layer.kind == SeriesKind::Bar {
            let base = layer.base.as_ref().map_or(self.baseline(), |base| {
                self.y.at(base.at(x).map_or(0.0, |index| base.y(index)))
            });
            // Zero inside of the bar.
            return (y.min(base) - at.y).max(at.y - y.max(base)).max(0.0);
        }
        (y - at.y).abs()
    }

    fn nearest_mark(&self, at: Offset) -> Option<(usize, usize, f64)> {
        let reach = f64::from(REACH) * self.x.per_pixel();
        let x = self.x.value(at.x);
        let mut nearest = None;
        let mut least = REACH * REACH;
        for layer in &self.layers {
            let near = layer.values.lower_bound(x - reach)..layer.values.upper_bound(x + reach);
            for index in near {
                let from = self.mark(layer, index) - at;
                let distance = from.x * from.x + from.y * from.y;
                // A gap has no distance.
                if distance <= least {
                    least = distance;
                    nearest = Some((layer.series, index, layer.values.x(index)));
                }
            }
        }
        nearest
    }

    /// Where the point of a layer is drawn.
    fn mark(&self, layer: &Layer, index: usize) -> Offset {
        let x = layer.values.x(index);
        let y = if layer.is_stacked() {
            layer.top.at(x).map_or(f64::NAN, |top| layer.top.y(top))
        } else {
            layer.values.y(index)
        };
        Offset::new(self.x.at(x), self.y.at(y))
    }

    fn layer(&self, series: usize) -> Option<&Layer> {
        self.layers.iter().find(|layer| layer.series == series)
    }

    /// What to show for a highlight, which another chart may have made.
    pub(super) fn read(&self, highlight: Highlight, axes: &[ChartAxis; 2]) -> Option<Reading> {
        if !self.is_inside(highlight.x) {
            return None;
        }
        let chosen = highlight.point.filter(|_| highlight.chart == self.chart);
        let point = |layer: &Layer, index: usize| {
            let y = layer.values.y(index);
            ReadingPoint {
                series: layer.series,
                name: layer.name.clone(),
                kind: layer.kind,
                color: layer.color,
                index,
                source: layer.values.source_index(index),
                y,
                at: self.mark(layer, index),
                label: axes[1].value_label(y),
            }
        };
        let (x, points, active) = if self.is_scatter() {
            let chosen = chosen
                .and_then(|(series, index)| Some((self.layer(series)?, index)))
                .filter(|(layer, index)| {
                    *index < layer.values.len()
                        && layer.values.x(*index) == highlight.x
                        && !layer.values.y(*index).is_nan()
                });
            let (layer, index) = match chosen {
                Some(chosen) => chosen,
                None => {
                    let x = self.nearest_x(highlight.x)?;
                    self.layers
                        .iter()
                        .find_map(|layer| Some((layer, layer.values.at(x)?)))?
                }
            };
            (layer.values.x(index), vec![point(layer, index)], 0)
        } else {
            let x = self.nearest_x(highlight.x)?;
            let points: Vec<ReadingPoint> = self
                .layers
                .iter()
                .filter_map(|layer| Some(point(layer, layer.values.at(x)?)))
                .collect();
            let active = chosen
                .and_then(|(series, _)| points.iter().position(|point| point.series == series))
                .unwrap_or(0);
            (x, points, active)
        };
        let at = Offset::new(self.x.at(x), points[active].at.y);
        Some(Reading {
            x,
            label: axes[0].value_label(x),
            points,
            active,
            at,
        })
    }

    /// The first or the last point on the axis.
    pub(super) fn end(&self, last: bool) -> Option<Highlight> {
        let extent = self.x.values;
        self.next(
            if last { extent.max } else { extent.min },
            None,
            !last,
            true,
        )
    }

    /// The next point from a highlight on. Where several points share a pixel
    /// it goes on to the next pixel.
    pub(super) fn step(&self, from: Highlight, forward: bool) -> Option<Highlight> {
        self.next(from.x, from.point, forward, false)
    }

    /// A tenth of the axis further.
    pub(super) fn page(&self, from: Highlight, forward: bool) -> Option<Highlight> {
        let far = self.x.values.length() / 10.0;
        let x = if forward { from.x + far } else { from.x - far };
        if self.is_inside(x) {
            self.next(x, from.point, forward, true)
        } else {
            self.end(forward)
        }
    }

    fn next(
        &self,
        x: f64,
        point: Option<(usize, usize)>,
        forward: bool,
        including: bool,
    ) -> Option<Highlight> {
        if self.is_scatter() && !including {
            return self.next_mark(x, point, forward);
        }
        // A point less than a pixel away could not be told from this one.
        let pixel = if including { 0.0 } else { self.x.per_pixel() };
        let limit = if forward { x + pixel } else { x - pixel };
        let candidate = |near: f64| {
            self.layers
                .iter()
                .filter_map(|layer| {
                    let index = match (forward, including) {
                        (true, true) => layer.values.lower_bound(near),
                        (true, false) => layer.values.upper_bound(near),
                        (false, true) => layer.values.upper_bound(near),
                        (false, false) => layer.values.lower_bound(near),
                    };
                    let index = without_gap(layer, index, forward)?;
                    Some((layer.series, index, layer.values.x(index)))
                })
                .filter(|(_, _, found)| self.is_inside(*found))
                .min_by(|a, b| (a.2 - x).abs().total_cmp(&(b.2 - x).abs()))
        };
        let (series, index, x) = candidate(limit).or_else(|| candidate(x))?;
        // Stay in the series the user is in, if it has a value there.
        let point = point
            .and_then(|(series, _)| Some((series, self.layer(series)?.values.at(x)?)))
            .unwrap_or((series, index));
        Some(Highlight {
            x,
            chart: self.chart,
            point: Some(point),
            keyboard: true,
        })
    }

    /// Goes through the marks of all scatter series by `x`, then by series.
    fn next_mark(&self, x: f64, point: Option<(usize, usize)>, forward: bool) -> Option<Highlight> {
        let from = point.unwrap_or((0, 0));
        self.layers
            .iter()
            .filter_map(|layer| {
                // Where this layer's marks after `(x, series, index)` start.
                let near = match layer.series.cmp(&from.0) {
                    std::cmp::Ordering::Less => layer.values.upper_bound(x),
                    std::cmp::Ordering::Equal => from.1 + usize::from(forward),
                    std::cmp::Ordering::Greater => layer.values.lower_bound(x),
                };
                let index = without_gap(layer, near, forward)?;
                Some((layer.values.x(index), layer.series, index))
            })
            .filter(|(x, _, _)| self.is_inside(*x))
            .min_by(|a, b| {
                let order = a.0.total_cmp(&b.0).then(a.1.cmp(&b.1));
                if forward { order } else { order.reverse() }
            })
            .map(|(x, series, index)| Highlight {
                x,
                chart: self.chart,
                point: Some((series, index)),
                keyboard: true,
            })
    }

    /// The point of the next series at the same `x`, or near it for scatter
    /// series.
    pub(super) fn change_series(
        &self,
        reading: &Reading,
        highlight: Highlight,
        forward: bool,
    ) -> Option<Highlight> {
        let active = reading.points.get(reading.active)?;
        if !self.is_scatter() {
            let next = if forward {
                reading.active + 1
            } else {
                reading.active.checked_sub(1)?
            };
            let point = reading.points.get(next)?;
            return Some(Highlight {
                chart: self.chart,
                point: Some((point.series, point.index)),
                keyboard: true,
                ..highlight
            });
        }
        let place = self
            .layers
            .iter()
            .position(|layer| layer.series == active.series)?;
        let next = if forward {
            place + 1
        } else {
            place.checked_sub(1)?
        };
        let layer = self.layers.get(next)?;
        let near = layer.values.lower_bound(reading.x);
        let index = [
            without_gap(layer, near, true),
            without_gap(layer, near, false),
        ]
        .into_iter()
        .flatten()
        .min_by(|a, b| {
            let far = |index: usize| (layer.values.x(index) - reading.x).abs();
            far(*a).total_cmp(&far(*b))
        })?;
        Some(Highlight {
            x: layer.values.x(index),
            chart: self.chart,
            point: Some((layer.series, index)),
            keyboard: true,
        })
    }
}
