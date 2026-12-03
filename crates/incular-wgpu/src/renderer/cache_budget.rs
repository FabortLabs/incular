//! The offscreen effect cache's byte budget, adapted to how the scene
//! reuses it.
//!
//! A fixed budget either wastes memory on a calm screen or thrashes on a
//! busy one: when more retained effects are visible than fit, the
//! least-recently-used eviction removes a texture that the very next frame
//! renders again, every frame. This budget grows when it sees that
//! happen and decays back to the base once the scene has been calm for a
//! while, so the cache settles at the size the screen actually reuses.

use incular_rendering::LayerId;

/// The budget a renderer starts with and decays back to.
pub(super) const BASE_BYTES: usize = 64 * 1024 * 1024;
/// The most the budget grows to, whatever the thrash.
const CEILING_BYTES: usize = 4 * BASE_BYTES;
/// A layer re-rendered within this many frames of its budget eviction
/// counts as thrash.
const THRASH_WINDOW_FRAMES: u64 = 4;
/// Frames without thrash before the budget steps back toward the base
/// (about ten seconds of continuous 60 Hz frames).
const DECAY_AFTER_FRAMES: u64 = 600;
/// Budget evictions remembered for the thrash check.
const RECENT: usize = 16;

pub(super) struct OffscreenBudget {
    bytes: usize,
    recent: [(Option<LayerId>, u64); RECENT],
    next: usize,
    calm_since: u64,
}

impl Default for OffscreenBudget {
    fn default() -> Self {
        Self {
            bytes: BASE_BYTES,
            recent: [(None, 0); RECENT],
            next: 0,
            calm_since: 0,
        }
    }
}

impl OffscreenBudget {
    /// The current budget.
    pub(super) const fn bytes(&self) -> usize {
        self.bytes
    }

    /// Records that `layer` was evicted only to fit the budget.
    pub(super) fn note_budget_eviction(&mut self, layer: LayerId, frame: u64) {
        self.recent[self.next] = (Some(layer), frame);
        self.next = (self.next + 1) % RECENT;
    }

    /// Settles one frame before eviction: grows the budget when a layer it
    /// recently evicted is cached again (`cached` says which are), decays it
    /// after a long calm. Returns whether it grew.
    pub(super) fn settle(&mut self, frame: u64, cached: impl Fn(LayerId) -> bool) -> bool {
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
            self.calm_since = frame;
            let grown = (self.bytes + self.bytes / 4).min(CEILING_BYTES);
            let grew = grown > self.bytes;
            self.bytes = grown;
            return grew;
        }
        if self.bytes > BASE_BYTES && frame.saturating_sub(self.calm_since) > DECAY_AFTER_FRAMES {
            self.calm_since = frame;
            self.bytes = (self.bytes - self.bytes / 8).max(BASE_BYTES);
        }
        false
    }

    /// Returns to the base budget, for idle trims and memory pressure.
    pub(super) fn reset(&mut self) {
        *self = Self::default();
    }
}
