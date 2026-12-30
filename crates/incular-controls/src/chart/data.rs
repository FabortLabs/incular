use std::{fmt, ops::Range, rc::Rc};

/// How many values, or summaries of values, each summary covers.
const FANOUT: usize = 16;
/// Shorter data is scanned directly.
const SUMMARIZED: usize = 1024;

/// A number a chart can plot. `None` leaves a gap.
pub trait ChartNumber {
    fn to_f64(self) -> f64;
}

macro_rules! numbers {
    ($($number:ty),*) => {$(
        impl ChartNumber for $number {
            fn to_f64(self) -> f64 {
                self as f64
            }
        }

        impl ChartValue for $number {
            fn point(self, index: usize) -> (f64, f64) {
                (index as f64, self as f64)
            }
        }
    )*};
}

numbers!(f64, f32, i8, i16, i32, i64, isize, u8, u16, u32, u64, usize);

impl<N: ChartNumber> ChartNumber for Option<N> {
    fn to_f64(self) -> f64 {
        self.map_or(f64::NAN, N::to_f64)
    }
}

/// What a series takes for a point: `(x, y)`, or `y` alone, which gets its
/// position in the data as `x`.
pub trait ChartValue {
    fn point(self, index: usize) -> (f64, f64);
}

impl<X: ChartNumber, Y: ChartNumber> ChartValue for (X, Y) {
    fn point(self, _: usize) -> (f64, f64) {
        (self.0.to_f64(), self.1.to_f64())
    }
}

impl<N: ChartNumber> ChartValue for Option<N> {
    fn point(self, index: usize) -> (f64, f64) {
        (index as f64, self.to_f64())
    }
}

/// The points of a series, shared by its clones.
///
/// Every list of [`ChartValue`]s converts into it. Keep a `ChartData` and pass
/// clones when there are many points: making one reads them all, a clone and a
/// frame of the chart do not.
///
/// Points are kept in the order of their `x`. A `y` that is not finite leaves
/// a gap, and a point whose `x` is not finite is left out.
#[derive(Clone)]
pub struct ChartData(Rc<Points>);

struct Points {
    /// `None` while every `x` is its own index.
    xs: Option<Box<[f64]>>,
    ys: Box<[f64]>,
    /// Where each point was in the data given, if that is not its index here.
    source: Option<Box<[u32]>>,
    /// The smallest and the largest `y` of every [`FANOUT`] values, then of
    /// every [`FANOUT`] of those, and so on.
    summaries: Vec<Box<[Extent]>>,
    /// The smallest distance between two different `x`, but for a few that are
    /// far closer than the others.
    gap: f64,
}

/// The smallest and the largest of some values. Empty while `min > max`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Extent {
    pub(super) min: f64,
    pub(super) max: f64,
}

impl Extent {
    pub(super) const EMPTY: Self = Self {
        min: f64::INFINITY,
        max: f64::NEG_INFINITY,
    };

    pub(super) fn include(&mut self, value: f64) {
        // Neither comparison holds for a gap.
        if value < self.min {
            self.min = value;
        }
        if value > self.max {
            self.max = value;
        }
    }

    pub(super) fn merge(&mut self, other: Self) {
        // An empty one changes nothing.
        self.min = self.min.min(other.min);
        self.max = self.max.max(other.max);
    }

    pub(super) fn is_empty(&self) -> bool {
        self.min > self.max
    }

    pub(super) fn length(&self) -> f64 {
        self.max - self.min
    }
}

fn summarize<T: Copy>(values: &[T], add: impl Fn(&mut Extent, T)) -> Box<[Extent]> {
    values
        .chunks(FANOUT)
        .map(|chunk| {
            let mut extent = Extent::EMPTY;
            for &value in chunk {
                add(&mut extent, value);
            }
            extent
        })
        .collect()
}

