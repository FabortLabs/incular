//! A single cancellable deadline for mobile hosts without a timed looper.

use std::sync::Arc;

use incular_core::time::Instant;
use incular_runtime::{RuntimeWake, TokioHandle};
use tokio::task::JoinHandle;

/// One cancellable timer that wakes the runtime at the next frame deadline,
/// for hosts whose main looper has no timed wake.
pub struct DelayedFrameWake {
    wake: Arc<dyn RuntimeWake>,
    pending: Option<(Instant, JoinHandle<()>)>,
}

impl DelayedFrameWake {
    /// A timer that calls `wake` when an armed deadline passes.
    #[must_use]
    pub fn new(wake: Arc<dyn RuntimeWake>) -> Self {
        Self {
            wake,
            pending: None,
        }
    }

    /// Keep only the current deadline armed. An already dispatched wake
    /// still checks the current surface and demand on the main thread.
    pub fn sync(&mut self, deadline: Option<Instant>, handle: impl FnOnce() -> TokioHandle) {
        if self
            .pending
            .as_ref()
            .is_some_and(|(at, task)| Some(*at) == deadline && !task.is_finished())
        {
            return;
        }
        self.cancel();
        if let Some(at) = deadline {
            let wake = self.wake.clone();
            let task = handle().spawn(async move {
                tokio::time::sleep_until(tokio::time::Instant::from_std(at)).await;
                wake.wake();
            });
            self.pending = Some((at, task));
        }
    }

    fn cancel(&mut self) {
        if let Some((_, task)) = self.pending.take() {
            task.abort();
        }
    }
}

impl Drop for DelayedFrameWake {
    fn drop(&mut self) {
        self.cancel();
    }
}
