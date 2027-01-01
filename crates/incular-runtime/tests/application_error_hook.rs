//! The hook follows the retained Application, not a call to run().
use incular_core::{FlutterError, FlutterErrorDetails};
use incular_runtime::Application;
use incular_widgets::SizedBox;
use std::{cell::RefCell, rc::Rc};

fn report() {
    FlutterError::report_error(&FlutterErrorDetails::new("test report"));
}

#[test]
fn replacing_or_dropping_a_live_app_does_not_leave_a_stale_handler() {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let hook = |tag| {
        let seen = seen.clone();
        move |_: &FlutterErrorDetails| seen.borrow_mut().push(tag)
    };
    FlutterError::with_error_presenter(hook("fallback"), || {
        let mut first = Application::new(|_| SizedBox::shrink().into())
            .unwrap()
            .on_error(hook("first"));
        let second = Application::new(|_| SizedBox::shrink().into())
            .unwrap()
            .on_error(hook("second"));
        report();
        first = first.on_error(hook("replacement"));
        report();
        drop(second); // out-of-order host teardown
        report();
        drop(first);
        report();
    });
    assert_eq!(
        *seen.borrow(),
        ["second", "replacement", "replacement", "fallback"]
    );
}

#[test]
fn scoped_handler_wins_then_application_hook_then_presenter() {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let hook = |tag| {
        let seen = seen.clone();
        move |_: &FlutterErrorDetails| seen.borrow_mut().push(tag)
    };
    FlutterError::with_error_presenter(hook("presenter"), || {
        let app = Application::new(|_| SizedBox::shrink().into())
            .unwrap()
            .on_error(hook("application"));
        // A temporary collector around one report must take precedence over
        // the app's lifetime hook, not be ignored or notify both handlers.
        FlutterError::with_error_handler(hook("scoped"), report);
        report();
        drop(app);
        report();
    });
    assert_eq!(*seen.borrow(), ["scoped", "application", "presenter"]);
}

#[test]
fn reports_before_initial_build_and_later_runtime_dispatch_once() {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let reports = seen.clone();
    let mut app = Application::with_error_handler(
        move |details| reports.borrow_mut().push(details.summary().to_string()),
        || {
            Application::new(|_| {
                report();
                SizedBox::shrink().into()
            })
        },
    )
    .unwrap();
    assert_eq!(seen.borrow().len(), 1);
    // Simulate a callback scheduled after the platform run wrapper returned.
    app.dispatcher().dispatch(|_| panic!("UI work failed"));
    app.process_runtime_work();
    assert_eq!(
        seen.borrow().len(),
        2,
        "a caught panic must be reported once"
    );
    assert!(seen.borrow()[1].contains("UI work failed"));
}

#[test]
fn timing_callback_failure_is_routed_once_even_with_local_observer() {
    let seen = Rc::new(RefCell::new(0));
    let count = seen.clone();
    let mut app = Application::new(|_| SizedBox::shrink().into())
        .unwrap()
        .on_error(move |_| *count.borrow_mut() += 1);
    let timing = app.frame_timing_callbacks();
    let _subscription = timing.add(|_| panic!("timing observer"));
    let local = Rc::new(RefCell::new(0));
    let count = local.clone();
    timing.set_error_handler(move |_| *count.borrow_mut() += 1);
    timing.report(&[]);
    assert_eq!(*seen.borrow(), 1);
    assert_eq!(*local.borrow(), 1);
}

#[test]
fn reentrant_report_uses_presenter_instead_of_calling_the_app_hook_twice() {
    let seen = Rc::new(RefCell::new(0));
    let counter = seen.clone();
    let fallback = Rc::new(RefCell::new(0));
    let count = fallback.clone();
    FlutterError::with_error_presenter(
        move |_| *count.borrow_mut() += 1,
        || {
            let _app = Application::new(|_| SizedBox::shrink().into())
                .unwrap()
                .on_error(move |_| {
                    *counter.borrow_mut() += 1;
                    report();
                });
            report();
        },
    );
    assert_eq!(*seen.borrow(), 1);
    assert_eq!(*fallback.borrow(), 1);
}

#[test]
fn direct_back_gesture_dispatch_reports_the_caught_panic_once() {
    use incular_widgets::{
        BackGestureEvent, BackGestureObserver, PredictiveBackEvent, SwipeEdge,
        add_shared_back_gesture_observer, dispatch_back_gesture,
    };
    struct Panics;
    impl BackGestureObserver for Panics {
        fn handle_start_back_gesture(&self, _: &PredictiveBackEvent) -> bool {
            panic!("back gesture observer failed");
        }
    }
    let seen = Rc::new(RefCell::new(Vec::new()));
    let reports = seen.clone();
    let _app = Application::new(|_| SizedBox::shrink().into())
        .unwrap()
        .on_error(move |details| reports.borrow_mut().push(details.summary().to_string()));
    let _observer = add_shared_back_gesture_observer(Rc::new(Panics));
    assert!(!dispatch_back_gesture(&BackGestureEvent::Start(
        PredictiveBackEvent::new(None, 0., SwipeEdge::Left)
    )));
    assert_eq!(seen.borrow().len(), 1);
    assert!(seen.borrow()[0].contains("back gesture observer failed"));
}
