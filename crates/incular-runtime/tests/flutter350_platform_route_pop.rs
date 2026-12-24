//! Flutter-compatible pop messages and unawaited native host fallback.
use std::{
    cell::{Cell, RefCell},
    future::poll_fn,
    rc::Rc,
    task::{Context, Poll, Waker},
};

use incular_config::Constraints;
use incular_core::{Color, FlutterError, Size, time::Instant};
use incular_platform::{
    FlutterPlatformMessenger, WindowOptions,
    message_codecs::{JsonMethodCodec, MethodCall, PlatformException},
};
use incular_runtime::{Application, FlutterNavigationTask};
use incular_widgets::{BasicRouterDelegate, Router, Text, Widget, WidgetsApp};
use serde_json::{Value, json};

type Calls = Rc<RefCell<Vec<(&'static str, MethodCall<Value>)>>>;

struct Messenger {
    calls: Calls,
    reply_ready: Rc<Cell<bool>>,
    fails: bool,
}

impl FlutterPlatformMessenger for Messenger {
    type Error = &'static str;

    async fn send_platform_message(
        &mut self,
        channel: &'static str,
        payload: Option<Vec<u8>>,
    ) -> Result<Option<Vec<u8>>, Self::Error> {
        let call = JsonMethodCodec::decode_method_call(&payload.unwrap()).unwrap();
        self.calls.borrow_mut().push((channel, call));
        poll_fn(|_| {
            if self.reply_ready.get() {
                Poll::Ready(())
            } else {
                Poll::Pending
            }
        })
        .await;
        let reply = if self.fails {
            JsonMethodCodec::encode_error_envelope(&PlatformException {
                code: "error".into(),
                message: Some("Platform error".into()),
                details: Value::Null,
                stacktrace: None,
            })
            .unwrap()
        } else {
            JsonMethodCodec::encode_success_envelope(&Value::Null).unwrap()
        };
        Ok(Some(reply))
    }
}

fn fixture() -> Application {
    Application::new(|_| Widget::box_(Size::new(1., 1.), Color::WHITE)).unwrap()
}

fn pop_packet() -> Vec<u8> {
    JsonMethodCodec::encode_method_call(&MethodCall {
        method: "popRoute".into(),
        arguments: Value::Null,
    })
    .unwrap()
}

fn assert_host_pop(calls: &Calls) {
    assert_eq!(
        calls.borrow().as_slice(),
        [(
            "flutter/platform",
            MethodCall {
                method: "SystemNavigator.pop".into(),
                arguments: Value::Null,
            }
        )]
    );
}

#[test]
fn an_unclaimed_pop_replies_false_without_waiting_for_the_host() {
    let mut app = fixture();
    let window = app.primary_window();
    let calls = Calls::default();
    let reply_ready = Rc::new(Cell::new(false));
    let mut deferred: Option<FlutterNavigationTask> = None;
    let reply = pollster::block_on(app.handle_flutter_navigation_message(
        window,
        "flutter/navigation",
        &pop_packet(),
        Messenger {
            calls: calls.clone(),
            reply_ready: reply_ready.clone(),
            fails: false,
        },
        |task| deferred = Some(task),
    ))
    .unwrap()
    .unwrap();
    assert_eq!(
        JsonMethodCodec::decode_envelope(&reply).unwrap(),
        json!(false)
    );

    assert_host_pop(&calls);
    let mut task = deferred.unwrap();
    let mut cx = Context::from_waker(Waker::noop());
    assert!(task.as_mut().poll(&mut cx).is_pending());
    assert_host_pop(&calls);
    reply_ready.set(true);
    assert!(task.as_mut().poll(&mut cx).is_ready());
    assert_host_pop(&calls);
}

#[test]
fn a_legacy_veto_delays_the_platform_reply_and_only_a_later_allow_calls_the_host() {
    use incular_navigation::{Navigator, Route};
    use incular_runtime::RouteOutlet;
    use incular_widgets::{SizedBox, WillPopScope};

    let answer = Rc::new(Cell::new(None));
    let navigator = Navigator::new();
    navigator.push(Route::new(
        "/",
        WillPopScope::new(
            {
                let answer = answer.clone();
                move || {
                    let answer = answer.clone();
                    poll_fn(move |_| answer.take().map_or(Poll::Pending, Poll::Ready))
                }
            },
            SizedBox::shrink(),
        ),
    ));
    let mut outlet = None;
    let mut app = Application::new(move |context| {
        let outlet = outlet.get_or_insert_with(|| {
            Rc::new(RefCell::new(RouteOutlet::new(
                &navigator,
                &context.task_scope(),
            )))
        });
        outlet.borrow().widget()
    })
    .unwrap();
    let window = app.primary_window();
    app.run_window_frame_at(
        window,
        Constraints::tight(Size::new(300., 100.)),
        Instant::now(),
    )
    .unwrap()
    .unwrap();
    assert!(app.window_framework_handles_back(window));
    let payload = pop_packet();
    let mut context = Context::from_waker(Waker::noop());
    for allow in [false, true] {
        let calls = Calls::default();
        let mut request = std::pin::pin!(app.handle_flutter_navigation_message(
            window,
            "flutter/navigation",
            &payload,
            Messenger {
                calls: calls.clone(),
                reply_ready: Rc::new(Cell::new(true)),
                fails: false,
            },
            |_| panic!("the mock host replies immediately"),
        ));
        assert!(request.as_mut().poll(&mut context).is_pending());
        assert!(calls.borrow().is_empty());
        answer.set(Some(allow));
        let Poll::Ready(Ok(Some(reply))) = request.as_mut().poll(&mut context) else {
            panic!("the legacy decision was supplied");
        };
        assert_eq!(
            JsonMethodCodec::decode_envelope(&reply).unwrap(),
            json!(!allow)
        );
        if allow {
            assert_host_pop(&calls);
        } else {
            assert!(calls.borrow().is_empty());
        }
    }
}

#[test]
fn a_platform_pop_failure_is_reported_after_the_false_reply() {
    let mut app = fixture();
    let window = app.primary_window();
    let calls = Calls::default();
    let mut deferred: Option<FlutterNavigationTask> = None;
    let reports = Rc::new(RefCell::new(Vec::new()));
    FlutterError::with_error_handler(
        {
            let reports = reports.clone();
            move |details| reports.borrow_mut().push(details.to_string())
        },
        || {
            let reply = pollster::block_on(app.handle_flutter_navigation_message(
                window,
                "flutter/navigation",
                &pop_packet(),
                Messenger {
                    calls: calls.clone(),
                    reply_ready: Rc::new(Cell::new(true)),
                    fails: true,
                },
                |task| deferred = Some(task),
            ))
            .unwrap()
            .unwrap();
            assert_eq!(
                JsonMethodCodec::decode_envelope(&reply).unwrap(),
                json!(false)
            );
            assert!(reports.borrow().is_empty());
            pollster::block_on(deferred.take().unwrap());
        },
    );
    assert_host_pop(&calls);
    let messages = reports.take();
    assert_eq!(messages.len(), 1);
    assert!(messages[0].contains("Platform error"), "{}", messages[0]);
    assert!(
        messages[0].contains("while popping route"),
        "{}",
        messages[0]
    );
}

#[test]
fn a_mounted_router_claims_the_pop_and_never_queues_host_fallback() {
    let pops = Rc::new(Cell::new(0));
    let delegate = BasicRouterDelegate::<String>::new(|| Text::new("route").into());
    delegate.set_configuration("route".into());
    delegate.on_pop_route({
        let pops = pops.clone();
        move || {
            pops.set(pops.get() + 1);
            true
        }
    });
    let mut app =
        Application::new(move |_| WidgetsApp::router(Router::new(delegate.clone())).into())
            .unwrap();
    let window = app.primary_window();
    app.run_window_frame_at(
        window,
        Constraints::tight(Size::new(300., 100.)),
        Instant::now(),
    )
    .unwrap()
    .unwrap();
    let calls = Calls::default();
    let reply = pollster::block_on(app.handle_flutter_navigation_message(
        window,
        "flutter/navigation",
        &pop_packet(),
        Messenger {
            calls: calls.clone(),
            reply_ready: Rc::new(Cell::new(true)),
            fails: false,
        },
        |_| panic!("host fallback was not expected"),
    ))
    .unwrap()
    .unwrap();
    assert_eq!(
        JsonMethodCodec::decode_envelope(&reply).unwrap(),
        json!(true)
    );
    assert_eq!(pops.get(), 1);
    assert!(calls.borrow().is_empty());
}

#[test]
fn a_stale_window_does_not_close_a_live_application() {
    let mut app = fixture();
    let retired = app
        .open_window(
            WindowOptions::default(),
            Widget::box_(Size::new(1., 1.), Color::WHITE),
        )
        .unwrap()
        .id();
    assert!(app.close_window(retired));
    let calls = Calls::default();
    let reply = pollster::block_on(app.handle_flutter_navigation_message(
        retired,
        "flutter/navigation",
        &pop_packet(),
        Messenger {
            calls: calls.clone(),
            reply_ready: Rc::new(Cell::new(true)),
            fails: false,
        },
        |_| panic!("a stale window cannot pop the application"),
    ))
    .unwrap()
    .unwrap();
    assert_eq!(
        JsonMethodCodec::decode_envelope(&reply).unwrap(),
        json!(false)
    );
    assert!(calls.borrow().is_empty());
}

#[test]
fn a_flutter_pop_route_packet_updates_the_explicit_root_router_on_the_next_frame() {
    use incular_widgets::{
        ClosureRouteInformationParser, MemoryRouteInformationProvider, RootBackButtonDispatcher,
        RouteInformation, RouterConfig,
    };
    let uri = |value: &str| RouteInformation::from_platform_uri(value.into(), value.into(), None);
    let provider = Rc::new(MemoryRouteInformationProvider::new(uri("initial")));
    let shown = Rc::new(RefCell::new(String::new()));
    let delegate = Rc::new(BasicRouterDelegate::new({
        let shown = shown.clone();
        move || Text::new(shown.borrow().clone()).into()
    }));
    delegate.on_set_new_route_path({
        let shown = shown.clone();
        move |information: RouteInformation| {
            *shown.borrow_mut() = information.uri().into();
            Ok(())
        }
    });
    delegate.on_pop_route({
        let delegate = Rc::downgrade(&delegate);
        move || {
            *shown.borrow_mut() = "popped".into();
            delegate.upgrade().unwrap().set_configuration(uri("popped"));
            true
        }
    });
    let parser = Rc::new(ClosureRouteInformationParser::new(
        |value| Ok(value.clone()),
        |value| Ok(value.clone()),
    ));
    let config = RouterConfig::try_from_parts(delegate, Some(provider.clone()), Some(parser))
        .unwrap()
        .with_back_button_dispatcher(RootBackButtonDispatcher::new());
    let mut app =
        Application::new(move |_| WidgetsApp::router(Router::from_config(config.clone())).into())
            .unwrap();
    let _provider_registration = app.bridge_flutter_route_information(provider);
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
    assert!(app.debug_dump_semantics().contains("initial"));
    let calls = Calls::default();
    let reply = pollster::block_on(app.handle_flutter_navigation_message(
        window,
        "flutter/navigation",
        &pop_packet(),
        Messenger {
            calls: calls.clone(),
            reply_ready: Rc::new(Cell::new(true)),
            fails: false,
        },
        |_| panic!("the mounted router must prevent host fallback"),
    ))
    .unwrap()
    .unwrap();
    assert_eq!(
        JsonMethodCodec::decode_envelope(&reply).unwrap(),
        json!(true)
    );
    assert!(calls.borrow().is_empty());
    frame(&mut app);
    let painted = app.debug_dump_semantics();
    assert!(!painted.contains("initial"));
    assert!(painted.contains("popped"));
}

#[test]
fn pop_observers_registered_inside_a_platform_dispatch_wait_for_the_next_pop() {
    use incular_widgets::{BackGestureObserver, add_back_gesture_observer};

    struct Pop<F>(F);
    impl<F: Fn() -> bool> BackGestureObserver for Pop<F> {
        fn handle_pop_route(&self) -> bool {
            (self.0)()
        }
    }

    let mut app = fixture();
    let window = app.primary_window();
    let log = Rc::new(RefCell::new(Vec::new()));
    let late = Rc::new(RefCell::new(None));
    let early = add_back_gesture_observer(Pop({
        let log = log.clone();
        let late = late.clone();
        move || {
            log.borrow_mut().push("early");
            if late.borrow().is_none() {
                let log = log.clone();
                late.replace(Some(add_back_gesture_observer(Pop(move || {
                    log.borrow_mut().push("late");
                    false
                }))));
            }
            true
        }
    }));
    let calls = Calls::default();
    let send = |app: &mut Application| {
        let reply = pollster::block_on(app.handle_flutter_navigation_message(
            window,
            "flutter/navigation",
            &pop_packet(),
            Messenger {
                calls: calls.clone(),
                reply_ready: Rc::new(Cell::new(true)),
                fails: false,
            },
            |_| panic!("a synchronous host reply needs no deferred task"),
        ))
        .unwrap()
        .unwrap();
        JsonMethodCodec::decode_envelope(&reply)
            .unwrap()
            .as_bool()
            .unwrap()
    };
    assert!(send(&mut app));
    assert_eq!(log.take(), ["early"]);
    assert!(send(&mut app));
    assert_eq!(log.take(), ["late", "early"]);
    assert!(calls.borrow().is_empty());
    drop(early);
    drop(late.take());
    assert!(!send(&mut app));
    assert!(log.borrow().is_empty());
    assert_host_pop(&calls);
}
