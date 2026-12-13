//! Conservative broad phase for both target and pointer hit tests.
//! Long Flex and ListBody children use sorted main-axis spans. For 2-D
//! layouts, partition boxes spatially, then restore reverse paint order.
//! Children that can hit outside known bounds stay in every query. The
//! ordinary hit walk still decides clipping, opacity and event delivery.
//!
//! The index is built on the first hit after a change and dropped by
//! `WidgetTree::invalidate_child_hit_index` whenever a child moves,
//! resizes, changes kind in a way that affects hit testing, or the child list
//! changes.

/// Parents with fewer children are walked directly.
pub(crate) const MIN_INDEXED_CHILDREN: usize = 32;

/// Most bounded candidates one query keeps before falling back to the full
/// walk. Non-overlapping children give one or two.
const MAX_CANDIDATES: usize = 8;

/// Retained by the parent, with one spare index reused across layouts.
pub(crate) struct ChildHitIndex {
    geometry: Geometry,
    /// Children visited on every hit, in ascending child order.
    always: Vec<u32>,
}

enum Geometry {
    Linear { horizontal: bool, spans: Vec<Span> },
    Plane(Spatial),
}

#[derive(Clone, Copy)]
struct Span {
    start: f32,
    end: f32,
    /// The largest `end` of this span and every span sorted before it.
    reach: f32,
    child: u32,
}

/// A conservative rectangle in the parent's coordinate space.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Bounds {
    min: [f32; 2],
    max: [f32; 2],
}

impl Bounds {
    pub(super) fn new(x: f32, y: f32, width: f32, height: f32) -> Option<Self> {
        let max = [x + width, y + height];
        (width >= 0. && height >= 0. && [x, y, max[0], max[1]].into_iter().all(f32::is_finite))
            .then_some(Self { min: [x, y], max })
    }

    fn union(mut self, other: Self) -> Self {
        for axis in 0..2 {
            self.min[axis] = self.min[axis].min(other.min[axis]);
            self.max[axis] = self.max[axis].max(other.max[axis]);
        }
        self
    }

    /// Synthetic wrappers can hit both their own box and the child they
    /// place at their origin. Never narrow a non-finite placement.
    pub(super) fn with_child(self, mut child: Self) -> Option<Self> {
        for axis in 0..2 {
            child.min[axis] += self.min[axis];
            child.max[axis] += self.min[axis];
            if !child.min[axis].is_finite() || !child.max[axis].is_finite() {
                return None;
            }
        }
        Some(self.union(child))
    }

    fn widened(mut self) -> Self {
        for axis in 0..2 {
            let margin = 1. + self.min[axis].abs().max(self.max[axis].abs()) * 1e-5;
            self.min[axis] -= margin;
            self.max[axis] += margin;
        }
        self
    }

    fn contains(self, x: f32, y: f32) -> bool {
        self.min[0] <= x && x < self.max[0] && self.min[1] <= y && y < self.max[1]
    }
}

/// A flat bounding-volume hierarchy. Median splits on the widest axis
/// keep shuffled Stack children searchable too. Each branch records the
/// first node *past* both subtrees, so a miss skips them without recursion
/// or allocating a traversal stack. Leaves cover short slices of entries.
#[derive(Default)]
struct Spatial {
    entries: Vec<(Bounds, u32)>,
    nodes: Vec<Node>,
}

struct Node {
    bounds: Bounds,
    end: usize,
    entries: std::ops::Range<usize>,
}

impl Spatial {
    fn partition(&mut self, range: std::ops::Range<usize>) {
        let bounds = self.entries[range.clone()]
            .iter()
            .map(|&(b, _)| b)
            .reduce(Bounds::union)
            .expect("partitions are nonempty");
        let index = self.nodes.len();
        self.nodes.push(Node {
            bounds,
            end: index + 1,
            entries: range.clone(),
        });
        if range.len() > 8 {
            let axis = usize::from(bounds.max[1] - bounds.min[1] > bounds.max[0] - bounds.min[0]);
            let mid = range.len() / 2;
            self.entries[range.clone()].select_nth_unstable_by(mid, |(a, _), (b, _)| {
                (a.min[axis] + a.max[axis]).total_cmp(&(b.min[axis] + b.max[axis]))
            });
            let split = range.start + mid;
            self.partition(range.start..split);
            self.partition(split..range.end);
            self.nodes[index].end = self.nodes.len();
            self.nodes[index].entries = 0..0;
        }
    }

