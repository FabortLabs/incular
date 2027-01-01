//! How soon a lost GPU device is replaced.

use incular_core::time::{Duration, Instant};

/// Tells a device lost once, as when a driver restarts, from one that does
/// not last: that would otherwise be made again with every frame, for ever.
#[derive(Debug, Default)]
pub struct DeviceLosses {
    /// Devices that did not last, in a row.
    unstable: u32,
    last: Option<Instant>,
}

impl DeviceLosses {
    /// A device lost this soon after the one before did not last.
    const SOON: Duration = Duration::from_secs(10);

    /// Notes that the device was lost at `now`. `None` replaces it at once.
    /// Otherwise it did not last, and the next one waits for the returned
    /// time, which grows to a few seconds.
    pub fn note(&mut self, now: Instant) -> Option<Duration> {
        let soon = self
            .last
            .replace(now)
            .is_some_and(|last| now.saturating_duration_since(last) < Self::SOON);
        if !soon {
            self.unstable = 0;
            return None;
        }
        let delay = Duration::from_millis(100 << self.unstable.min(6));
        self.unstable = self.unstable.saturating_add(1);
        Some(delay)
    }
}
