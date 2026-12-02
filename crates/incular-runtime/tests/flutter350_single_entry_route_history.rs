//! Flutter 3.50.0 named Navigator route notifications through the mounted app.
use std::{
    cell::{Cell, RefCell},
    future::poll_fn,
    rc::Rc,
    task::{Context, Poll, Waker},
    time::Duration,
};

use incular_config::Constraints;
use incular_core::{InputEvent, Offset, PointerPhase, Size, time::Instant};
use incular_navigation::{Navigator, Page, PageKey};
use incular_platform::{
    FlutterPlatformMessenger,
    message_codecs::{JsonMethodCodec, MethodCall},
};
use incular_runtime::{RouteOutlet, Runtime};
use incular_widgets::{
    GestureDetector, HitTestBehavior, RouteHistoryTask, RouteInformation, SizedBox, Stack, Widget,
    WidgetsApp, internal::Key,
};
use serde_json::{Value, json};

#[derive(Default, Clone)]
struct Messenger {
    calls: Rc<RefCell<Vec<MethodCall<Value>>>>,
    mode_ready: Rc<Cell<bool>>,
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
        let is_mode = call.method == "selectSingleEntryHistory";
        self.calls.borrow_mut().push(call);
        if is_mode {
            poll_fn(|_| {
                if self.mode_ready.get() {
                    Poll::Ready(())
                } else {
                    Poll::Pending
                }
            })
            .await;
        }
        Ok(None)
    }
}

fn screen(tap: impl Fn() + 'static) -> Widget {
    GestureDetector::new(SizedBox::expand())
        .behavior(HitTestBehavior::Opaque)
        .on_tap(tap)
        .into()
}

fn history_mode() -> MethodCall<Value> {
    MethodCall {
        method: "selectSingleEntryHistory".into(),
        arguments: Value::Null,
    }
}

fn route_call(uri: &str) -> MethodCall<Value> {
    MethodCall {
        method: "routeInformationUpdated".into(),
        arguments: json!({"uri": uri, "state": null, "replace": false}),
    }
}

struct Fixture {
    runtime: Runtime,
    now: Instant,
}

impl Fixture {
    fn new(root: Widget) -> Self {
        Self {
            runtime: Runtime::new(root).unwrap(),
            now: Instant::now(),
        }
    }

    fn frame(&mut self) {
        self.runtime
            .run_frame_at(Constraints::tight(Size::new(800., 600.)), self.now)
            .unwrap();
        self.now += Duration::from_millis(16);
    }

    fn tap(&mut self) {
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            self.runtime.handle_input_at(
                InputEvent::Pointer {
                    phase,
                    position: Offset::new(400., 300.),
                },
                self.now,
            );
            self.now += Duration::from_millis(10);
        }
        self.frame();
    }
}

#[test]
fn mounted_named_push_and_pop_publish_single_entry_history_and_exact_uris() {
    let platform = Messenger::default();
    platform.mode_ready.set(true);
    let app = WidgetsApp::empty().with_platform_route_history(
        platform.clone(),
        |_| panic!("ready host should not need an executor"),
        |error| panic!("{error}"),
    );
    let routes = app.controller();
    let app = app
        .home(screen({
            let routes = routes.clone();
            move || {
                routes
                    .push_route(RouteInformation::with_uri_state(
                        "/A",
                        Some(json!({"argument": 1})),
                    ))
                    .unwrap();
            }
        }))
        .route_widget(
            "/A",
            screen({
                let routes = routes.clone();
                move || assert!(routes.dispatch_back())
            }),
        );
    let mut fixture = Fixture::new(app.into());
    assert!(platform.calls.borrow().is_empty());
    fixture.frame();
    assert_eq!(platform.calls.take(), [history_mode(), route_call("/")]);
    fixture.tap();
    assert_eq!(routes.current_route().location(), "/A");
    assert_eq!(platform.calls.take(), [route_call("/A")]);
    fixture.tap();
    assert_eq!(routes.current_route().location(), "/");
    assert_eq!(platform.calls.take(), [route_call("/")]);
}

