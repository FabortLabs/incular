//! What drawing one picture may cost.

use std::cell::Cell;

/// A budget for time. A unit is about a comparison, or a character read.
///
/// Limits on elements don't bound the work alone: a rule with thousands of
/// selectors is tried on every element, and `<use>` reads the attributes of
/// an element again each time. Detailed maps and drawings use a small part.
const MAX_WORK: usize = 128_000_000;

pub(crate) struct Work(Cell<usize>);

impl Default for Work {
    fn default() -> Self {
        Self(Cell::new(MAX_WORK))
    }
}

impl Work {
    /// Whether there was enough left for `units`. Nothing is once there
    /// wasn't, so that the picture ends there.
    pub(crate) fn take(&self, units: usize) -> bool {
        let left = self.0.get().checked_sub(units);
        self.0.set(left.unwrap_or(0));
        left.is_some()
    }

    pub(crate) fn is_used_up(&self) -> bool {
        self.0.get() == 0
    }
}
