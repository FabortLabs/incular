//! Monotonic and wall-clock time values that work on every Incular target.
//!
//! On native targets these are exactly [`std::time`]'s types, so values
//! created through either path are interchangeable. On `wasm32` browser
//! targets, where `std::time::Instant::now` panics, they are backed by the
//! browser's `performance.now()` and `Date.now()` clocks.

use std::{cell::Cell, marker::PhantomData, rc::Rc};

pub use web_time::{Duration, Instant, SystemTime, SystemTimeError, UNIX_EPOCH};

thread_local! {
    static MANUAL_TIME: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// The time that animations, gestures and frames on this thread go by:
/// [`Instant::now`], unless a [`ManualClock`] holds it.
///
/// Read this instead of `Instant::now()` for anything that decides what a
/// frame shows. Measure how long work takes with `Instant::now()`.
#[must_use]
pub fn now() -> Instant {
    MANUAL_TIME.get().unwrap_or_else(Instant::now)
}

/// Holds [`now`] still on this thread until it is dropped, so a test decides
/// how much time passes between two frames.
///
/// Timers of the async runtime and work on other threads keep real time.
#[derive(Debug)]
pub struct ManualClock {
    previous: Option<Instant>,
    /// The clock belongs to the thread that made it.
    _thread: PhantomData<Rc<()>>,
}

impl ManualClock {
    /// Stops this thread's clock at the time it shows.
    #[must_use = "the clock runs again when this is dropped"]
    pub fn start() -> Self {
        Self::at(now())
    }

    /// Stops this thread's clock at `time`.
    #[must_use = "the clock runs again when this is dropped"]
    pub fn at(time: Instant) -> Self {
        let previous = MANUAL_TIME.replace(Some(time));
        Self {
            previous,
            _thread: PhantomData,
        }
    }

    /// Moves this thread's clock forward.
    pub fn advance(&self, by: Duration) {
        MANUAL_TIME.set(Some(now() + by));
    }
}

impl Drop for ManualClock {
    fn drop(&mut self) {
        MANUAL_TIME.set(self.previous);
    }
}

/// A signed duration could not be interpolated because its result was not
/// finite.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NonFiniteDurationInterpolation;

impl std::fmt::Display for NonFiniteDurationInterpolation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("signed duration interpolation produced a non-finite value")
    }
}

impl std::error::Error for NonFiniteDurationInterpolation {}

/// Flutter's `lerpDuration` for signed microseconds. The factor is not
/// clamped. Half-microseconds are rounded away from zero, and finite results
/// beyond the signed range saturate. The endpoint difference wraps as it
/// does with native Dart's signed integers.
///
/// # Errors
/// Returns [`NonFiniteDurationInterpolation`] when the intermediate value
/// is NaN or infinite.
pub fn lerp_duration_micros(
    start_micros: i64,
    end_micros: i64,
    factor: f64,
) -> Result<i64, NonFiniteDurationInterpolation> {
    let delta_micros = end_micros.wrapping_sub(start_micros);
    let micros = start_micros as f64 + delta_micros as f64 * factor;
    if micros.is_finite() {
        Ok(micros.round() as i64)
    } else {
        Err(NonFiniteDurationInterpolation)
    }
}