/// The smallest distance between neighbors, leaving out those that are less
/// than a tenth of the middle one: two almost equal `x` must not make every bar
/// of a chart too thin to see.
fn usual_gap(xs: &[f64]) -> f64 {
    let gaps = || {
        xs.windows(2)
            .map(|pair| pair[1] - pair[0])
            .filter(|gap| *gap > 0.0)
    };
    let mut extent = Extent::EMPTY;
    gaps().for_each(|gap| extent.include(gap));
    if extent.is_empty() || extent.min >= extent.max / 10.0 {
        return extent.min;
    }
    let mut sorted: Vec<f64> = gaps().collect();
    let middle = sorted.len() / 2;
    let least = *sorted.select_nth_unstable_by(middle, f64::total_cmp).1 / 10.0;
    gaps()
        .filter(|gap| *gap >= least)
        .fold(f64::INFINITY, f64::min)
}

impl ChartData {
    /// Collects points. The same as `collect()`.
    #[must_use]
    pub fn new(points: impl IntoIterator<Item = impl ChartValue>) -> Self {
        points.into_iter().collect()
    }

    /// Points at the given positions, in order.
    pub(super) fn from_sorted(xs: Vec<f64>, ys: Vec<f64>) -> Self {
        debug_assert_eq!(xs.len(), ys.len());
        Self::build(xs, ys, None)
    }

    fn build(xs: Vec<f64>, mut ys: Vec<f64>, source: Option<Box<[u32]>>) -> Self {
        for y in &mut ys {
            if !y.is_finite() {
                *y = f64::NAN;
            }
        }
        let gap = usual_gap(&xs);
        let implicit = xs.iter().enumerate().all(|(index, x)| *x == index as f64);
        let mut summaries = Vec::new();
        if ys.len() > SUMMARIZED {
            summaries.push(summarize(&ys, Extent::include));
            while summaries.last().is_some_and(|last| last.len() > FANOUT) {
                let next = summarize(&summaries[summaries.len() - 1], Extent::merge);
                summaries.push(next);
            }
        }
        Self(Rc::new(Points {
            xs: (!implicit).then(|| xs.into()),
            ys: ys.into(),
            source,
            summaries,
            gap,
        }))
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.0.ys.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.ys.is_empty()
    }

    pub(super) fn x(&self, index: usize) -> f64 {
        self.0.xs.as_ref().map_or(index as f64, |xs| xs[index])
    }

    pub(super) fn y(&self, index: usize) -> f64 {
        self.0.ys[index]
    }

    /// The index a point had in the data the application gave.
    pub(super) fn source_index(&self, index: usize) -> usize {
        self.0
            .source
            .as_ref()
            .map_or(index, |source| source[index] as usize)
    }

    pub(super) fn gap(&self) -> f64 {
        self.0.gap
    }

    pub(super) fn x_extent(&self) -> Extent {
        match self.len() {
            0 => Extent::EMPTY,
            len => Extent {
                min: self.x(0),
                max: self.x(len - 1),
            },
        }
    }

    /// The first index whose `x` is not below `x`.
    pub(super) fn lower_bound(&self, x: f64) -> usize {
        self.bound(0..self.len(), |value| value < x)
    }

    /// The first index whose `x` is above `x`.
    pub(super) fn upper_bound(&self, x: f64) -> usize {
        self.bound(0..self.len(), |value| value <= x)
    }

    /// The end of the points of `range` before which `is_before` holds.
    pub(super) fn bound(&self, range: Range<usize>, is_before: impl Fn(f64) -> bool) -> usize {
        match &self.0.xs {
            Some(xs) => range.start + xs[range].partition_point(|x| is_before(*x)),
            None => {
                let (mut low, mut high) = (range.start, range.end);
                while low < high {
                    let middle = low + (high - low) / 2;
                    if is_before(middle as f64) {
                        low = middle + 1;
                    } else {
                        high = middle;
                    }
                }
                low
            }
        }
    }

