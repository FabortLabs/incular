//! Behavioral companions for Flutter's incoming route binding.
use std::{
    cell::RefCell,
    future::{poll_fn, ready},
    rc::Rc,
    task::Poll,
};

use incular_core::{Color, FlutterError, Size};
use incular_platform::message_codecs::{JsonMethodCodec, MethodCall};
use incular_runtime::Application;
use incular_widgets::{RouteInformation, Widget};
use serde_json::{Value, json};

fn fixture() -> Application {
    Application::new(|_| Widget::box_(Size::new(1., 1.), Color::WHITE)).unwrap()
}

fn send(app: &Application, method: &str, args: Value) -> bool {
    let packet = JsonMethodCodec::encode_method_call(&MethodCall {
        method: method.into(),
        arguments: args,
    })
    .unwrap();
    let reply =
        pollster::block_on(app.handle_flutter_route_push_message("flutter/navigation", &packet))
            .unwrap()
            .unwrap();
    JsonMethodCodec::decode_envelope(&reply)
        .unwrap()
        .as_bool()
        .unwrap()
}

#[test]
fn legacy_route_is_delivered_for_both_incoming_methods() {
    let app = fixture();
    let routes = Rc::new(RefCell::new(Vec::new()));
    let subscription = app.observe_flutter_named_route({
        let routes = routes.clone();
        move |route| {
            routes.borrow_mut().push(route);
            ready(true)
        }
    });
    assert!(send(&app, "pushRoute", json!("testRouteName")));
    for location in [
        "testRouteName",
        "http://hostname",
        "http://hostname/abc?def=123&def=456#789",
    ] {
        assert!(send(
            &app,
            "pushRouteInformation",
            json!({"location": location, "state": "state", "restorationData": {"test": "config"}}),
        ));
    }
    assert_eq!(
        routes.take(),
        [
            "testRouteName",
            "testRouteName",
            "/",
            "/abc?def=123&def=456#789"
        ]
    );
    drop(subscription);
    assert!(!send(&app, "pushRoute", json!("unhandled")));
    assert!(routes.borrow().is_empty());
}

#[test]
fn route_information_retains_full_uri_and_nullable_state() {
    let app = fixture();
    let routes = Rc::new(RefCell::new(Vec::new()));
    let _subscription = app.observe_flutter_route_information({
        let routes = routes.clone();
        move |route| {
            routes.borrow_mut().push(route);
            ready(true)
        }
    });
    let absolute = "http://hostname/abc?def=123&def=456#789";
    for (location, state) in [
        ("testRouteName", json!("state")),
        (absolute, json!("state")),
        ("testRouteName", Value::Null),
    ] {
        assert!(send(
            &app,
            "pushRouteInformation",
            json!({"location": location, "state": state})
        ));
    }
    let values = routes.take();
    assert_eq!(values[0].uri(), "testRouteName");
    assert_eq!(values[0].state(), Some(&json!("state")));
    assert_eq!(values[1].uri(), absolute);
    assert_eq!(values[1].location(), "/abc?def=123&def=456#789");
    assert_eq!(values[1].state(), Some(&json!("state")));
    assert_eq!(values[2].uri(), "testRouteName");
    assert_eq!(values[2].state(), None);
    for value in values {
        assert_eq!(
            RouteInformation::from_json(&value.to_json()).unwrap(),
            value
        );
    }
}

#[test]
fn both_platform_push_methods_report_false_without_a_handler() {
    let app = fixture();
    assert!(!send(
        &app,
        "pushRouteInformation",
        json!({"location": "testRouteName", "state": null})
    ));
    assert!(!send(&app, "pushRoute", json!("testRouteName")));
}

#[test]
fn a_later_observer_is_not_swallowed_by_a_failing_async_observer() {
    let app = fixture();
    let log = Rc::new(RefCell::new(Vec::new()));
    let _failure = app.observe_flutter_route_information(|_| async {
        panic!("route observer failed");
    });
    let _following = app.observe_flutter_route_information({
        let log = log.clone();
        move |route| {
            log.borrow_mut().push(route.uri().to_owned());
            ready(false)
        }
    });
    FlutterError::with_error_handler(
        {
            let log = log.clone();
            move |details| log.borrow_mut().push(details.summary().as_str().to_owned())
        },
        || {
            assert!(!send(
                &app,
                "pushRouteInformation",
                json!({"location": "testRouteName", "state": "state"})
            ))
        },
    );
    assert_eq!(log.take(), ["route observer failed", "testRouteName"]);
}

