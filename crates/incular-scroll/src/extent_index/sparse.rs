//! Fenwick prefixes for an unknown-count list: unmeasured slots are
//! arithmetic, not allocated. Work is proportional to actual measurements.
use incular_core::fast_hash::FastHashMap;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Default)]
struct MeasuredTotals {
    extent: f64,
    count: usize,
    odd: usize,
}

impl MeasuredTotals {
    fn add(&mut self, other: Self) {
        self.extent += other.extent;
        self.count += other.count;
        self.odd += other.odd;
    }

    fn extent_with_estimates(
        self,
        start: usize,
        end: usize,
        even_estimate: f32,
        odd_estimate: f32,
    ) -> f64 {
        let unmeasured_odd = (end / 2 - start / 2) - self.odd;
        let unmeasured_even = (end - start - self.count) - unmeasured_odd;
        self.extent
            + unmeasured_even as f64 * f64::from(even_estimate)
            + unmeasured_odd as f64 * f64::from(odd_estimate)
    }
}

#[derive(Clone)]
pub(super) struct SparseExtents {
    pub(super) len: usize,
    pub(super) measurements: BTreeMap<usize, f32>,
    /// Power-of-two prefix covering all measurements, saturating at usize::MAX.
    /// A provisional list can be billions of rows longer than this prefix.
    covered: usize,
    /// One-based Fenwick nodes. A missing node has no measured children.
    measured_totals: FastHashMap<usize, MeasuredTotals>,
}

impl SparseExtents {
    pub(super) fn new(len: usize) -> Self {
        Self {
            len,
            measurements: BTreeMap::new(),
            covered: 0,
            measured_totals: FastHashMap::default(),
        }
    }

    pub(super) fn set(&mut self, index: usize, next: Option<f32>) -> bool {
        if index >= self.len {
            return false;
        }
        let previous = self.measurements.get(&index).copied();
        if previous == next {
            return false;
        }
        if let Some(next) = next {
            self.measurements.insert(index, next);
        } else {
            self.measurements.remove(&index);
        }
        self.update_totals(index, previous, next);
        true
    }

    fn update_totals(&mut self, index: usize, previous: Option<f32>, next: Option<f32>) {
        let previous_extent = f64::from(previous.unwrap_or(0.));
        let next_extent = f64::from(next.unwrap_or(0.));
        let odd = usize::from(!index.is_multiple_of(2));
        let mut node = index + 1;
        if node > self.covered {
            let covered = node.checked_next_power_of_two().unwrap_or(usize::MAX);
            // Each new power-of-two ancestor covers the entire old tree.
            // Other new nodes contain only previously unmeasured rows.
            if let Some(total) = self.measured_totals.get(&self.covered).copied() {
                let mut root = self.covered;
                while root < covered
                    && let Some(parent) = root.checked_mul(2)
                {
                    self.measured_totals.insert(parent, total);
                    root = parent;
                }
            }
            self.covered = covered;
        }
        while node <= self.covered {
            let total = self.measured_totals.entry(node).or_default();
            total.extent += next_extent - previous_extent;
            if previous.is_none() {
                total.count += 1;
                total.odd += odd;
            } else if next.is_none() {
                total.count -= 1;
                total.odd -= odd;
                if total.count == 0 {
                    self.measured_totals.remove(&node);
                }
            }
            let Some(parent) = node.checked_add(node.isolate_lowest_one()) else {
                break;
            };
            node = parent;
        }
    }

    pub(super) fn offset(&self, end: usize, even: f32, odd: f32) -> f64 {
        let end = end.min(self.len);
        let mut cursor = end.min(self.covered);
        let mut totals = MeasuredTotals::default();
        while cursor != 0 {
            if let Some(total) = self.measured_totals.get(&cursor) {
                totals.add(*total);
            }
            cursor &= cursor - 1;
        }
        totals.extent_with_estimates(0, end, even, odd)
    }

    pub(super) fn index_at_offset(&self, target: f64, even: f32, odd: f32) -> usize {
        let mut index: usize = 0;
        let mut extent = 0.;
        let mut bit = 1usize << (usize::BITS - 1 - self.len.leading_zeros());
        while bit != 0 {
            if let Some(next) = index.checked_add(bit)
                && next <= self.len
            {
                // Beyond the covered prefix, only a block starting at zero
                // can contain measurements. Its sum is the root's sum.
                let totals = if next <= self.covered {
                    self.measured_totals.get(&next)
                } else if index == 0 {
                    self.measured_totals.get(&self.covered)
                } else {
                    None
                }
                .copied()
                .unwrap_or_default();
                let next_extent = extent + totals.extent_with_estimates(index, next, even, odd);
                if next_extent <= target {
                    index = next;
                    extent = next_extent;
                }
            }
            bit >>= 1;
        }
        index.min(self.len - 1)
    }

    /// Rare edits move only recorded rows, not the implicit unmeasured list.
    pub(super) fn remap(
        &mut self,
        len: usize,
        first_changed: usize,
        remap: impl Fn(usize) -> Option<usize>,
    ) {
        self.len = len;
        // Discovering a lazy list's end often trims billions of provisional
        // rows without moving a single measurement. The prefix tree depends
        // only on measured indices, so leave it intact in that case.
        if first_changed >= self.covered
            || self
                .measurements
                .last_key_value()
                .is_none_or(|(&last, _)| last < first_changed)
        {
            return;
        }
        let previous = std::mem::take(&mut self.measurements);
        self.measured_totals.clear();
        self.covered = 0;
        for (index, extent) in previous {
            if let Some(next) = remap(index) {
                self.set(next, Some(extent));
            }
        }
    }
}
