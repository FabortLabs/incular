//! What drawing one picture may cost.

use std::cell::Cell;

/// The budget of a picture, for time and memory alike. A unit is about the
/// time of a comparison, or of reading a character.
///
/// Everything whose size a file decides is paid from it, and the weights
/// below come from measurements, so that no part can ask for more than about
/// a second. Limits on single things don't add up to that: `<use>` repeats
/// each of them. Detailed maps and drawings use a small part.
const BUDGET: usize = 192_000_000;

/// Going to a child of an element, whether it is drawn or not.
pub(crate) const CHILD: usize = 16;
/// Finding out how an element looks, besides reading its attributes.
pub(crate) const ELEMENT: usize = 128;
/// Reading one declaration of a style sheet, besides its value.
pub(crate) const DECLARATION: usize = 32;
/// A shape for the renderer, which takes about 5 KB to draw.
pub(crate) const SHAPE: f64 = 2_200.;
/// A segment of its outline.
pub(crate) const SEGMENT: f64 = 128.;
/// What a curve costs besides, times the square root of its length in
/// logical pixels.
pub(crate) const CURVE: f64 = 24.;
/// Copying a paint command into the list around it.
pub(crate) const COMMAND: usize = 8;
/// Measuring a segment, finding where a dash ends on it, or outlining its
/// stroke.
pub(crate) const MEASURE: usize = 512;
/// A place where a filled outline crosses itself, which the renderer has to
/// find.
pub(crate) const CROSSING: usize = 1_024;
/// The same where outlines are combined, and what combining them costs at
/// least.
pub(crate) const COMBINED_CROSSING: usize = 32_768;
/// Copying a stop of a gradient.
pub(crate) const STOP: usize = 32;
/// An offscreen layer.
pub(crate) const LAYER: usize = 256_000;

/// What is left for the shapes themselves once combined outlines, and then
/// layers, aren't paid any more. A picture shows most without them.
pub(crate) const KEPT_BY_COMBINING: usize = BUDGET / 2;
pub(crate) const KEPT_BY_LAYERS: usize = BUDGET / 8 * 3;

/// For handing on what was drawn before the budget ran out.
const FINISHING: usize = BUDGET / 4;

pub(crate) struct Work {
    left: Cell<usize>,
    finishing: Cell<usize>,
}

impl Default for Work {
    fn default() -> Self {
        Self {
            left: Cell::new(BUDGET),
            finishing: Cell::new(FINISHING),
        }
    }
}

impl Work {
    /// Whether there was enough left for `units`. Nothing is once there
    /// wasn't, so that the picture ends there.
    pub(crate) fn take(&self, units: usize) -> bool {
        let left = self.left.get().checked_sub(units);
        self.left.set(left.unwrap_or(0));
        left.is_some()
    }

    /// [`Self::take`] for what is drawn already.
    pub(crate) fn take_to_finish(&self, units: usize) -> bool {
        self.take(units) || {
            let left = self.finishing.get().checked_sub(units);
            self.finishing.set(left.unwrap_or(0));
            left.is_some()
        }
    }

    /// Takes `units` for something that can be left out, if `kept` stays.
    pub(crate) fn take_above(&self, kept: usize, units: usize) -> bool {
        let left = self.left.get().checked_sub(units);
        let left = left.filter(|left| *left >= kept);
        if let Some(left) = left {
            self.left.set(left);
        }
        left.is_some()
    }

    pub(crate) fn is_used_up(&self) -> bool {
        self.left.get() == 0
    }
}