#[test]
fn dispatch_awaits_each_observer_and_stops_after_the_first_claim() {
    let app = fixture();
    let order = Rc::new(RefCell::new(Vec::new()));
    let _first = app.observe_flutter_route_information({
        let order = order.clone();
        move |_| {
            let mut yielded = false;
            let order = order.clone();
            poll_fn(move |cx| {
                if std::mem::replace(&mut yielded, true) {
                    order.borrow_mut().push("first finished");
                    Poll::Ready(false)
                } else {
                    order.borrow_mut().push("first started");
                    cx.waker().wake_by_ref();
                    Poll::Pending
                }
            })
        }
    });
    let _second = app.observe_flutter_route_information({
        let order = order.clone();
        move |_| {
            order.borrow_mut().push("second claimed");
            ready(true)
        }
    });
    let _never = app.observe_flutter_route_information({
        let order = order.clone();
        move |_| {
            order.borrow_mut().push("unexpected");
            ready(false)
        }
    });
    assert!(send(&app, "pushRoute", json!("testRouteName")));
    assert_eq!(
        order.take(),
        ["first started", "first finished", "second claimed"]
    );
}

#[test]
fn platform_uri_and_legacy_route_keep_their_distinct_escaping_rules() {
    let app = fixture();
    let routes = Rc::new(RefCell::new(Vec::new()));
    let _subscription = app.observe_flutter_route_information({
        let routes = routes.clone();
        move |route| {
            routes.borrow_mut().push(route);
            ready(true)
        }
    });
    for (input, uri, path) in [
        ("http://hostname", "http://hostname", "/"),
        ("testRouteName", "testRouteName", "testRouteName"),
        (
            "http://hostname/a%20b%2Fc?x=1&y=two+words&x=3&empty#frag%20ment",
            "http://hostname/a%20b%2Fc?x=1&y=two+words&x=3&empty#frag%20ment",
            "/a b/c?x=1&x=3&y=two+words&empty#frag ment",
        ),
        (
            "//hostname/next?x=%2F%2B",
            "//hostname/next?x=%2F%2B",
            "/next?x=/+",
        ),
        (
            "https://EXAMPLE.com/a/../b?unreserved=%7e#",
            "https://example.com/b?unreserved=~#",
            "/b?unreserved=~",
        ),
        ("?key=two%20words", "?key=two%20words", "/?key=two+words"),
        ("../relative?x=1", "../relative?x=1", "../relative?x=1"),
    ] {
        assert!(send(&app, "pushRoute", json!(input)));
        let observations = routes.take();
        assert_eq!(observations.len(), 1);
        assert_eq!(observations[0].uri(), uri, "{input}");
        assert_eq!(observations[0].location(), path, "{input}");
    }
}

#[test]
fn a_flutter_push_updates_the_retained_router_through_its_provider() {
    use incular_config::Constraints;
    use incular_core::time::Instant;
    use incular_widgets::{
        BasicRouterDelegate, ClosureRouteInformationParser, MemoryRouteInformationProvider,
        RouteInformationProvider, Router, Text, WidgetsApp,
    };

    let provider = MemoryRouteInformationProvider::new("/before");
    let content = Rc::new(RefCell::new(String::new()));
    let delegate = BasicRouterDelegate::new({
        let content = content.clone();
        move || Text::new(content.borrow().clone()).into()
    });
    delegate.on_set_new_route_path(move |route: RouteInformation| {
        *content.borrow_mut() = route.location().to_owned();
        Ok(())
    });
    let mut app = Application::new({
        let provider = provider.clone();
        move |_| {
            WidgetsApp::router(Router::with_provider_parser(
                delegate.clone(),
                provider.clone(),
                ClosureRouteInformationParser::new(
                    |route| Ok(route.clone()),
                    |route: &RouteInformation| Ok(route.clone()),
                ),
            ))
            .into()
        }
    })
    .unwrap();
    let _bridge = app.bridge_flutter_route_information(Rc::new(provider.clone()));
    let window = app.primary_window();
    let _semantics = app.ensure_semantics(window).unwrap();
    let frame = |app: &mut Application| {
        app.run_window_frame_at(
            window,
            Constraints::tight(Size::new(500., 80.)),
            Instant::now(),
        )
        .unwrap()
        .unwrap();
    };
    frame(&mut app);
    assert!(app.debug_dump_semantics().contains("/before"));
    assert!(send(
        &app,
        "pushRouteInformation",
        json!({"location": "https://hostname/after?x=1#section", "state": {"value": 2}}),
    ));
    assert_eq!(provider.value().uri(), "https://hostname/after?x=1#section");
    assert_eq!(provider.value().state(), Some(&json!({"value": 2})));
    frame(&mut app);
    let painted = app.debug_dump_semantics();
    assert!(!painted.contains("/before"));
    assert!(painted.contains("/after?x=1#section"));
}

