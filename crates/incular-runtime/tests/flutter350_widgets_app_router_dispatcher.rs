use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use incular_config::{Constraints, TextDirection};
use incular_core::{Size, time::Instant};
use incular_navigation::{Navigator, Page, PageKey, PageRouteBuilder, PopResult};
use incular_runtime::{RouteOutlet, Runtime};
use incular_widgets::{
    BackButtonDispatcher, BackButtonListener, BasicRouterDelegate, ClosureRouteInformationParser,
    Column, Directionality, MemoryRouteInformationProvider, RootBackButtonDispatcher,
    RouteInformation, Router, RouterConfig, SizedBox, Stack, StateSetter, StatefulBuilder, Text,
    Widget,
};

type Route = RouteInformation;
type Provider = MemoryRouteInformationProvider;
type Log = Rc<RefCell<Vec<&'static str>>>;

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};

fn route(text: &str) -> Route {
    Route::from_uri(text)
}

fn handler(provider: &Provider, log: &Log, label: &'static str) -> impl Fn() -> bool + 'static {
    let provider = provider.clone();
    let log = log.clone();
    move || {
        log.borrow_mut().push(label);
        provider.set_value(route(label));
        true
    }
}

fn host(child: Widget) -> Widget {
    Stack::new([Directionality::new(TextDirection::Ltr, child)]).into()
}

fn draw(runtime: &mut Runtime, expected: &str) {
    runtime.run_frame(Constraints::tight(VIEW)).unwrap();
    expect_label(runtime, expected);
}

fn expect_label(runtime: &Runtime, expected: &str) {
    let labels: Vec<_> = runtime
        .tree()
        .semantics()
        .iter()
        .filter_map(|(_, node)| node.label.as_deref())
        .collect();
    assert_eq!(labels, [expected]);
}

fn child_router(
    dispatcher: impl Into<BackButtonDispatcher>,
    on_pop: impl Fn() -> bool + 'static,
) -> Widget {
    let delegate = BasicRouterDelegate::<Route>::new(|| SizedBox::shrink().into());
    delegate.on_pop_route(on_pop);
    Router::from_config(RouterConfig::new(delegate).with_back_button_dispatcher(dispatcher)).into()
}

fn outer_router(
    dispatcher: &RootBackButtonDispatcher,
    provider: &Provider,
    log: &Log,
    child: Widget,
) -> Widget {
    let shown = Rc::new(RefCell::new(String::new()));
    let delegate = BasicRouterDelegate::<Route>::new({
        let shown = shown.clone();
        move || {
            let label: Widget = Text::new(shown.borrow().clone()).into();
            Column::new([label, child.clone()]).into()
        }
    });
    delegate.on_set_new_route_path(move |configuration| {
        shown.replace(configuration.uri().replace("%20", " "));
        Ok(())
    });
    delegate.on_pop_route(handler(provider, log, "popped outer"));
    let parser =
        ClosureRouteInformationParser::new(|value| Ok(value.clone()), |value| Ok(value.clone()));
    Router::from_config(
        RouterConfig::with_provider_parser(delegate, provider.clone(), parser)
            .with_back_button_dispatcher(dispatcher.clone()),
    )
    .into()
}

#[test]
fn a_mounted_nested_router_handles_back_while_the_outer_route_renders_its_update() {
    let root = RootBackButtonDispatcher::new();
    let child = root.create_child();
    let provider = Provider::new(route("initial"));
    let log = Log::default();
    let nested = child_router(child.clone(), handler(&provider, &log, "popped inner"));
    let outer = outer_router(&root, &provider, &log, nested);
    child.take_priority();
    let mut runtime = Runtime::new(host(outer)).unwrap();
    draw(&mut runtime, "initial");
    assert!(root.dispatch_back());
    assert_eq!(*log.borrow(), ["popped inner"]);
    draw(&mut runtime, "popped inner");
}

#[test]
fn mounted_siblings_take_back_priority_in_the_order_each_claims_it() {
    let root = RootBackButtonDispatcher::new();
    let first = root.create_child();
    let second = root.create_child();
    let provider = Provider::new(route("initial"));
    let log = Log::default();
    let children = Column::new([
        child_router(first.clone(), handler(&provider, &log, "popped inner1")),
        child_router(second.clone(), handler(&provider, &log, "popped inner2")),
    ])
    .into();
    let mut runtime = Runtime::new(host(outer_router(&root, &provider, &log, children))).unwrap();
    draw(&mut runtime, "initial");

    assert!(root.dispatch_back());
    draw(&mut runtime, "popped outer");

    first.take_priority();
    assert!(root.dispatch_back());
    draw(&mut runtime, "popped inner1");

    second.take_priority();
    assert!(root.dispatch_back());
    draw(&mut runtime, "popped inner2");
    assert_eq!(
        *log.borrow(),
        ["popped outer", "popped inner1", "popped inner2"]
    );
}

#[test]
fn an_unprioritized_child_dispatcher_can_be_replaced_without_leaving_a_callback() {
    let root = RootBackButtonDispatcher::new();
    let first = root.create_child();
    let second = root.create_child();
    let provider = Provider::new(route("initial"));
    let log = Log::default();
    let child = child_router(first.clone(), handler(&provider, &log, "old"));
    let mut runtime = Runtime::new(host(outer_router(&root, &provider, &log, child))).unwrap();
    draw(&mut runtime, "initial");
    assert!(first.dispatcher().has_callbacks());
    assert!(!second.dispatcher().has_callbacks());

    let replacement = child_router(second.clone(), handler(&provider, &log, "new"));
    let root_id = runtime.tree().root().unwrap();
    runtime
        .tree_mut()
        .update(
            root_id,
            host(outer_router(&root, &provider, &log, replacement)),
        )
        .unwrap();
    draw(&mut runtime, "initial");
    assert!(!first.dispatcher().has_callbacks());
    assert!(second.dispatcher().has_callbacks());
    assert!(root.dispatch_back());
    assert_eq!(*log.borrow(), ["popped outer"]);
}

#[test]
fn only_the_listeners_stateful_builder_needs_to_update_to_replace_its_callback() {
    let root = RootBackButtonDispatcher::new();
    let provider = Provider::new(route("initial"));
    let log = Log::default();
    let state_setter = Rc::new(RefCell::new(None::<StateSetter>));
    let label = Rc::new(Cell::new("first callback"));
    let listener = StatefulBuilder::new({
        let state_setter = state_setter.clone();
        let provider = provider.clone();
        let log = log.clone();
        let label = label.clone();
        move |_, setter| {
            state_setter.replace(Some(setter));
            BackButtonListener::new(SizedBox::shrink())
                .on_back_button_pressed(handler(&provider, &log, label.get()))
                .into()
        }
    })
    .into();
    let mut runtime = Runtime::new(host(outer_router(&root, &provider, &log, listener))).unwrap();
    draw(&mut runtime, "initial");
    let setter = state_setter.borrow().clone().unwrap();
    assert!(setter.set_state(|| label.set("second callback")));
    draw(&mut runtime, "initial");
    assert!(root.dispatch_back());
    draw(&mut runtime, "second callback");
    assert_eq!(*log.borrow(), ["second callback"]);
}

fn page(name: &str) -> Page {
    let child: Widget = Text::new(name).into();
    Page::new(name, child.clone())
        .key(PageKey::new(name).unwrap())
        .transition(
            PageRouteBuilder::new(name, child)
                .transition_duration(Duration::ZERO)
                .reverse_transition_duration(Duration::ZERO)
                .build()
                .transition,
        )
}

#[test]
fn router_back_via_navigator_pops_the_pageless_dialog_before_the_declarative_page() {
    let provider = Provider::new(route("initial"));
    let root = RootBackButtonDispatcher::new();
    let navigator = Navigator::new();
    let pop_pages = Log::default();
    navigator.set_on_pop_page({
        let provider = provider.clone();
        let pop_pages = pop_pages.clone();
        move |_, _| {
            pop_pages.borrow_mut().push("page");
            provider.set_value(route("popped"));
            true
        }
    });

    let mut runtime = Runtime::new(host(SizedBox::shrink().into())).unwrap();
    let outlet = Rc::new(RefCell::new(RouteOutlet::new(
        &navigator,
        &runtime.spawner().scope(),
    )));
    let shown = Rc::new(RefCell::new(String::new()));
    let installed_page = Rc::new(RefCell::new(None::<String>));
    let delegate = BasicRouterDelegate::<Route>::new({
        let shown = shown.clone();
        let navigator = navigator.clone();
        let outlet = outlet.clone();
        move || {
            let next = shown.borrow().clone();
            if installed_page.borrow().as_ref() != Some(&next) {
                navigator.set_pages([page("base"), page(&next)]).unwrap();
                installed_page.replace(Some(next));
            }
            outlet.borrow().widget()
        }
    });
    delegate.on_set_new_route_path(move |configuration| {
        shown.replace(configuration.uri().to_owned());
        Ok(())
    });
    delegate.on_pop_route({
        let navigator = navigator.clone();
        move || !matches!(navigator.maybe_pop(), PopResult::Empty)
    });
    let parser =
        ClosureRouteInformationParser::new(|value| Ok(value.clone()), |value| Ok(value.clone()));
    let router: Widget = Router::from_config(
        RouterConfig::with_provider_parser(delegate, provider.clone(), parser)
            .with_back_button_dispatcher(root.clone()),
    )
    .into();
    let root_id = runtime.tree().root().unwrap();
    runtime.tree_mut().update(root_id, host(router)).unwrap();
    let start = Instant::now();
    runtime
        .run_frame_at(Constraints::tight(VIEW), start)
        .unwrap();
    RouteOutlet::attach(&outlet, &mut runtime).unwrap();

    let render = |runtime: &mut Runtime, tick: u64, label: &str| {
        RouteOutlet::present_frame_at(
            &outlet,
            runtime,
            Constraints::tight(VIEW),
            start + Duration::from_millis(tick),
        )
        .unwrap();
        expect_label(runtime, label);
    };
    render(&mut runtime, 1, "initial");
    navigator.push(
        PageRouteBuilder::new("dialog", Text::new("dialog"))
            .transition_duration(Duration::ZERO)
            .reverse_transition_duration(Duration::ZERO)
            .build(),
    );
    render(&mut runtime, 2, "dialog");

    assert!(root.dispatch_back());
    assert!(pop_pages.borrow().is_empty());
    render(&mut runtime, 3, "initial");

    assert!(root.dispatch_back());
    assert_eq!(*pop_pages.borrow(), ["page"]);
    // Completing the router rebuild installs the replacement page while the
    // outlet is presenting. Flutter pumps and settles before checking it.
    RouteOutlet::present_frame_at(
        &outlet,
        &mut runtime,
        Constraints::tight(VIEW),
        start + Duration::from_millis(4),
    )
    .unwrap();
    render(&mut runtime, 1_004, "popped");
    assert_eq!(navigator.current().unwrap().name, "popped");
}
