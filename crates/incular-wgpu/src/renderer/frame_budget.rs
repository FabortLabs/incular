//! Deadline and per-renderer cost model for work after the visible frame.
use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Scheduling of speculative work **after** the visible frame. The deadline
/// includes time spent in the UI and compositor queue. It never cancels or
/// delays the visible draw. The renderer yields between units of work, not
/// inside one rasterization or the upload of masks already admitted.
#[derive(Clone, Copy, Debug)]
pub struct PrefetchBudget<'a> {
    deadline: Option<Instant>,
    queued: Option<&'a AtomicUsize>,
    input: Option<(&'a AtomicUsize, usize)>,
}

impl<'a> PrefetchBudget<'a> {
    /// Allow speculation only until this instant. An expired deadline
    /// disables it for this frame, without losing the pending cursor.
    #[must_use]
    pub const fn until(deadline: Instant) -> Self {
        Self {
            deadline: Some(deadline),
            queued: None,
            input: None,
        }
    }

    /// Yield as soon as another visible frame is waiting on this compositor.
    /// The count excludes the frame currently being rendered.
    #[must_use]
    pub const fn yield_to(self, queued: &'a AtomicUsize) -> Self {
        PrefetchBudget {
            input: self.input,
            deadline: self.deadline,
            queued: Some(queued),
        }
    }

    pub(super) fn for_surface(native: bool) -> Self {
        // Direct native callers without a host clock assume 60 Hz.
        // Offline headless rendering has no refresh deadline.
        Self {
            deadline: native.then(|| Instant::now() + Duration::from_millis(16)),
            queued: None,
            input: None,
        }
    }

    /// Stop optional work on an input or visible redraw newer than this
    /// submission, including while the next scene is still being built.
    #[must_use]
    pub const fn yield_on_change(mut self, generation: &'a AtomicUsize, submitted: usize) -> Self {
        self.input = Some((generation, submitted));
        self
    }

    #[cfg(not(any(incular_d3d11, target_arch = "wasm32")))]
    pub(super) const fn deadline(self) -> Option<Instant> {
        self.deadline
    }

    fn interrupted(self) -> bool {
        self.queued.is_some_and(|v| v.load(Ordering::Relaxed) != 0)
            || self
                .input
                .is_some_and(|(v, initial)| v.load(Ordering::Relaxed) != initial)
    }

    pub(super) fn admits(self, cost: Duration) -> bool {
        !self.interrupted()
            && self
                .deadline
                .is_none_or(|end| fits(Instant::now(), end, cost))
    }
}

fn fits(now: Instant, end: Instant, cost: Duration) -> bool {
    end.saturating_duration_since(now) > cost
}

/// One cooperative unit. Charging the flush separately keeps time for the
/// one non-cancellable tail of a group of successful mask admissions.
#[derive(Clone, Copy, Debug)]
pub(super) enum Work {
    Raster,
    Flush,
    Image,
    Trim,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Lane {
    Culled,
    Pictures,
    Images,
    Staging,
}

/// Local to a renderer, not a device: surfaces may have different rhythms.
/// Never add redraw demand or keep copies of speculative scene resources.
pub(super) struct Planner {
    estimates: [Duration; 4],
    first: usize,
}

impl Default for Planner {
    fn default() -> Self {
        Self {
            estimates: [100, 100, 200, 50].map(Duration::from_micros),
            first: 0,
        }
    }
}

impl Planner {
    pub(super) fn order(&mut self) -> [Lane; 4] {
        // With spare time but no new samples, decay a cold outlier back
        // toward the initial estimate. Otherwise one slow driver call can
        // starve its class forever on a high refresh rate display.
        for (cost, cold) in self.estimates.iter_mut().zip(Self::default().estimates) {
            if *cost > cold {
                *cost = (*cost - *cost / 16).max(cold);
            }
        }
        let mut lanes = [Lane::Culled, Lane::Pictures, Lane::Images, Lane::Staging];
        lanes.rotate_left(self.first);
        self.first = (self.first + 1) % lanes.len();
        lanes
    }

    pub(super) fn cost(&self, work: Work) -> Duration {
        self.estimates[work as usize]
    }

    pub(super) fn glyph_cost(&self) -> Duration {
        self.cost(Work::Raster) + self.cost(Work::Flush)
    }

    /// React immediately to spikes but decay toward cheaper measurements
    /// gradually. Never let a cold driver stall permanently lock out work.
    /// A zero sample is possible on browsers with reduced timer precision.
    pub(super) fn record(&mut self, work: Work, elapsed: Duration) {
        let estimate = &mut self.estimates[work as usize];
        let sample = elapsed.clamp(Duration::from_micros(5), Duration::from_millis(2));
        *estimate = sample.max((*estimate * 3 + sample) / 4);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn admission_charges_flush_and_recovers_after_a_cold_spike() {
        let now = Instant::now();
        let us = Duration::from_micros;
        let mut p = Planner::default();
        assert!(!fits(now, now + us(200), p.glyph_cost()));
        assert!(fits(now, now + us(201), p.glyph_cost()));
        p.record(Work::Flush, us(500));
        assert!(!fits(now, now + us(599), p.glyph_cost()));
        assert!(fits(now, now + us(599), p.cost(Work::Image)));
        p.record(Work::Image, us(800));
        p.record(Work::Image, us(400));
        assert_eq!(p.cost(Work::Image), us(700));
        p.record(Work::Raster, Duration::from_secs(10));
        assert_eq!(p.glyph_cost(), us(2500));
        for _ in 0..64 {
            p.order();
        }
        assert!(fits(now, now + us(201), p.glyph_cost()));
        assert!(!fits(now, now, Duration::ZERO));
        p.record(Work::Trim, Duration::ZERO);
        assert!(p.cost(Work::Trim) > Duration::ZERO);
    }

    #[test]
    fn one_unit_of_slack_per_turn_does_not_starve_any_lane() {
        let mut p = Planner::default();
        let mut firsts = Vec::new();
        let us = Duration::from_micros;
        let mut now = Instant::now();
        for _ in 0..8 {
            let end = now + us(201);
            for lane in p.order() {
                if !fits(now, end, us(200)) {
                    break;
                }
                firsts.push(lane);
                now += us(200);
            }
        }
        assert_eq!(
            firsts,
            [Lane::Culled, Lane::Pictures, Lane::Images, Lane::Staging].repeat(2)
        );
    }

    #[test]
    fn pressure_is_rechecked_between_admissions_even_without_another_submission() {
        let input = AtomicUsize::new(3);
        let queued = AtomicUsize::new(0);
        let slot = PrefetchBudget::for_surface(false)
            .yield_to(&queued)
            .yield_on_change(&input, 3);
        assert!(slot.admits(Duration::ZERO));
        queued.store(1, Ordering::Relaxed);
        assert!(!slot.admits(Duration::ZERO));
        queued.store(0, Ordering::Relaxed);
        input.fetch_add(1, Ordering::Relaxed);
        assert!(!slot.admits(Duration::ZERO));
        assert!(slot.yield_on_change(&input, 4).admits(Duration::ZERO));
    }
}
