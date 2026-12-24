//! Diagnostic, allocation, and dispatch comparisons for AppLifecycleListener.
use std::{
    cell::{Cell, RefCell},
    future::{Future, ready},
    rc::Rc,
    task::{Context, Poll, Waker},
};

use incular_platform::{
    AppExitResponse, AppLifecycleBinding, AppLifecycleListener, AppLifecycleListenerOptions,
    AppLifecycleState as State, FlutterJsonMethodResult, message_codecs::MethodCall,
};
use serde_json::{Value, json};

#[test]
fn default_listener_debug_description_has_a_binding_but_no_callbacks() {
    let mut binding = AppLifecycleBinding::default();
    let mut listener =
        AppLifecycleListener::new(&mut binding, AppLifecycleListenerOptions::default());
    let expected = "AppLifecycleListener(binding: <AppLifecycleBinding>)";
    assert_eq!(listener.to_string(), expected);
    assert_eq!(format!("{listener:?}"), expected);
    assert!(listener.dispose());
    assert!(!listener.dispose());
}

#[test]
fn configured_diagnostics_describe_only_live_state_and_exit_handlers() {
    let mut binding = AppLifecycleBinding::default();
    let states = Rc::new(RefCell::new(Vec::new()));
    binding.transition_to(State::Detached);
    let mut listener = AppLifecycleListener::new(
        &mut binding,
        AppLifecycleListenerOptions {
            on_state_change: Some(Box::new({
                let states = states.clone();
                move |state| states.borrow_mut().push(state)
            })),
            on_exit_requested: Some(Box::new(|| Box::pin(ready(AppExitResponse::Cancel)))),
            ..Default::default()
        },
    );
    assert_eq!(
        listener.to_string(),
        "AppLifecycleListener(binding: <AppLifecycleBinding>, onStateChange, onExitRequested)"
    );
    assert!(
        states.borrow().is_empty(),
        "binding's initial state is not replayed"
    );
    binding.transition_to(State::Inactive);
    assert_eq!(*states.borrow(), [State::Resumed, State::Inactive]);
    assert_eq!(exit_response(&binding), json!({"response": "cancel"}));

    assert!(listener.dispose());
    binding.transition_to(State::Hidden);
    assert_eq!(*states.borrow(), [State::Resumed, State::Inactive]);
    assert_eq!(exit_response(&binding), json!({"response": "exit"}));
}

fn exit_response(binding: &AppLifecycleBinding) -> Value {
    let call = MethodCall {
        method: "System.requestAppExit".into(),
        arguments: Value::Null,
    };
    let mut request =
        std::pin::pin!(binding.handle_app_exit_request(&call, |_| panic!("unexpected failure")));
    let Poll::Ready(Some(FlutterJsonMethodResult::Success(response))) = request
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()))
    else {
        panic!("the immediately available exit decision is required");
    };
    response
}

#[test]
fn a_specific_callback_precedes_the_generic_state_callback() {
    let mut binding = AppLifecycleBinding::default();
    let delivered = Rc::new(RefCell::new(Vec::new()));
    let _listener = AppLifecycleListener::new(
        &mut binding,
        AppLifecycleListenerOptions {
            on_resume: Some(Box::new({
                let delivered = delivered.clone();
                move || delivered.borrow_mut().push("resume".into())
            })),
            on_state_change: Some(Box::new({
                let delivered = delivered.clone();
                move |state| delivered.borrow_mut().push(state.to_string())
            })),
            ..Default::default()
        },
    );
    binding.transition_to(State::Resumed);
    binding.reset_state();
    binding.transition_to(State::Resumed);
    assert_eq!(*delivered.borrow(), ["resume", "AppLifecycleState.resumed"]);
}

#[test]
fn dropping_a_later_listener_during_dispatch_skips_it_and_releases_captures() {
    let mut binding = AppLifecycleBinding::default();
    let late = Rc::new(RefCell::new(None::<AppLifecycleListener>));
    binding.add_observer({
        let late = late.clone();
        move |_| drop(late.borrow_mut().take())
    });
    let captures = Rc::new(Cell::new(0));
    let weak = Rc::downgrade(&captures);
    let listener = AppLifecycleListener::new(
        &mut binding,
        AppLifecycleListenerOptions {
            on_state_change: Some(Box::new(move |_| {
                captures.set(captures.get() + 1);
                panic!("removed listener must not run")
            })),
            ..Default::default()
        },
    );
    late.replace(Some(listener));
    assert!(weak.upgrade().is_some());
    binding.transition_to(State::Inactive);
    assert!(late.borrow().is_none());
    assert!(weak.upgrade().is_none());
}

#[cfg(debug_assertions)]
#[test]
fn listener_reports_exactly_one_creation_and_disposal_with_the_same_id() {
    use incular_core::memory::allocations::{MemoryAllocations, ObjectEventKind};

    let mut binding = AppLifecycleBinding::default();
    let before_observer =
        AppLifecycleListener::new(&mut binding, AppLifecycleListenerOptions::default());
    let records = Rc::new(RefCell::new(Vec::new()));
    let _observe = MemoryAllocations::current().add_listener({
        let records = records.clone();
        move |event| {
            if event.class_name == "AppLifecycleListener" {
                records.borrow_mut().push(event);
            }
        }
    });
    let mut listener =
        AppLifecycleListener::new(&mut binding, AppLifecycleListenerOptions::default());
    assert!(listener.dispose());
    assert!(!listener.dispose());
    drop(listener);
    {
        let items = records.borrow();
        let [created, disposed] = items.as_slice() else {
            panic!("expected an allocation pair: {items:?}");
        };
        assert_eq!(created.id, disposed.id);
        assert_eq!(created.library, "widgets");
        assert_eq!(created.kind, ObjectEventKind::Created);
        assert_eq!(disposed.kind, ObjectEventKind::Disposed);
    }
    drop(before_observer);
    let items = records.borrow();
    assert_eq!(items.len(), 3);
    assert_eq!(items[2].kind, ObjectEventKind::Disposed);
    assert_ne!(items[0].id, items[2].id);
}
