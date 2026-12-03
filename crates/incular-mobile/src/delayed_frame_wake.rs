//! A single cancellable deadline for mobile hosts without a timed looper.

use std::sync::Arc;

use incular_core::time::Instant;
use incular_runtime::{RuntimeWake, TokioHandle};
use tokio::task::JoinHandle;

pub(crate) struct DelayedFrameWake {
    wake: Arc<dyn RuntimeWake>,
    pending: Option<(Instant, JoinHandle<()>)>,
}

impl DelayedFrameWake {
    pub(crate) fn new(wake: Arc<dyn RuntimeWake>) -> Self {
        Self {
            wake,
            pending: None,
        }
    }

    /// Keep only the current deadline armed. An already dispatched wake
    /// still checks the current surface and demand on the main thread.
    pub(crate) fn sync(&mut self, deadline: Option<Instant>, handle: impl FnOnce() -> TokioHandle) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        sync::atomic::{AtomicUsize, Ordering},
        time::Duration,
    };
    use tokio::time::{Instant as TokioInstant, advance};

    #[derive(Default)]
    struct CountingWake(AtomicUsize);

    impl RuntimeWake for CountingWake {
        fn wake(&self) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }

    #[test]
    fn stagnant_deadline_sleeps_then_wakes_once() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .start_paused(true)
            .build()
            .unwrap();
        runtime.block_on(async {
            let wake = Arc::new(CountingWake::default());
            let mut timer = DelayedFrameWake::new(wake.clone());
            let start = TokioInstant::now();
            let deadline = (start + Duration::from_millis(600)).into_std();
            timer.sync(Some(deadline), TokioHandle::current);
            timer.sync(Some(deadline), || panic!("unchanged deadline replaced"));
            tokio::task::yield_now().await;
            advance(Duration::from_millis(599)).await;
            tokio::task::yield_now().await;
            assert_eq!(wake.0.load(Ordering::Relaxed), 0);
            advance(Duration::from_millis(1)).await;
            tokio::task::yield_now().await;
            assert_eq!(wake.0.load(Ordering::Relaxed), 1);
            timer.sync(None, || panic!("empty deadline allocated a timer"));
            advance(Duration::from_secs(1)).await;
            tokio::task::yield_now().await;
            assert_eq!(wake.0.load(Ordering::Relaxed), 1);
        });
    }

    #[test]
    fn replaced_cancelled_and_dropped_deadlines_do_not_wake() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .start_paused(true)
            .build()
            .unwrap();
        runtime.block_on(async {
            let wake = Arc::new(CountingWake::default());
            let mut timer = DelayedFrameWake::new(wake.clone());
            let start = TokioInstant::now();
            let at = |ms| Some((start + Duration::from_millis(ms)).into_std());
            timer.sync(at(100), TokioHandle::current);
            tokio::task::yield_now().await;
            timer.sync(at(300), TokioHandle::current);
            tokio::task::yield_now().await;
            advance(Duration::from_millis(150)).await;
            tokio::task::yield_now().await;
            assert_eq!(wake.0.load(Ordering::Relaxed), 0);
            timer.sync(at(200), TokioHandle::current);
            tokio::task::yield_now().await;
            advance(Duration::from_millis(50)).await;
            tokio::task::yield_now().await;
            assert_eq!(wake.0.load(Ordering::Relaxed), 1);
            timer.sync(at(400), TokioHandle::current);
            tokio::task::yield_now().await;
            timer.sync(None, || panic!("cancellation allocated a timer"));
            timer.sync(at(500), TokioHandle::current);
            tokio::task::yield_now().await;
            drop(timer);
            advance(Duration::from_millis(350)).await;
            tokio::task::yield_now().await;
            assert_eq!(wake.0.load(Ordering::Relaxed), 1);
        });
    }
}