#[test]
fn the_platform_provider_renders_both_push_methods_and_clears_stale_state() {
    use incular_config::Constraints;
    use incular_core::time::Instant;
    use incular_widgets::{
        BasicRouterDelegate, ClosureRouteInformationParser, Column, MemoryRouteInformationProvider,
        RouteInformationProvider, Router, Text, WidgetsApp,
    };

    let initial = RouteInformation::from_platform_uri("initial".into(), "initial".into(), None);
    let provider = Rc::new(MemoryRouteInformationProvider::new(initial));
    let current = Rc::new(RefCell::new(None::<RouteInformation>));
    let delegate = BasicRouterDelegate::new({
        let current = current.clone();
        move || {
            let route = current.borrow();
            let route = route
                .as_ref()
                .expect("the initial route parsed synchronously");
            let mut children: Vec<Widget> = vec![Text::new(route.uri()).into()];
            if let Some(state) = route.state().and_then(Value::as_str) {
                children.push(Text::new(state).into());
            }
            Column::new(children).into()
        }
    });
    delegate.on_set_new_route_path(move |route| {
        current.replace(Some(route));
        Ok(())
    });
    let mut app = Application::new({
        let provider = (*provider).clone();
        move |_| {
            WidgetsApp::router(Router::with_provider_parser(
                delegate.clone(),
                provider.clone(),
                ClosureRouteInformationParser::new(
                    |route| Ok(route.clone()),
                    |route: &RouteInformation| Ok(route.clone()),
                ),
            ))
            .into()
        }
    })
    .unwrap();
    let _registration = app.bridge_flutter_route_information(provider.clone());
    let window = app.primary_window();
    let _semantics = app.ensure_semantics(window).unwrap();
    let draw = |app: &mut Application| {
        app.run_window_frame_at(
            window,
            Constraints::tight(Size::new(500., 80.)),
            Instant::now(),
        )
        .unwrap()
        .unwrap();
        app.debug_dump_semantics()
    };

    assert!(draw(&mut app).contains("initial"));
    assert!(send(
        &app,
        "pushRouteInformation",
        json!({"location": "testRouteName", "state": "state"}),
    ));
    let route = provider.value();
    assert_eq!(route.uri(), "testRouteName");
    assert_eq!(route.state(), Some(&json!("state")));
    let painted = draw(&mut app);
    assert!(!painted.contains("initial"));
    assert!(painted.contains("testRouteName"));
    assert!(painted.contains("state"));

    assert!(send(&app, "pushRoute", json!("newTestRouteName")));
    assert_eq!(provider.value().uri(), "newTestRouteName");
    assert_eq!(provider.value().state(), None);
    let painted = draw(&mut app);
    assert!(painted.contains("newTestRouteName"));
    assert!(!painted.contains("testRouteName"));
    assert!(!painted.contains("state"));
}

