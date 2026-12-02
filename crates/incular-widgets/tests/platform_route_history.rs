use std::{
    cell::{Cell, RefCell},
    future::poll_fn,
    rc::Rc,
    task::{Context, Poll, Waker},
};

use incular_platform::{
    FlutterPlatformMessenger,
    message_codecs::{JsonMethodCodec, MethodCall},
};
use incular_widgets::{
    PlatformRouteInformationProvider, RouteHistoryTask, RouteInformation, RouteInformationProvider,
    RouteInformationReportingType as Reporting, RouterError,
};
use serde_json::{Value, json};

type Calls = Rc<RefCell<Vec<MethodCall<Value>>>>;

#[derive(Clone)]
struct Messenger {
    calls: Calls,
    mode_ack: Rc<Cell<bool>>,
    route_ack: Rc<Cell<bool>>,
}

impl FlutterPlatformMessenger for Messenger {
    type Error = &'static str;

    async fn send_platform_message(
        &mut self,
        channel: &'static str,
        payload: Option<Vec<u8>>,
    ) -> Result<Option<Vec<u8>>, Self::Error> {
        assert_eq!(channel, "flutter/navigation");
        let call = JsonMethodCodec::decode_method_call(&payload.unwrap()).unwrap();
        let gate = match call.method.as_str() {
            "selectMultiEntryHistory" => &self.mode_ack,
            "routeInformationUpdated" => &self.route_ack,
            other => panic!("unexpected method: {other}"),
        };
        self.calls.borrow_mut().push(call);
        poll_fn(|_| {
            if gate.get() {
                Poll::Ready(())
            } else {
                Poll::Pending
            }
        })
        .await;
        Ok(None)
    }
}

struct Fixture {
    provider: PlatformRouteInformationProvider,
    messenger: Messenger,
    tasks: Rc<RefCell<Vec<RouteHistoryTask>>>,
    errors: Rc<RefCell<Vec<RouterError>>>,
}

impl Fixture {
    fn new(initial: &str, mode_ack: bool, route_ack: bool) -> Self {
        let messenger = Messenger {
            calls: Calls::default(),
            mode_ack: Rc::new(Cell::new(mode_ack)),
            route_ack: Rc::new(Cell::new(route_ack)),
        };
        let tasks = Rc::new(RefCell::new(Vec::new()));
        let errors = Rc::new(RefCell::new(Vec::new()));
        let provider = PlatformRouteInformationProvider::new(
            RouteInformation::from_uri(initial),
            "/",
            messenger.clone(),
            {
                let tasks = tasks.clone();
                move |task| tasks.borrow_mut().push(task)
            },
            {
                let errors = errors.clone();
                move |error| errors.borrow_mut().push(error)
            },
        );
        Self {
            provider,
            messenger,
            tasks,
            errors,
        }
    }

    fn report(&self, uri: &str, state: Value, kind: Reporting, replace: bool) {
        let route =
            RouteInformation::with_uri_state(uri, (!state.is_null()).then(|| state.clone()));
        self.provider
            .router_reports_new_route_information(route, kind)
            .unwrap();
        assert_eq!(
            self.messenger.calls.take(),
            [
                MethodCall {
                    method: "selectMultiEntryHistory".into(),
                    arguments: Value::Null,
                },
                MethodCall {
                    method: "routeInformationUpdated".into(),
                    arguments: json!({"uri": uri, "state": state, "replace": replace}),
                },
            ],
        );
        let value = self.provider.value();
        assert_eq!(value.uri(), uri);
        assert_eq!(value.state().cloned().unwrap_or_default(), state);
    }
}

#[test]
fn implicit_history_uses_replace_for_the_same_location_and_explicit_modes_win() {
    let fixture = Fixture::new("initial", true, true);
    fixture.report("a", json!(true), Reporting::None, false);
    fixture.report("a", json!(false), Reporting::None, true);
    fixture.report("b", json!(false), Reporting::Neglect, true);
    fixture.report("b", json!(false), Reporting::Navigate, false);
    assert!(fixture.tasks.borrow().is_empty());
    assert!(fixture.errors.borrow().is_empty());
}

#[test]
fn equivalent_query_sets_use_replace_but_keep_the_original_uri_spelling() {
    let fixture = Fixture::new("initial?a=ws/abcd", true, true);
    fixture.report("initial?a=ws/abcd", Value::Null, Reporting::None, false);
    fixture.report("initial?a=ws%2Fabcd", Value::Null, Reporting::None, true);
    fixture.report("initial?a=1&b=2", Value::Null, Reporting::None, false);
    fixture.report("initial?b=2&a=1", Value::Null, Reporting::None, true);
    fixture.report("initial?a=1&a=2", Value::Null, Reporting::None, false);
    fixture.report("initial?a=2&a=1", Value::Null, Reporting::None, true);
    // Unordered equality is a multiset comparison, not deduplication.
    fixture.report("initial?a=2&a=1&a=1", Value::Null, Reporting::None, false);
    fixture.report(
        "initial?a=2&a=1&a=1#new",
        Value::Null,
        Reporting::None,
        false,
    );
}

