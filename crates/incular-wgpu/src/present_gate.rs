//! Lets a host finish a frame before the moment it may be seen.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// How long a frame is held when nobody opens the gate.
const HOLD_LIMIT: Duration = Duration::from_millis(100);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum State {
    #[default]
    Open,
    /// The next frame has to wait, and is not there yet.
    Armed,
    /// A finished frame waits to be presented.
    Holding,
}

/// Holds a finished frame back until its window is ready to show it.
///
/// Win32 announces a new window size before applying it. A host draws the
/// frame of that size on its compositor thread behind an armed gate, and opens
/// the gate as soon as the size applies. What remains between the two is only
/// the present, however long the frame took to draw.
///
/// Only a host that presents on another thread may arm a gate.
#[derive(Debug, Default)]
pub struct PresentGate {
    announcing: AtomicBool,
    state: Mutex<State>,
    changed: Condvar,
}

impl PresentGate {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn set(&self, next: State) {
        *self.state() = next;
        self.changed.notify_all();
    }

    /// Runs `report`, which tells the host a size that does not apply yet.
    /// A host that learns of it only later must not hold its frame.
    pub fn announce(&self, report: impl FnOnce()) {
        self.announcing.store(true, Ordering::Relaxed);
        report();
        self.announcing.store(false, Ordering::Relaxed);
    }

    /// Whether [`Self::announce`] is reporting a size right now.
    #[must_use]
    pub fn is_announcing(&self) -> bool {
        self.announcing.load(Ordering::Relaxed)
    }

    /// Holds the next frame that is ready to be presented.
    pub fn arm(&self) {
        self.set(State::Armed);
    }

    /// Presents a held frame now, and later ones without waiting.
    pub fn open(&self) {
        self.set(State::Open);
    }

    /// Whether a finished frame waits for [`Self::open`].
    #[must_use]
    pub fn is_holding(&self) -> bool {
        *self.state() == State::Holding
    }

    /// Waits until a finished frame is held. Returns `false` when the gate
    /// opened instead, or at the deadline.
    #[must_use]
    pub fn wait_until_holding(&self, deadline: Instant) -> bool {
        let left = deadline.saturating_duration_since(Instant::now());
        let (state, _) = self
            .changed
            .wait_timeout_while(self.state(), left, |state| *state == State::Armed)
            .unwrap_or_else(PoisonError::into_inner);
        *state == State::Holding
    }

    /// Called with a finished frame, right before it is presented. `start`
    /// tells the GPU to begin drawing it, which a present would do otherwise.
    pub(crate) fn pass(&self, start: impl FnOnce()) {
        let mut state = self.state();
        if *state != State::Armed {
            return;
        }
        start();
        *state = State::Holding;
        self.changed.notify_all();
        let (mut state, _) = self
            .changed
            .wait_timeout_while(state, HOLD_LIMIT, |state| *state == State::Holding)
            .unwrap_or_else(PoisonError::into_inner);
        *state = State::Open;
    }
}

#[cfg(test)]
#[path = "../tests/unit/present_gate.rs"]
mod tests;
