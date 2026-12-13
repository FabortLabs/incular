//! Engine exit queries reach the mounted application's observer scope.
use std::{cell::RefCell, future::ready, rc::Rc};

use incular_core::{Color, FlutterError, Size};
use incular_platform::{
    AppExitResponse,
    message_codecs::{JsonMethodCodec, MethodCall},
};
use incular_runtime::Application;
use incular_widgets::Widget;
use serde_json::{Value, json};

fn fixture() -> Application {
    Application::new(|_| Widget::box_(Size::new(1., 1.), Color::WHITE)).unwrap()
}

fn packet(method: &str) -> Vec<u8> {
    JsonMethodCodec::encode_method_call(&MethodCall {
        method: method.into(),
        arguments: Value::Null,
    })
    .unwrap()
}

fn request(app: &Application) -> Value {
    let reply = pollster::block_on(
        app.handle_flutter_app_exit_message("flutter/platform", &packet("System.requestAppExit")),
    )
    .unwrap()
    .unwrap();
    JsonMethodCodec::decode_envelope(&reply).unwrap()
}

#[test]
fn a_failing_exit_observer_reports_once_before_the_following_observer() {
    let app = fixture();
    let observers = app.flutter_app_exit_observers();
    let trace = Rc::new(RefCell::new(Vec::new()));
    let _failure = observers.add_observer({
        let trace = trace.clone();
        move || {
            let trace = trace.clone();
            async move {
                trace.borrow_mut().push("first".to_owned());
                panic!("application exit observer failed");
            }
        }
    });
    let _following = observers.add_observer({
        let trace = trace.clone();
        move || {
            trace.borrow_mut().push("following".to_owned());
            ready(AppExitResponse::Exit)
        }
    });
    FlutterError::with_error_handler(
        {
            let trace = trace.clone();
            move |details| {
                trace
                    .borrow_mut()
                    .push(details.summary().as_str().to_owned())
            }
        },
        || assert_eq!(request(&app), json!({"response": "exit"})),
    );
    assert_eq!(
        trace.take(),
        ["first", "application exit observer failed", "following"]
    );
    assert!(!app.should_exit(), "the host owns process shutdown");
}

#[test]
fn observers_can_cancel_and_all_later_listeners_are_still_consulted() {
    let app = fixture();
    let observers = app.flutter_app_exit_observers();
    let trace = Rc::new(RefCell::new(Vec::new()));
    let first = observers.add_observer({
        let trace = trace.clone();
        move || {
            trace.borrow_mut().push("cancel");
            ready(AppExitResponse::Cancel)
        }
    });
    let _last = observers.add_observer({
        let trace = trace.clone();
        move || {
            trace.borrow_mut().push("exit");
            ready(AppExitResponse::Exit)
        }
    });
    assert_eq!(request(&app), json!({"response": "cancel"}));
    assert_eq!(trace.take(), ["cancel", "exit"]);
    drop(first);
    assert_eq!(request(&app), json!({"response": "exit"}));
    assert_eq!(trace.take(), ["exit"]);
    assert!(!app.should_exit());
}

#[test]
fn unrelated_platform_calls_are_not_consumed_and_the_default_is_exit() {
    let app = fixture();
    assert_eq!(request(&app), json!({"response": "exit"}));
    assert!(pollster::block_on(app.handle_flutter_app_exit_message(
        "flutter/platform",
        &packet("SystemNavigator.pop"),
    ))
    .unwrap()
    .is_none());
    assert!(
        pollster::block_on(app.handle_flutter_app_exit_message(
            "different/channel",
            &packet("System.requestAppExit"),
        ))
        .unwrap()
        .is_none()
    );
    assert!(!app.should_exit());
}

#[test]
fn registering_during_an_exit_query_cannot_change_that_querys_snapshot() {
    let app = fixture();
    let observers = app.flutter_app_exit_observers();
    let log = Rc::new(RefCell::new(Vec::new()));
    let late = Rc::new(RefCell::new(None));
    let early = observers.add_observer({
        let observers = observers.clone();
        let log = log.clone();
        let late = late.clone();
        move || {
            let observers = observers.clone();
            let log = log.clone();
            let late = late.clone();
            async move {
                log.borrow_mut().push("early");
                if late.borrow().is_none() {
                    let log = log.clone();
                    late.replace(Some(observers.add_observer(move || {
                        log.borrow_mut().push("late");
                        ready(AppExitResponse::Cancel)
                    })));
                }
                AppExitResponse::Exit
            }
        }
    });
    assert_eq!(request(&app), json!({"response": "exit"}));
    assert_eq!(log.take(), ["early"]);
    assert_eq!(request(&app), json!({"response": "cancel"}));
    assert_eq!(log.take(), ["early", "late"]);
    drop(early);
    drop(late.take());
    assert_eq!(request(&app), json!({"response": "exit"}));
    assert!(log.borrow().is_empty());
}
