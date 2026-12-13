use std::{cell::Cell, time::Duration};

use futures_core::stream::FusedStream;
use futures_util::{FutureExt, StreamExt};
use incular_animation::AnimationController;
use incular_core::time::Instant;

#[test]
fn ticker_future_composes_as_a_future_and_one_completion_stream() {
    let executor = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap();
    executor.block_on(async {
        let controller = AnimationController::new(Duration::from_millis(100));
        let clock = Instant::now();
        let future = controller.forward(clock);
        let mut stream = future.as_stream();
        assert!(!stream.is_terminated());
        assert!(stream.next().now_or_never().is_none());

        let _ = controller.tick(clock + Duration::from_millis(200));
        assert_eq!(stream.next().await, Some(()));
        assert!(stream.is_terminated());
        assert_eq!(stream.next().await, None);
        assert!(future.or_cancel().await.is_ok());
        assert!(future.clone().then(|()| async { true }).await);
        let called = Cell::new(false);
        future.clone().inspect(|()| called.set(true)).await;
        assert!(called.get());
        assert!(
            tokio::time::timeout(Duration::from_secs(5), future)
                .await
                .is_ok()
        );

        // A bare canceled run stays pending even through the stream,
        // without swallowing or_cancel's explicit cancellation.
        let future = controller.reverse(clock + Duration::from_millis(210));
        let mut stream = future.as_stream();
        controller.stop();
        assert!(future.or_cancel().await.is_err());
        assert!(!stream.is_terminated());
        assert!(
            tokio::time::timeout(Duration::ZERO, stream.next())
                .await
                .is_err()
        );
        assert!(!stream.is_terminated());
    });
}

#[test]
fn successful_stop_can_start_a_new_run_from_its_completion_callback() {
    use std::{cell::RefCell, rc::Rc};

    let controller = AnimationController::new(Duration::from_millis(100)).with_vsync();
    let now = Instant::now();
    let midpoint = now + Duration::from_millis(50);
    let forward = controller.forward(now);
    controller.tick(midpoint);
    assert_eq!(controller.value(), 0.5);
    let next = Rc::new(RefCell::new(None));
    forward.when_complete({
        let controller = controller.clone();
        let next = next.clone();
        move || {
            assert!(!controller.is_active());
            let reverse = controller.reverse(midpoint);
            next.borrow_mut().replace(reverse);
        }
    });

    controller.stop_with_canceled(false);
    let reverse = next
        .borrow_mut()
        .take()
        .expect("completion started the reverse");
    assert!(forward.is_complete());
    assert!(reverse.is_pending());
    assert!(controller.is_active());
    controller.tick(midpoint + Duration::from_millis(25));
    assert_eq!(controller.value(), 0.25);
    controller.stop();
    assert!(reverse.is_canceled());
    assert!(forward.is_complete());
}
