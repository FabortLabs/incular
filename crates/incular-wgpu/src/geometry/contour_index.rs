//! Transient conservative point queries for closed, flattened fill contours.
//!
//! Keep the scalar crossing test for every candidate: the index only proves
//! a whole contour contributes zero. No persistent path-cache memory.

use kurbo::Point;

const MIN_CONTOURS: usize = 16;
const MAX_CONTOURS: usize = 16_384;
const LEAF_SIZE: usize = 4;
const COORD_LIMIT: f64 = 1e100;
const MIN_VERTICAL_DELTA: f64 = 1e-100;

#[derive(Clone, Copy)]
struct Bounds {
    min: Point,
    max: Point,
}

impl Bounds {
    fn contour(points: &[Point]) -> Option<Self> {
        let mut min = points[0];
        let mut max = min;
        for (a, b) in points.iter().zip(points.iter().cycle().skip(1)) {
            if a.x.abs() > COORD_LIMIT || a.y.abs() > COORD_LIMIT {
                return None;
            }
            let dy = (b.y - a.y).abs();
            if dy != 0. && dy < MIN_VERTICAL_DELTA {
                return None;
            }
            min.x = min.x.min(a.x);
            min.y = min.y.min(a.y);
            max.x = max.x.max(a.x);
            max.y = max.y.max(a.y);
        }
        // For a ray crossing a nonhorizontal edge, |p.y-a.y| <= |dy|.
        // Outside the *expanded* x interval, |p.x-a.x| dominates the
        // contour's entire x extent, so |dy*(p.x-a.x)| dominates
        // |dx*(p.y-a.y)| by a wide margin, even after rounding. The
        // numeric guards keep the dominant product normal and finite.
        // Far right no crossing counts; far left all crossings cancel
        // on the closed contour. Leave near-boundary ties to the exact
        // original scalar expression; no fragile bbox-edge comparison.
        let pad = 4. * (max.x - min.x) + 1. + max.x.abs().max(min.x.abs()) * (16. * f64::EPSILON);
        min.x -= pad;
        max.x += pad;
        Some(Self { min, max })
    }

    fn union(self, other: Self) -> Self {
        Self {
            min: Point::new(self.min.x.min(other.min.x), self.min.y.min(other.min.y)),
            max: Point::new(self.max.x.max(other.max.x), self.max.y.max(other.max.y)),
        }
    }

    fn intersection(self, other: Self) -> Self {
        Self {
            min: Point::new(self.min.x.max(other.min.x), self.min.y.max(other.min.y)),
            max: Point::new(self.max.x.min(other.max.x), self.max.y.min(other.max.y)),
        }
    }

    fn contains(self, point: Point) -> bool {
        point.x >= self.min.x
            && point.x <= self.max.x
            && point.y >= self.min.y
            && point.y < self.max.y
    }

    fn center(self, x_axis: bool) -> f64 {
        if x_axis {
            self.min.x.midpoint(self.max.x)
        } else {
            self.min.y.midpoint(self.max.y)
        }
    }
}

#[derive(Clone, Copy)]
struct Entry {
    bounds: Bounds,
    contour: usize,
}

struct Node {
    bounds: Bounds,
    start: usize,
    end: usize,
    children: Option<[usize; 2]>,
}

pub(super) struct ContourIndex {
    entries: Vec<Entry>,
    nodes: Vec<Node>,
}

impl ContourIndex {
    pub(super) fn new(contours: &[Vec<Point>]) -> Option<Self> {
        if !(MIN_CONTOURS..=MAX_CONTOURS).contains(&contours.len())
            // The existing accumulator is i32. Reordered integer additions
            // are identical only when every intermediate sum is representable.
            || contours.iter().map(Vec::len).sum::<usize>() > i32::MAX as usize
        {
            return None;
        }
        // Reject coincident/nested bounds before allocating the tree.
        // Every query in their common interior would traverse nearly
        // every leaf anyway. One cheap pass is enough for this control.
        let first = Bounds::contour(&contours[0])?;
        let mut intersection = first;
        for contour in &contours[1..] {
            intersection = intersection.intersection(Bounds::contour(contour)?);
            if intersection.min.x > intersection.max.x || intersection.min.y >= intersection.max.y {
                break;
            }
        }
        if intersection.min.x <= intersection.max.x && intersection.min.y < intersection.max.y {
            return None;
        }
        let mut entries = Vec::with_capacity(contours.len());
        for (contour, points) in contours.iter().enumerate() {
            entries.push(Entry {
                bounds: Bounds::contour(points)?,
                contour,
            });
        }
        // A few distant outliers can make the common intersection empty
        // but leave most of the workload dense. Sample a bounded number
        // of centers before building a hierarchy that would prune little.
        if entries.len() >= 64 {
            const SAMPLES: usize = 8;
            let candidates: usize = (0..SAMPLES)
                .map(|i| {
                    let bounds = entries[i * entries.len() / SAMPLES].bounds;
                    let center = Point::new(bounds.center(true), bounds.center(false));
                    entries
                        .iter()
                        .filter(|entry| entry.bounds.contains(center))
                        .count()
                })
                .sum();
            if candidates * 4 >= entries.len() * SAMPLES * 3 {
                return None;
            }
        }
        let leaves = entries.len().div_ceil(LEAF_SIZE).next_power_of_two();
        let mut nodes = Vec::with_capacity(leaves * 2 - 1);
        Self::build(&mut entries, 0, &mut nodes);
        Some(Self { entries, nodes })
    }

    fn build(entries: &mut [Entry], start: usize, nodes: &mut Vec<Node>) -> usize {
        let mut bounds = entries[0].bounds;
        for entry in &entries[1..] {
            bounds = bounds.union(entry.bounds);
        }
        let index = nodes.len();
        nodes.push(Node {
            bounds,
            start,
            end: start + entries.len(),
            children: None,
        });
        if entries.len() > LEAF_SIZE {
            let x_axis = bounds.max.x - bounds.min.x >= bounds.max.y - bounds.min.y;
            let middle = entries.len() / 2;
            entries.select_nth_unstable_by(middle, |a, b| {
                a.bounds
                    .center(x_axis)
                    .total_cmp(&b.bounds.center(x_axis))
                    .then(a.contour.cmp(&b.contour))
            });
            let (left, right) = entries.split_at_mut(middle);
            let a = Self::build(left, start, nodes);
            let b = Self::build(right, start + middle, nodes);
            nodes[index].children = Some([a, b]);
        }
        index
    }

    pub(super) fn visit(&self, point: Point, mut visit: impl FnMut(usize)) {
        if !point.x.is_finite()
            || !point.y.is_finite()
            || point.x.abs() > COORD_LIMIT
            || point.y.abs() > COORD_LIMIT
        {
            for entry in &self.entries {
                visit(entry.contour);
            }
        } else {
            self.visit_node(0, point, &mut visit);
        }
    }

    fn visit_node(&self, index: usize, point: Point, visit: &mut impl FnMut(usize)) {
        let node = &self.nodes[index];
        if !node.bounds.contains(point) {
            return;
        }
        if let Some([left, right]) = node.children {
            self.visit_node(left, point, visit);
            self.visit_node(right, point, visit);
        } else {
            for entry in &self.entries[node.start..node.end] {
                if entry.bounds.contains(point) {
                    visit(entry.contour);
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "../../tests/unit/contour_index_accounting.rs"]
mod tests;
