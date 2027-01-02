//! Monotonic, demand-driven animation admission shared by native and web hosts.

use incular_core::time::{Duration, Instant};
use incular_platform::FrameRatePreference;

/// Per-window animation cadence. No timers, allocation or global state;
/// a shell contributes the returned deadline to its existing event loop.
#[derive(Clone, Debug, Default)]
pub struct FramePacer {
    preference: FrameRatePreference,
    next: Option<Instant>,
}

impl FramePacer {
    #[must_use]
    pub fn new(preference: FrameRatePreference) -> Self {
        Self {
            preference,
            next: None,
        }
    }

    #[must_use]
    pub const fn preference(&self) -> FrameRatePreference {
        self.preference
    }

    pub fn set_preference(&mut self, preference: FrameRatePreference) {
        if self.preference != preference {
            self.preference = preference;
            self.reset();
        }
    }

    /// Forget the previous burst's phase (idle, hidden, new surface).
    pub fn reset(&mut self) {
        self.next = None;
    }

    /// The rate a mobile display API should be asked for while visible and
    /// interacting/animating. There is no native vote while idle or detached.
    #[must_use]
    pub const fn native_preference(
        &self,
        available: bool,
        visible: bool,
        continuing: bool,
        touched: bool,
    ) -> FrameRatePreference {
        if available && visible && (continuing || touched) {
            self.preference
        } else {
            FrameRatePreference::Automatic
        }
    }

    /// The next eligible animation frame, only while demand exists. An
    /// urgent frame is never deferred, and no deadline exists while idle.
    #[must_use]
    pub fn wait_until(&self, now: Instant, demand: bool, urgent: bool) -> Option<Instant> {
        if !demand || urgent {
            return None;
        }
        self.next.filter(|at| *at > now)
    }

    /// A frame was admitted. Advance from the scheduled phase, not a series
    /// of late callbacks; if we fell behind a whole period (or admitted an
    /// urgent early frame), start a new burst, never catch up in a loop.
    pub fn admitted(&mut self, now: Instant) {
        let rate = match self.preference {
            FrameRatePreference::Automatic => return,
            FrameRatePreference::AtMost(rate) | FrameRatePreference::Exactly(rate) => rate,
        };
        let period = Duration::from_nanos(1_000_000_000u64.div_ceil(u64::from(rate.hz())));
        self.next = Some(match self.next {
            Some(at) if at <= now && now.saturating_duration_since(at) < period => at + period,
            _ => now + period,
        });
    }
}