#[test]
fn mounted_replacement_does_not_reselect_history_or_wait_for_mode_acknowledgment() {
    let platform = Messenger::default();
    let tasks = Rc::new(RefCell::new(Vec::<RouteHistoryTask>::new()));
    let app = WidgetsApp::empty().with_platform_route_history(
        platform.clone(),
        {
            let tasks = tasks.clone();
            move |task| tasks.borrow_mut().push(task)
        },
        |error| panic!("{error}"),
    );
    let routes = app.controller();
    let app = app
        .home(screen({
            let routes = routes.clone();
            move || routes.push_route("/A").unwrap()
        }))
        .route_widget(
            "/A",
            screen({
                let routes = routes.clone();
                move || routes.replace_route("/B").unwrap()
            }),
        )
        .route_widget("/B", SizedBox::expand().into());
    let mut fixture = Fixture::new(Stack::new([Widget::from(app.clone())]).into());
    fixture.frame();
    assert_eq!(platform.calls.take(), [history_mode(), route_call("/")]);
    assert_eq!(tasks.borrow().len(), 1);
    fixture.tap();
    assert_eq!(platform.calls.take(), [route_call("/A")]);
    fixture.tap();
    assert_eq!(platform.calls.take(), [route_call("/B")]);
    assert_eq!(routes.route_stack().len(), 2);

    routes.push_route("/B").unwrap();
    fixture.frame();
    let root = fixture.runtime.tree().root().unwrap();
    fixture
        .runtime
        .schedule_update(root, Stack::new([Widget::from(app)]).into())
        .unwrap();
    fixture.frame();
    assert!(platform.calls.borrow().is_empty());

    platform.mode_ready.set(true);
    let mut task = tasks.borrow_mut().pop().unwrap();
    assert!(
        task.as_mut()
            .poll(&mut Context::from_waker(Waker::noop()))
            .is_ready()
    );
    assert!(platform.calls.borrow().is_empty());

    fixture
        .runtime
        .schedule_update(root, Stack::new([Widget::from(SizedBox::expand())]).into())
        .unwrap();
    fixture.frame();
    assert!(routes.dispatch_back());
    assert!(routes.dispatch_back());
    assert!(
        platform.calls.borrow().is_empty(),
        "an unmounted app must stay silent"
    );
}

#[test]
fn a_reentrant_observer_cannot_report_an_obsolete_top_route_after_its_redirect() {
    let platform = Messenger::default();
    platform.mode_ready.set(true);
    let app = WidgetsApp::empty()
        .route_widget("/A", SizedBox::expand().into())
        .route_widget("/B", SizedBox::expand().into())
        .with_platform_route_history(
            platform.clone(),
            |_| panic!("ready host should not need an executor"),
            |error| panic!("{error}"),
        );
    let routes = app.controller();
    let _earlier_observer = routes.on_navigation_notification({
        let routes = routes.clone();
        move |event| {
            if event
                .route_information
                .as_ref()
                .map(RouteInformation::location)
                == Some("/A")
            {
                routes.replace_route("/B").unwrap();
            }
        }
    });
    let mut fixture = Fixture::new(app.home(SizedBox::expand()).into());
    fixture.frame();
    assert_eq!(platform.calls.take(), [history_mode(), route_call("/")]);

    routes.push_route("/A").unwrap();
    fixture.frame();
    assert_eq!(routes.current_route().location(), "/B");
    assert_eq!(platform.calls.take(), [route_call("/B")]);
}

#[test]
fn a_plain_declarative_navigator_inside_the_host_app_does_not_publish_history() {
    let platform = Messenger::default();
    platform.mode_ready.set(true);
    let mut fixture = Fixture::new(Stack::new(Vec::<Widget>::new()).into());
    let nav = Navigator::new();
    let page = |name: &'static str| {
        Page::new(name, Widget::from(SizedBox::expand()).with_key(name))
            .key(PageKey::new(name).unwrap())
    };
    nav.set_pages([page("/")]).unwrap();
    let outlet = Rc::new(RefCell::new(RouteOutlet::new(
        &nav,
        &fixture.runtime.spawner().scope(),
    )));
    let app = WidgetsApp::empty()
        .with_platform_route_history(
            platform.clone(),
            |_| panic!("the plain navigator does not schedule a host request"),
            |error| panic!("{error}"),
        )
        .builder({
            let outlet = outlet.clone();
            move |_discarded_root_navigator| outlet.borrow().widget()
        });
    let root = fixture.runtime.tree().root().unwrap();
    fixture
        .runtime
        .schedule_update(root, Stack::new([Widget::from(app)]).into())
        .unwrap();
    fixture.frame();
    RouteOutlet::attach(&outlet, &mut fixture.runtime).unwrap();
    assert!(
        fixture
            .runtime
            .tree()
            .element_with_key(&Key::from("/"))
            .is_some()
    );
    assert!(platform.calls.borrow().is_empty());

    nav.set_pages([page("/"), page("/abc")]).unwrap();
    RouteOutlet::present_frame_at(
        &outlet,
        &mut fixture.runtime,
        Constraints::tight(Size::new(800., 600.)),
        fixture.now,
    )
    .unwrap();
    assert!(
        fixture
            .runtime
            .tree()
            .element_with_key(&Key::from("/abc"))
            .is_some()
    );
    assert!(platform.calls.borrow().is_empty());
}
