use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_config::Constraints;
use incular_core::Size;
use incular_runtime::Runtime;
use incular_widgets::{
    BackButtonListener, BasicRouterDelegate, ClosureRouteInformationParser, Column,
    MemoryRouteInformationProvider, RootBackButtonDispatcher, RouteInformation, Router,
    RouterConfig, SizedBox, Text, Widget, WidgetsApp,
};

fn uri(location: &str) -> RouteInformation {
    RouteInformation::from_platform_uri(
        location.replace(' ', "%20"),
        location.replace(' ', "%20"),
        None,
    )
}

type Log = Rc<RefCell<Vec<&'static str>>>;

fn handler(
    provider: &MemoryRouteInformationProvider,
    log: &Log,
    route: &'static str,
    handles: bool,
) -> impl Fn() -> bool + 'static {
    let provider = provider.clone();
    let log = log.clone();
    move || {
        log.borrow_mut().push(route);
        provider.set_value(uri(route));
        handles
    }
}

#[derive(Clone, Copy)]
enum Listener {
    First,
    Second,
    None,
    Nested { inner_handles: bool },
}

struct TestRouter {
    runtime: Runtime,
    delegate: BasicRouterDelegate<RouteInformation>,
    dispatcher: RootBackButtonDispatcher,
    phase: Rc<Cell<Listener>>,
    calls: Log,
}

impl TestRouter {
    fn new(initial: Listener) -> Self {
        let provider = MemoryRouteInformationProvider::new(uri("initial"));
        let dispatcher = RootBackButtonDispatcher::new();
        let phase = Rc::new(Cell::new(initial));
        let calls = Log::default();
        let title = Rc::new(RefCell::new(String::new()));
        let first = {
            let callback = handler(&provider, &calls, "first callback", true);
            Widget::from(
                BackButtonListener::new(SizedBox::shrink()).on_back_button_pressed(callback),
            )
        };
        let second = {
            let callback = handler(&provider, &calls, "second callback", true);
            Widget::from(
                BackButtonListener::new(SizedBox::shrink()).on_back_button_pressed(callback),
            )
        };
        let delegate = BasicRouterDelegate::new({
            let provider = provider.clone();
            let phase = phase.clone();
            let calls = calls.clone();
            let title = title.clone();
            move || {
                let label: Widget = Text::new(title.borrow().clone()).into();
                let listener = match phase.get() {
                    Listener::First => first.clone(),
                    Listener::Second => second.clone(),
                    Listener::None => SizedBox::shrink().into(),
                    Listener::Nested { inner_handles } => BackButtonListener::new(
                        BackButtonListener::new(SizedBox::shrink()).on_back_button_pressed(
                            handler(&provider, &calls, "popped inner2", inner_handles),
                        ),
                    )
                    .on_back_button_pressed(handler(&provider, &calls, "popped inner1", true))
                    .into(),
                };
                Column::new([label, listener]).into()
            }
        });
        delegate.on_set_new_route_path(move |information: RouteInformation| {
            *title.borrow_mut() = information.uri().replace("%20", " ");
            Ok(())
        });
        delegate.on_pop_route(handler(&provider, &calls, "popped outer", true));
        let parser = ClosureRouteInformationParser::new(
            |information| Ok(information.clone()),
            |information| Ok(information.clone()),
        );
        let config = RouterConfig::with_provider_parser(delegate.clone(), provider, parser)
            .with_back_button_dispatcher(dispatcher.clone());
        let runtime = Runtime::new(WidgetsApp::router(Router::from_config(config)).into()).unwrap();
        Self {
            runtime,
            delegate,
            dispatcher,
            phase,
            calls,
        }
    }

    fn change_to(&self, phase: Listener) {
        self.phase.set(phase);
        self.delegate.notify();
    }

    fn frame(&mut self, label: &str) {
        self.runtime
            .run_frame(Constraints::tight(Size::new(800., 600.)))
            .unwrap();
        let labels: Vec<_> = self
            .runtime
            .tree()
            .semantics()
            .iter()
            .filter_map(|(_, node)| node.label.as_deref())
            .collect();
        assert_eq!(labels, [label]);
    }

    fn press(&mut self, calls: &[&str], label: &str) {
        assert!(self.dispatcher.dispatch_back());
        assert_eq!(&*self.calls.borrow(), calls);
        self.frame(label);
    }
}

#[test]
fn a_listener_inside_router_takes_priority_without_an_explicit_dispatcher() {
    let mut test = TestRouter::new(Listener::First);
    test.frame("initial");
    test.press(&["first callback"], "first callback");
}

#[test]
fn replacing_a_mounted_listener_callback_invokes_only_the_replacement() {
    let mut test = TestRouter::new(Listener::First);
    test.frame("initial");
    test.change_to(Listener::Second);
    test.frame("initial");
    test.press(&["second callback"], "second callback");
}

#[test]
fn removing_a_listener_falls_back_even_while_its_descriptor_is_still_retained() {
    let mut test = TestRouter::new(Listener::First);
    test.frame("initial");
    test.press(&["first callback"], "first callback");
    test.calls.borrow_mut().clear();
    test.change_to(Listener::None);
    test.frame("first callback");
    test.press(&["popped outer"], "popped outer");
}

#[test]
fn the_inner_nested_listener_receives_back_before_its_outer_listener() {
    let mut test = TestRouter::new(Listener::Nested {
        inner_handles: true,
    });
    test.frame("initial");
    test.press(&["popped inner2"], "popped inner2");
}

#[test]
fn a_declining_inner_listener_bubbles_to_the_next_listener_not_the_router() {
    let mut test = TestRouter::new(Listener::Nested {
        inner_handles: false,
    });
    test.frame("initial");
    test.press(&["popped inner2", "popped inner1"], "popped inner1");
}

#[test]
fn the_deepest_router_takes_priority_without_promoting_its_ancestors_manually() {
    let root = RootBackButtonDispatcher::new();
    let first = root.create_child();
    let second = first.create_child();
    let third = second.create_child();
    let log = Log::default();
    let mut widget: Widget = SizedBox::shrink().into();
    for (name, dispatcher) in [
        ("third", third.dispatcher()),
        ("second", second.dispatcher()),
        ("first", first.dispatcher()),
        ("root", root.dispatcher()),
    ] {
        let child = widget;
        let delegate = BasicRouterDelegate::<String>::new(move || child.clone());
        let log = log.clone();
        delegate.on_pop_route(move || {
            log.borrow_mut().push(name);
            true
        });
        widget = Router::from_config(
            RouterConfig::new(delegate).with_back_button_dispatcher(dispatcher),
        )
        .into_widget();
    }
    let mut runtime = Runtime::new(widget).unwrap();
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();

    third.take_priority();
    assert!(root.dispatch_back());
    assert_eq!(&*log.borrow(), &["third"]);
}