    fn query(&self, x: f32, y: f32, found: &mut [u32]) -> Option<usize> {
        if self.nodes.is_empty() {
            // No usable bounds or identical boxes: keep the ordinary walk.
            return None;
        }
        let mut len = 0;
        let mut next = 0;
        while let Some(node) = self.nodes.get(next) {
            if !node.bounds.contains(x, y) {
                next = node.end;
                continue;
            }
            for &(bounds, child) in &self.entries[node.entries.clone()] {
                if bounds.contains(x, y) {
                    *found.get_mut(len)? = child;
                    len += 1;
                }
            }
            next += 1;
        }
        Some(len)
    }
}

impl Default for ChildHitIndex {
    fn default() -> Self {
        Self {
            geometry: Geometry::Plane(Spatial::default()),
            always: Vec::new(),
        }
    }
}

impl ChildHitIndex {
    pub(super) fn rebuild(
        &mut self,
        horizontal: Option<bool>,
        children: impl ExactSizeIterator<Item = Option<Bounds>>,
    ) {
        self.always.clear();
        let count = children.len();
        let indexed = children.enumerate().filter_map(|(child, bounds)| {
            let child = u32::try_from(child).expect("a parent has fewer than 2^32 children");
            if let Some(bounds) = bounds {
                Some((bounds.widened(), child))
            } else {
                self.always.push(child);
                None
            }
        });
        if let Some(horizontal) = horizontal {
            let mut spans = match &mut self.geometry {
                Geometry::Linear { spans, .. } => std::mem::take(spans),
                Geometry::Plane(_) => Vec::new(),
            };
            spans.clear();
            spans.reserve(count);
            let axis = usize::from(!horizontal);
            spans.extend(indexed.map(|(bounds, child)| Span {
                start: bounds.min[axis],
                end: bounds.max[axis],
                reach: 0.,
                child,
            }));
            spans.sort_by(|a, b| a.start.total_cmp(&b.start));
            let mut reach = f32::NEG_INFINITY;
            for span in &mut spans {
                reach = reach.max(span.end);
                span.reach = reach;
            }
            self.geometry = Geometry::Linear { horizontal, spans };
        } else {
            let mut spatial = match &mut self.geometry {
                Geometry::Plane(spatial) => std::mem::take(spatial),
                Geometry::Linear { .. } => Spatial::default(),
            };
            spatial.entries.clear();
            spatial.nodes.clear();
            spatial.entries.reserve(count);
            spatial.entries.extend(indexed);
            if spatial
                .entries
                .iter()
                .any(|entry| entry.0 != spatial.entries[0].0)
            {
                spatial.partition(0..spatial.entries.len());
            }
            self.geometry = Geometry::Plane(spatial);
        }
    }

    /// Return None rather than truncate a dense overlap.
    pub(crate) fn candidates(&self, x: f32, y: f32) -> Option<Candidates<'_>> {
        if !x.is_finite() || !y.is_finite() {
            return None;
        }
        let mut found = [0; MAX_CANDIDATES];
        let len = match &self.geometry {
            Geometry::Plane(spatial) => spatial.query(x, y, &mut found)?,
            Geometry::Linear { horizontal, spans } => {
                let point = if *horizontal { x } else { y };
                let mut len = 0;
                let before = spans.partition_point(|span| span.start <= point);
                for span in spans[..before].iter().rev() {
                    if span.reach <= point {
                        break;
                    }
                    if span.end > point {
                        *found.get_mut(len)? = span.child;
                        len += 1;
                    }
                }
                len
            }
        };
        found[..len].sort_unstable_by(|a, b| b.cmp(a));
        Some(Candidates {
            found,
            next: 0,
            len,
            always: &self.always,
        })
    }
}

/// Child indices to visit, in descending order: the bounded candidates merged
/// with the children visited on every hit.
pub(crate) struct Candidates<'a> {
    found: [u32; MAX_CANDIDATES],
    next: usize,
    len: usize,
    always: &'a [u32],
}

impl Iterator for Candidates<'_> {
    type Item = usize;

    #[inline]
    fn next(&mut self) -> Option<usize> {
        let found = (self.next < self.len).then(|| self.found[self.next]);
        let always = self.always.last().copied();
        let child = match (found, always) {
            (Some(found), Some(always)) if always > found => {
                self.always = &self.always[..self.always.len() - 1];
                always
            }
            (Some(found), _) => {
                self.next += 1;
                found
            }
            (None, Some(always)) => {
                self.always = &self.always[..self.always.len() - 1];
                always
            }
            (None, None) => return None,
        };
        Some(child as usize)
    }
}
