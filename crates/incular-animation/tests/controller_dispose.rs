//! `AnimationController.dispose` releases listeners, the ticker and pending
//! futures, as Flutter's `animation_controller_test.dart` dispose cases do.

use std::{
    cell::{Cell, RefCell},
    future::Future,
    panic::{AssertUnwindSafe, catch_unwind},
    pin::pin,
    rc::Rc,
    task::{Context, Poll, Waker},
    time::Duration,
};

use incular_animation::{AnimationController, TickerCanceled, scheduler};
use incular_core::time::Instant;

#[test]
fn controller_dispose_clears_both_value_and_status_listeners() {
    let controller = AnimationController::new(Duration::from_millis(100)).with_vsync();
    let value_calls = Rc::new(Cell::new(0));
    let status_calls = Rc::new(Cell::new(0));
    let value_capture = Rc::new(());
    let status_capture = Rc::new(());
    let weak_value = Rc::downgrade(&value_capture);
    let weak_status = Rc::downgrade(&status_capture);
    let value_id = controller.add_listener({
        let calls = value_calls.clone();
        move |_| {
            let _capture = &value_capture;
            calls.set(calls.get() + 1);
        }
    });
    let status_id = controller.add_status_listener({
        let calls = status_calls.clone();
        move |_| {
            let _capture = &status_capture;
            calls.set(calls.get() + 1);
        }
    });
    assert_eq!((value_calls.get(), status_calls.get()), (0, 0));

    // Jumping to the upper bound notifies one value and one status change.
    controller.set_value(1.0);
    assert_eq!((value_calls.get(), status_calls.get()), (1, 1));

    let retained = controller.clone();
    controller.dispose();
    assert!(retained.is_disposed());
    assert!(weak_value.upgrade().is_none() && weak_status.upgrade().is_none());
    assert!(!retained.remove_listener(value_id));
    assert!(!retained.remove_status_listener(status_id));
}

#[test]
fn controller_dispose_cancels_vsync_and_an_active_run_with_another_handle_alive() {
    let controller = AnimationController::new(Duration::from_millis(100)).with_vsync();
    let retained = controller.clone();
    let future = controller.forward_on_next_tick();
    let settled = Rc::new(Cell::new(0));
    future.when_complete_or_cancel({
        let settled = settled.clone();
        move || settled.set(settled.get() + 1)
    });
    assert!(retained.has_vsync() && retained.is_animating());
    assert_eq!(settled.get(), 0);

    controller.dispose();

    assert_eq!(settled.get(), 1);
    assert!(future.is_canceled());
    assert!(!retained.has_vsync());
    assert!(!retained.is_animating());
    assert!(!retained.tick(Instant::now()));
    assert!(catch_unwind(AssertUnwindSafe(|| retained.forward_on_next_tick())).is_err());
}

#[test]
fn controller_dispose_from_a_value_listener_stops_the_notification_snapshot() {
    let controller = AnimationController::new(Duration::from_millis(100));
    let calls = Rc::new(Cell::new(0));
    controller.add_listener({
        let controller = controller.clone();
        move |_| controller.dispose()
    });
    controller.add_listener({
        let calls = calls.clone();
        move |_| calls.set(calls.get() + 1)
    });
    let _subscription = controller.observe({
        let calls = calls.clone();
        move |_| calls.set(calls.get() + 1)
    });

    controller.set_value(0.5);

    assert!(controller.is_disposed());
    assert_eq!(controller.value(), 0.5);
    assert_eq!(calls.get(), 0);
}

#[test]
fn controller_dispose_leaves_a_single_line_debug_description() {
    let controller = AnimationController::new(Duration::from_millis(100)).with_vsync();
    controller.dispose();
    let line = format!("{controller:?}");
    assert_eq!(line.lines().count(), 1);
    assert!(line.starts_with("AnimationController {"));
    assert!(line.contains("disposed: true"));
    assert_eq!(controller.value(), 0.0);
}

#[test]
fn controller_dispose_resumes_a_waiter_only_when_the_executor_polls_again() {
    let controller = AnimationController::new(Duration::from_millis(100)).with_vsync();
    let log = RefCell::new(Vec::new());
    let mut task = pin!(async {
        log.borrow_mut().push("start");
        match controller.forward_on_next_tick().or_cancel().await {
            Ok(()) => log.borrow_mut().push("fail"),
            Err(TickerCanceled) => log.borrow_mut().push("caught"),
        }
        log.borrow_mut().push("end");
    });
    let mut context = Context::from_waker(Waker::noop());
    assert_eq!(task.as_mut().poll(&mut context), Poll::Pending);
    let now = Instant::now();
    for elapsed in [0, 50] {
        let at = now + Duration::from_millis(elapsed);
        scheduler::begin_frame(at);
        scheduler::end_frame(at);
        assert_eq!(task.as_mut().poll(&mut context), Poll::Pending);
        assert_eq!(&*log.borrow(), &["start"]);
    }
    assert_eq!(controller.value(), 0.5);

    controller.dispose();
    assert_eq!(&*log.borrow(), &["start"]);
    assert_eq!(task.as_mut().poll(&mut context), Poll::Ready(()));
    assert_eq!(&*log.borrow(), &["start", "caught", "end"]);
}