#[test]
fn route_update_starts_even_while_history_mode_acknowledgment_is_pending() {
    let fixture = Fixture::new("initial", false, false);
    fixture.report("fresh", json!({"state": 1}), Reporting::None, false);
    let mut task = fixture.tasks.borrow_mut().pop().unwrap();
    let mut cx = Context::from_waker(Waker::noop());
    fixture.messenger.route_ack.set(true);
    assert!(task.as_mut().poll(&mut cx).is_pending());
    fixture.messenger.mode_ack.set(true);
    assert!(task.as_mut().poll(&mut cx).is_ready());
    assert!(fixture.messenger.calls.borrow().is_empty());
    assert!(fixture.errors.borrow().is_empty());
}

#[test]
fn a_platform_push_updates_the_engine_baseline_and_only_notifies_current_listeners() {
    let fixture = Fixture::new("initial", true, true);
    let observations = Rc::new(RefCell::new(Vec::new()));
    assert!(!fixture.provider.accepts_platform_updates());
    let registration = fixture.provider.subscribe(Rc::new({
        let observations = observations.clone();
        move |route| observations.borrow_mut().push(route)
    }));
    assert!(fixture.provider.accepts_platform_updates());
    let pushed = RouteInformation::from_uri("platform");
    fixture
        .provider
        .set_platform_route_information(pushed.clone());
    assert_eq!(*observations.borrow(), [pushed]);
    assert!(fixture.messenger.calls.borrow().is_empty());
    fixture.report("platform", json!("state"), Reporting::None, true);
    assert_eq!(
        observations.borrow().len(),
        1,
        "reports do not echo to listeners"
    );
    drop(registration);
    assert!(!fixture.provider.accepts_platform_updates());
}

#[test]
#[cfg(debug_assertions)]
fn construction_and_final_release_report_exactly_one_allocation_lifetime() {
    use incular_core::memory::allocations::{MemoryAllocations, ObjectEventKind};
    let allocations = Rc::new(RefCell::new(Vec::new()));
    let _watch = MemoryAllocations::current().add_listener({
        let allocations = allocations.clone();
        move |event| {
            if event.class_name == "PlatformRouteInformationProvider" {
                allocations.borrow_mut().push(event);
            }
        }
    });
    let fixture = Fixture::new("http://google.com", true, true);
    let survivor = fixture.provider.clone();
    assert_eq!(allocations.borrow().len(), 1);
    drop(fixture);
    assert_eq!(allocations.borrow().len(), 1);
    drop(survivor);
    let events = allocations.borrow();
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].kind, ObjectEventKind::Created);
    assert_eq!(events[1].kind, ObjectEventKind::Disposed);
    assert_eq!(events[0].id, events[1].id);
}

/// route_notification_messages_test.dart:254.
#[test]
fn mounted_router_reports_initial_uri_and_delegate_uri_state_through_the_platform_channel() {
    use incular_animation::scheduler;
    use incular_config::Constraints;
    use incular_core::{Size, time::Instant};
    use incular_widgets::internal::{Key, WidgetTree};
    use incular_widgets::{
        BasicRouterDelegate, ClosureRouteInformationParser, Router, RouterDelegate, Text, Widget,
        WidgetsApp,
    };
    use std::{rc::Weak, time::Duration};

    let fixture = Fixture::new("initial", true, true);
    let delegate = Rc::new_cyclic(|weak: &Weak<BasicRouterDelegate<RouteInformation>>| {
        let weak = weak.clone();
        BasicRouterDelegate::new(move || {
            let route = weak
                .upgrade()
                .expect("fixture keeps the delegate alive")
                .current_configuration()
                .expect("route is set before its content builds");
            Widget::from(Text::new(route.uri())).with_key(route.uri())
        })
    });
    let parser = ClosureRouteInformationParser::new(
        |route: &RouteInformation| Ok(route.clone()),
        |route: &RouteInformation| Ok(route.clone()),
    );
    let router =
        Router::with_provider_parser((*delegate).clone(), fixture.provider.clone(), parser);
    let mut tree = WidgetTree::new();
    tree.mount(WidgetsApp::router(router).into()).unwrap();
    let viewport = Constraints::tight(Size::new(800., 600.));
    let expected = |uri: &str, state: Value| {
        [
            MethodCall {
                method: "selectMultiEntryHistory".into(),
                arguments: Value::Null,
            },
            MethodCall {
                method: "routeInformationUpdated".into(),
                arguments: json!({"uri": uri, "state": state, "replace": false}),
            },
        ]
    };

    let start = Instant::now();
    scheduler::begin_frame(start);
    tree.layout(viewport).unwrap();
    assert!(tree.element_with_key(&Key::from("initial")).is_some());
    assert!(fixture.messenger.calls.borrow().is_empty());
    scheduler::end_frame(start);
    assert_eq!(
        fixture.messenger.calls.take(),
        expected("initial", Value::Null)
    );

    delegate.set_configuration(RouteInformation::with_uri_state(
        "update",
        Some(json!("state")),
    ));
    let next = start + Duration::from_millis(16);
    scheduler::begin_frame(next);
    tree.layout(viewport).unwrap();
    assert!(tree.element_with_key(&Key::from("initial")).is_none());
    assert!(tree.element_with_key(&Key::from("update")).is_some());
    assert!(fixture.messenger.calls.borrow().is_empty());
    scheduler::end_frame(next);
    assert_eq!(
        fixture.messenger.calls.take(),
        expected("update", json!("state"))
    );
    assert!(fixture.tasks.borrow().is_empty());
    assert!(fixture.errors.borrow().is_empty());
}
