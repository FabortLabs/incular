//! A main-axis index over the children of a long `Flex`, so a pointer hit
//! visits the few children under the pointer instead of every sibling.
//!
//! A child whose layout box contains every point it can be hit at is stored
//! as a span along the parent's main axis. Children that can take hits
//! outside that box (transformed, translated, positioned, layout builders)
//! are visited on every hit. Candidates are verified by the ordinary hit
//! walk, so the index only has to be conservative: spans are widened by a
//! small margin and any child it cannot place is visited.
//!
//! The index is built on the first hit after a change and dropped by
//! `WidgetTree::invalidate_child_hit_index` whenever a child moves,
//! resizes, changes kind in a way that affects hit testing, or the child list
//! changes.

/// Parents with fewer children are walked directly.
pub(crate) const MIN_INDEXED_CHILDREN: usize = 32;

/// Most span candidates one query keeps before falling back to the full
/// walk. Non-overlapping children give one or two.
const MAX_CANDIDATES: usize = 8;

/// The main-axis spans of one parent's children.
pub(crate) struct ChildHitIndex {
    horizontal: bool,
    /// Spans sorted by start.
    spans: Vec<Span>,
    /// Children visited on every hit, in ascending child order.
    always: Vec<u32>,
}

#[derive(Clone, Copy)]
struct Span {
    start: f32,
    end: f32,
    /// The largest `end` of this span and every span sorted before it.
    reach: f32,
    child: u32,
}

impl ChildHitIndex {
    /// Indexes children in child order. `None` marks a child that can be hit
    /// outside its layout box; otherwise `(start, size)` is its box along the
    /// main axis.
    pub(crate) fn build(
        horizontal: bool,
        children: impl ExactSizeIterator<Item = Option<(f32, f32)>>,
    ) -> Self {
        let mut index = Self {
            horizontal,
            spans: Vec::new(),
            always: Vec::new(),
        };
        index.rebuild(horizontal, children);
        index
    }

    /// Indexes `children` like [`Self::build`], reusing this index's buffers.
    pub(crate) fn rebuild(
        &mut self,
        horizontal: bool,
        children: impl ExactSizeIterator<Item = Option<(f32, f32)>>,
    ) {
        self.horizontal = horizontal;
        let Self { spans, always, .. } = self;
        spans.clear();
        always.clear();
        spans.reserve(children.len());
        for (child, extent) in children.enumerate() {
            let child = u32::try_from(child).expect("a parent has fewer than 2^32 children");
            match extent {
                Some((start, size)) if start.is_finite() && size.is_finite() => {
                    let end = start + size;
                    let margin = 1. + start.abs().max(end.abs()) * 1e-5;
                    spans.push(Span {
                        start: start - margin,
                        end: end + margin,
                        reach: 0.,
                        child,
                    });
                }
                _ => always.push(child),
            }
        }
        spans.sort_by(|a, b| a.start.total_cmp(&b.start));
        let mut reach = f32::NEG_INFINITY;
        for span in spans {
            reach = reach.max(span.end);
            span.reach = reach;
        }
    }

    /// Children that may be hit at `point` (in the children's coordinate
    /// space), last child first, or `None` when too many spans overlap the
    /// point and every child should be walked.
    pub(crate) fn candidates(&self, x: f32, y: f32) -> Option<Candidates<'_>> {
        let point = if self.horizontal { x } else { y };
        if !point.is_finite() {
            return None;
        }
        let mut found = [0; MAX_CANDIDATES];
        let mut len = 0;
        let before = self.spans.partition_point(|span| span.start <= point);
        for span in self.spans[..before].iter().rev() {
            if span.reach <= point {
                break;
            }
            if span.end > point {
                if len == MAX_CANDIDATES {
                    return None;
                }
                found[len] = span.child;
                len += 1;
            }
        }
        found[..len].sort_unstable_by(|a, b| b.cmp(a));
        Some(Candidates {
            found,
            next: 0,
            len,
            always: &self.always,
        })
    }
}

/// Child indices to visit, in descending order: the span candidates merged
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