    /// The smallest and the largest `y` of `range`, without reading all of a
    /// long range.
    pub(super) fn y_extent(&self, range: Range<usize>) -> Extent {
        let mut extent = Extent::EMPTY;
        let Range { mut start, mut end } = range;
        let scan = |extent: &mut Extent, level: usize, range: Range<usize>| match level {
            0 => self.0.ys[range].iter().for_each(|y| extent.include(*y)),
            level => self.0.summaries[level - 1][range]
                .iter()
                .for_each(|part| extent.merge(*part)),
        };
        // Take the ends that a summary covers in part, then go up a level.
        for level in 0..self.0.summaries.len() {
            let inner = start.div_ceil(FANOUT)..end / FANOUT;
            if inner.start >= inner.end {
                scan(&mut extent, level, start..end);
                return extent;
            }
            scan(&mut extent, level, start..inner.start * FANOUT);
            scan(&mut extent, level, inner.end * FANOUT..end);
            (start, end) = (inner.start, inner.end);
        }
        scan(&mut extent, self.0.summaries.len(), start..end);
        extent
    }

    /// The first point at exactly `x` that is not a gap.
    pub(super) fn at(&self, x: f64) -> Option<usize> {
        (self.lower_bound(x)..self.len())
            .take_while(|index| self.x(*index) == x)
            .find(|index| !self.y(*index).is_nan())
    }

    /// The `y` of a line through the points where it passes `x`, or NaN where
    /// there is none.
    pub(super) fn between(&self, x: f64) -> f64 {
        let next = self.lower_bound(x);
        if next == 0 || next == self.len() {
            return f64::NAN;
        }
        let part = (x - self.x(next - 1)) / (self.x(next) - self.x(next - 1));
        self.y(next - 1) + (self.y(next) - self.y(next - 1)) * part
    }

    /// Whether both share their points, without comparing any.
    pub(super) fn is_clone_of(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }

    pub(super) fn is_same(&self, other: &Self) -> bool {
        self.is_clone_of(other)
            || self.len() == other.len()
                && self.0.xs == other.0.xs
                && self
                    .0
                    .ys
                    .iter()
                    .zip(&other.0.ys)
                    .all(|(a, b)| a.to_bits() == b.to_bits())
    }
}

impl<V: ChartValue> FromIterator<V> for ChartData {
    fn from_iter<I: IntoIterator<Item = V>>(points: I) -> Self {
        let points = points.into_iter();
        let expected = points.size_hint().0;
        let mut xs = Vec::with_capacity(expected);
        let mut ys = Vec::with_capacity(expected);
        // Where each kept point was, once one has been left out.
        let mut source: Option<Vec<u32>> = None;
        let mut sorted = true;
        for (index, point) in points.enumerate() {
            let (x, y) = point.point(index);
            if !x.is_finite() {
                source.get_or_insert_with(|| (0..xs.len() as u32).collect());
                continue;
            }
            sorted &= xs.last().is_none_or(|last| *last <= x);
            xs.push(x);
            ys.push(y);
            if let Some(source) = &mut source {
                source.push(index as u32);
            }
        }
        if !sorted {
            let mut order: Vec<u32> = (0..xs.len() as u32).collect();
            order.sort_by(|a, b| xs[*a as usize].total_cmp(&xs[*b as usize]));
            xs = order.iter().map(|index| xs[*index as usize]).collect();
            ys = order.iter().map(|index| ys[*index as usize]).collect();
            source = Some(match source {
                Some(source) => order.iter().map(|index| source[*index as usize]).collect(),
                None => order,
            });
        }
        Self::build(xs, ys, source.map(Vec::into_boxed_slice))
    }
}

impl<V: ChartValue> From<Vec<V>> for ChartData {
    fn from(points: Vec<V>) -> Self {
        Self::new(points)
    }
}

impl<V: ChartValue, const N: usize> From<[V; N]> for ChartData {
    fn from(points: [V; N]) -> Self {
        Self::new(points)
    }
}

impl<V: ChartValue + Clone> From<&[V]> for ChartData {
    fn from(points: &[V]) -> Self {
        Self::new(points.iter().cloned())
    }
}

impl From<&ChartData> for ChartData {
    fn from(data: &ChartData) -> Self {
        data.clone()
    }
}

impl fmt::Debug for ChartData {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ChartData")
            .field("len", &self.len())
            .finish_non_exhaustive()
    }
}
