//! Cache budgets that adapt to how the scene reuses them.
//!
//! A fixed budget either wastes memory on a calm screen or thrashes on a
//! busy one: when the working set is larger than the budget, the
//! least-recently-used eviction removes an entry that a frame or two later
//! is rebuilt, re-rasterized or re-uploaded, every frame. An
//! [`AdaptiveBudget`] grows when its owner sees that happen and decays back
//! to the base once the scene has been calm for a while, so each cache
//! settles at the size the screen actually reuses.
//!
//! Each owner decides what thrash means for it and in which unit the budget
//! counts: the offscreen cache in bytes, the glyph atlas in pages, and the
//! shared texture caches as a percentage of their configured limits.

use incular_rendering::LayerId;

/// How far a budget may grow, as a multiple of its base.
const CEILING_FACTOR: u64 = 4;
/// Frames without thrash before a budget steps back toward its base (about
/// ten seconds of continuous 60 Hz frames).
const DECAY_AFTER_FRAMES: u64 = 600;

/// A budget between a base and four times the base. Grows by a quarter on
/// each reported thrash and shrinks by an eighth after a long calm.
#[derive(Clone, Copy, Debug)]
pub(crate) struct AdaptiveBudget {
    base: u64,
    value: u64,
    calm_since: u64,
}

impl AdaptiveBudget {
    pub(crate) const fn new(base: u64) -> Self {
        Self {
            base,
            value: base,
            calm_since: 0,
        }
    }

    /// The current budget.
    pub(crate) const fn value(&self) -> u64 {
        self.value
    }

    /// Forget adaptive growth without changing the owner's configured limit.
    pub(crate) fn reset(&mut self) {
        self.rebase(self.base);
    }

    /// Grows after thrash seen at `frame`. Returns whether it grew; a
    /// budget at its ceiling, or with a zero base, stays.
    pub(crate) fn grow(&mut self, frame: u64) -> bool {
        self.calm_since = frame;
        let ceiling = self.base.saturating_mul(CEILING_FACTOR);
        let grown = self
            .value
            .saturating_add((self.value / 4).max(1))
            .min(ceiling);
        let grew = grown > self.value;
        self.value = grown;
        grew
    }

    /// Steps back toward the base after a long calm. Returns whether it
    /// shrank, so the owner can trim to the smaller budget.
    pub(crate) fn decay(&mut self, frame: u64) -> bool {
        if self.value <= self.base || frame.saturating_sub(self.calm_since) <= DECAY_AFTER_FRAMES {
            return false;
        }
        self.calm_since = frame;
        self.value = self
            .value
            .saturating_sub((self.value / 8).max(1))
            .max(self.base);
        true
    }

    /// Replaces the base and returns to it, for an explicit limit or
    /// memory pressure.
    pub(crate) fn rebase(&mut self, base: u64) {
        *self = Self::new(base);
    }
}

/// The offscreen cache's byte budget a renderer starts with and decays
/// back to.
pub(crate) const OFFSCREEN_BASE_BYTES: u64 = 64 * 1024 * 1024;
/// A layer re-rendered within this many frames of its budget eviction
/// counts as thrash.
const THRASH_WINDOW_FRAMES: u64 = 4;
/// Budget evictions remembered for the thrash check.
const RECENT: usize = 16;

/// The offscreen effect cache's byte budget. Thrash is a layer cached
/// again within a few frames of being evicted to fit the budget.
pub(crate) struct OffscreenBudget {
    budget: AdaptiveBudget,
    recent: [(Option<LayerId>, u64); RECENT],
    next: usize,
}

impl Default for OffscreenBudget {
    fn default() -> Self {
        Self {
            budget: AdaptiveBudget::new(OFFSCREEN_BASE_BYTES),
            recent: [(None, 0); RECENT],
            next: 0,
        }
    }
}

impl OffscreenBudget {
    /// The current budget.
    pub(crate) fn bytes(&self) -> usize {
        usize::try_from(self.budget.value()).unwrap_or(usize::MAX)
    }

    /// Records that `layer` was evicted only to fit the budget.
    pub(crate) fn note_budget_eviction(&mut self, layer: LayerId, frame: u64) {
        self.recent[self.next] = (Some(layer), frame);
        self.next = (self.next + 1) % RECENT;
    }

    /// Settles one frame before eviction: grows the budget when a layer it
    /// recently evicted is cached again (`cached` says which are), decays it
    /// after a long calm. Returns whether it grew.
    pub(crate) fn settle(&mut self, frame: u64, cached: impl Fn(LayerId) -> bool) -> bool {
        let mut returned = false;
        for (slot, evicted_at) in &mut self.recent {
            let Some(layer) = *slot else { continue };
            if frame.saturating_sub(*evicted_at) > THRASH_WINDOW_FRAMES {
                *slot = None;
            } else if cached(layer) {
                returned = true;
                *slot = None;
            }
        }
        if returned {
            return self.budget.grow(frame);
        }
        self.budget.decay(frame);
        false
    }

    /// Returns to the base budget, for idle trims and memory pressure.
    pub(crate) fn reset(&mut self) {
        *self = Self::default();
    }
}