#[test]
fn a_platform_history_bridge_only_claims_incoming_routes_while_the_provider_has_listeners() {
    use incular_platform::FlutterPlatformMessenger;
    use incular_widgets::{PlatformRouteInformationProvider, RouteInformationProvider};

    #[derive(Clone)]
    struct NoHistoryReport;
    impl FlutterPlatformMessenger for NoHistoryReport {
        type Error = &'static str;

        async fn send_platform_message(
            &mut self,
            _: &'static str,
            _: Option<Vec<u8>>,
        ) -> Result<Option<Vec<u8>>, Self::Error> {
            panic!("receiving an incoming route must not itself report history")
        }
    }

    let app = fixture();
    let provider = Rc::new(PlatformRouteInformationProvider::new(
        RouteInformation::from_uri("initial"),
        "/",
        NoHistoryReport,
        |_| panic!("no deferred platform call was expected"),
        |error| panic!("{error}"),
    ));
    let _bridge = app.bridge_flutter_route_information(provider.clone());
    assert!(!send(&app, "pushRoute", json!("before")));
    assert_eq!(provider.value().uri(), "initial");

    let observations = Rc::new(RefCell::new(Vec::new()));
    let listener = provider.subscribe(Rc::new({
        let observations = observations.clone();
        move |route| observations.borrow_mut().push(route)
    }));
    assert!(send(&app, "pushRoute", json!("mounted")));
    assert_eq!(provider.value().uri(), "mounted");
    assert_eq!(
        *observations.borrow(),
        [RouteInformation::from_uri("mounted")]
    );

    drop(listener);
    assert!(!send(&app, "pushRoute", json!("after")));
    assert_eq!(provider.value().uri(), "mounted");
    assert_eq!(observations.borrow().len(), 1);
}

#[test]
fn route_registration_inside_a_pending_callback_waits_for_the_next_push() {
    let app = fixture();
    let observers = app.flutter_route_observers();
    let log = Rc::new(RefCell::new(Vec::new()));
    let late = Rc::new(RefCell::new(None));
    let early = observers.observe({
        let observers = observers.clone();
        let log = log.clone();
        let late = late.clone();
        move |route| {
            let observers = observers.clone();
            let log = log.clone();
            let late = late.clone();
            let mut yielded = false;
            poll_fn(move |context| {
                if !std::mem::replace(&mut yielded, true) {
                    context.waker().wake_by_ref();
                    return Poll::Pending;
                }
                log.borrow_mut()
                    .push(("early", route.location().to_owned()));
                if late.borrow().is_none() {
                    let log = log.clone();
                    late.replace(Some(observers.observe(move |route| {
                        log.borrow_mut().push(("late", route.location().to_owned()));
                        ready(true)
                    })));
                }
                Poll::Ready(false)
            })
        }
    });
    assert!(!send(&app, "pushRoute", json!("/first")));
    assert_eq!(log.take(), [("early", "/first".to_owned())]);
    assert!(send(
        &app,
        "pushRouteInformation",
        json!({"location": "/next"})
    ));
    assert_eq!(
        log.take(),
        [("early", "/next".to_owned()), ("late", "/next".to_owned())]
    );
    drop(early);
    drop(late.take());
    assert!(!send(&app, "pushRoute", json!("/after")));
    assert!(log.borrow().is_empty());
}

#[test]
fn removing_a_route_observer_excludes_it_from_new_but_not_pending_pushes() {
    use std::{
        cell::Cell,
        future::Future,
        pin::pin,
        task::{Context, Waker},
    };

    let app = fixture();
    let released = Rc::new(Cell::new(false));
    let _early = app.observe_flutter_named_route({
        let released = released.clone();
        move |path| {
            let released = released.clone();
            poll_fn(move |_| {
                if path == "/first" && !released.get() {
                    Poll::Pending
                } else {
                    Poll::Ready(false)
                }
            })
        }
    });
    let claimed = Rc::new(RefCell::new(Vec::new()));
    let later = app.observe_flutter_named_route({
        let claimed = claimed.clone();
        move |path| {
            claimed.borrow_mut().push(path);
            ready(true)
        }
    });

    let first = JsonMethodCodec::encode_method_call(&MethodCall {
        method: "pushRoute".into(),
        arguments: json!("/first"),
    })
    .unwrap();
    let mut pending = pin!(app.handle_flutter_route_push_message("flutter/navigation", &first));
    let mut context = Context::from_waker(Waker::noop());
    assert!(pending.as_mut().poll(&mut context).is_pending());

    drop(later);
    assert!(!send(&app, "pushRoute", json!("/second")));
    assert!(claimed.borrow().is_empty());

    released.set(true);
    let reply = pollster::block_on(pending).unwrap().unwrap();
    assert_eq!(
        JsonMethodCodec::decode_envelope(&reply).unwrap(),
        json!(true)
    );
    assert_eq!(*claimed.borrow(), ["/first"]);
    assert!(!send(&app, "pushRoute", json!("/third")));
    assert_eq!(*claimed.borrow(), ["/first"]);
}
