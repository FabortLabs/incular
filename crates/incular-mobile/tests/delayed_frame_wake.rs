//! The mobile host's single cancellable frame deadline.

use std::sync::Arc;

use incular_mobile::DelayedFrameWake;
use incular_runtime::{RuntimeWake, TokioHandle};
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
