//! Ordered free byte intervals of one page. All allocations in a page
//! have the same stride, so splitting never needs alignment padding.
use std::ops::Range;

pub(super) struct FreeRanges(Vec<Range<u32>>);

impl FreeRanges {
    pub(super) fn new(size: u32) -> Self {
        Self(std::iter::once(0..size).collect())
    }

    pub(super) fn largest(&self) -> u32 {
        self.0.iter().map(|r| r.end - r.start).max().unwrap_or(0)
    }

    pub(super) fn take(&mut self, size: u32) -> Range<u32> {
        let i = self
            .0
            .iter()
            .position(|r| r.end - r.start >= size)
            .expect("page fits");
        let range = &mut self.0[i];
        let start = range.start;
        range.start += size;
        if range.start == range.end {
            self.0.remove(i);
        }
        start..start + size
    }

    pub(super) fn release(&mut self, mut range: Range<u32>) {
        let i = self.0.partition_point(|r| r.start < range.start);
        if let Some(next) = self.0.get(i) {
            debug_assert!(range.end <= next.start);
            if range.end == next.start {
                range.end = self.0.remove(i).end;
            }
        }
        if i > 0 {
            let prev = &mut self.0[i - 1];
            debug_assert!(prev.end <= range.start);
            if prev.end == range.start {
                prev.end = range.end;
                return;
            }
        }
        self.0.insert(i, range);
    }
}
