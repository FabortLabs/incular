//! Flutter widgets/binding_test.dart: application memory-pressure observers.
use std::{cell::RefCell, rc::Rc};

use incular_core::{Color, FlutterError, Size};
use incular_runtime::Application;
use incular_widgets::Widget;

fn fixture() -> Application {
    Application::new(|_| Widget::box_(Size::new(1., 1.), Color::WHITE)).unwrap()
}

#[test]
fn flutter_system_memory_pressure_reaches_registered_observers() {
    let app = fixture();
    let seen = Rc::new(RefCell::new(Vec::new()));
    let subscription = app.observe_memory_pressure({
        let seen = seen.clone();
        move || seen.borrow_mut().push("memory pressure")
    });
    let packet = br#"{"type":"memoryPressure"}"#;
    assert!(!app.handle_system_message("flutter/other", packet));
    assert!(!app.handle_system_message("flutter/system", b"{"));
    assert!(seen.borrow().is_empty());

    assert!(app.handle_system_message("flutter/system", packet));
    assert_eq!(seen.take(), ["memory pressure"]);
    drop(subscription);
    app.handle_memory_pressure();
    assert!(seen.borrow().is_empty());
}

#[test]
fn a_failing_memory_pressure_observer_reports_and_does_not_interrupt_dispatch() {
    let app = fixture();
    let log = Rc::new(RefCell::new(Vec::new()));
    let _failure = app.observe_memory_pressure({
        let log = log.clone();
        move || {
            log.borrow_mut().push("failing observer".to_owned());
            panic!("memory-pressure observer failed");
        }
    });
    let _following = app.observe_memory_pressure({
        let log = log.clone();
        move || log.borrow_mut().push("following observer".to_owned())
    });
    FlutterError::with_error_handler(
        {
            let log = log.clone();
            move |details| {
                log.borrow_mut().push(details.summary().as_str().to_owned());
            }
        },
        || app.handle_memory_pressure(),
    );
    assert_eq!(
        log.take(),
        [
            "failing observer",
            "memory-pressure observer failed",
            "following observer",
        ]
    );
}

#[test]
fn reentrant_registration_is_deferred_until_the_next_notification() {
    let app = Rc::new(fixture());
    let log = Rc::new(RefCell::new(Vec::new()));
    let registered = Rc::new(RefCell::new(None));
    let _earlier = app.observe_memory_pressure({
        let app = Rc::downgrade(&app);
        let log = log.clone();
        let registered = registered.clone();
        move || {
            log.borrow_mut().push("early");
            if registered.borrow().is_none() {
                let new_subscription = app.upgrade().unwrap().observe_memory_pressure({
                    let log = log.clone();
                    move || log.borrow_mut().push("late")
                });
                registered.replace(Some(new_subscription));
            }
        }
    });
    app.handle_memory_pressure();
    assert_eq!(log.take(), ["early"]);
    app.handle_memory_pressure();
    assert_eq!(log.take(), ["early", "late"]);
}
