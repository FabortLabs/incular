use std::{cell::RefCell, rc::Rc};

use incular_config::Constraints;
use incular_core::Size;
use incular_runtime::Runtime;
use incular_widgets::{
    BasicRouterDelegate, ClosureRouteInformationParser, MemoryRouteInformationProvider,
    RootBackButtonDispatcher, RouteInformation, Router, RouterConfig, RouterError, SizedBox,
    StringRouteInformationParser, Text, WidgetsApp,
};

#[test]
fn a_direct_router_parser_uses_the_default_root_route_without_a_provider() {
    let displayed = Rc::new(RefCell::new(String::new()));
    let value = displayed.clone();
    let delegate =
        BasicRouterDelegate::<String>::new(move || Text::new(value.borrow().clone()).into());
    let paths = Rc::new(RefCell::new(Vec::new()));
    let received = paths.clone();
    delegate.on_set_new_route_path(move |path| {
        received.borrow_mut().push(path.clone());
        *displayed.borrow_mut() = path;
        Ok(())
    });
    let router =
        Router::with_default_route_information_provider(delegate, StringRouteInformationParser);
    let mut runtime = Runtime::new(WidgetsApp::router(router).into()).unwrap();
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    assert_eq!(&*paths.borrow(), &["/"]);
    assert!(
        runtime
            .tree()
            .semantics()
            .iter()
            .any(|(_, node)| node.label.as_deref() == Some("/"))
    );
}

#[test]
fn a_provider_without_a_parser_is_rejected_before_mounting() {
    let delegate = BasicRouterDelegate::<String>::new(|| SizedBox::shrink().into());
    delegate.set_configuration("initial".to_owned());
    let provider = MemoryRouteInformationProvider::new("initial");
    let result = RouterConfig::try_from_parts(Rc::new(delegate), Some(Rc::new(provider)), None);
    assert_eq!(
        result.unwrap_err(),
        RouterError::InvalidConfiguration(
            "route information provider and parser must be supplied together".into()
        )
    );
}

fn relative_uri(path: &str) -> RouteInformation {
    // The platform adapter supplies the unmodified URI; the native location
    // convenience constructor intentionally normalizes a bare route to /route.
    RouteInformation::from_platform_uri(path.to_owned(), path.to_owned(), None)
}

fn route_label_delegate() -> BasicRouterDelegate<RouteInformation> {
    let label = Rc::new(RefCell::new(String::new()));
    let displayed = label.clone();
    let delegate = BasicRouterDelegate::new(move || Text::new(displayed.borrow().clone()).into());
    delegate.on_set_new_route_path(move |information: RouteInformation| {
        *label.borrow_mut() = information.uri().to_owned();
        Ok(())
    });
    delegate
}

fn identity_parser() -> ClosureRouteInformationParser<RouteInformation> {
    ClosureRouteInformationParser::new(|value| Ok(value.clone()), |value| Ok(value.clone()))
}

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
}

fn label_count(runtime: &Runtime, label: &str) -> usize {
    runtime
        .tree()
        .semantics()
        .iter()
        .filter(|(_, node)| node.label.as_deref() == Some(label))
        .count()
}

#[test]
fn a_synchronous_router_replaces_the_rendered_label_on_the_next_frame() {
    let provider = MemoryRouteInformationProvider::new(relative_uri("initial"));
    let router =
        Router::with_provider_parser(route_label_delegate(), provider.clone(), identity_parser());
    let mut runtime = Runtime::new(WidgetsApp::router(router).into()).unwrap();
    frame(&mut runtime);
    assert_eq!(label_count(&runtime, "initial"), 1);

    provider.set_value(relative_uri("update"));
    frame(&mut runtime);
    assert_eq!(label_count(&runtime, "initial"), 0);
    assert_eq!(label_count(&runtime, "update"), 1);
}

#[test]
fn dispatcher_pop_returns_in_the_same_turn_and_updates_the_rendered_route() {
    let provider = MemoryRouteInformationProvider::new(relative_uri("initial"));
    let dispatcher = RootBackButtonDispatcher::new();
    let delegate = route_label_delegate();
    let pop_provider = provider.clone();
    delegate.on_pop_route(move || {
        pop_provider.set_value(relative_uri("popped"));
        true
    });
    let config = RouterConfig::with_provider_parser(delegate, provider, identity_parser())
        .with_back_button_dispatcher(dispatcher.clone());
    let mut runtime = Runtime::new(WidgetsApp::router(Router::from_config(config)).into()).unwrap();
    frame(&mut runtime);
    assert_eq!(label_count(&runtime, "initial"), 1);

    assert!(dispatcher.dispatch_back());
    frame(&mut runtime);
    assert_eq!(label_count(&runtime, "initial"), 0);
    assert_eq!(label_count(&runtime, "popped"), 1);
}

#[test]
fn a_router_uses_the_exact_config_components_and_builds_its_delegate() {
    let delegate = BasicRouterDelegate::<RouteInformation>::new(|| Text::new("text").into());
    delegate.on_pop_route(|| true);
    let dispatcher = RootBackButtonDispatcher::new();
    let config = RouterConfig::with_provider_parser(
        delegate,
        MemoryRouteInformationProvider::new("/"),
        identity_parser(),
    )
    .with_back_button_dispatcher(dispatcher.clone());
    let router = Router::from_config(config.clone());

    assert!(Rc::ptr_eq(
        &config.route_information_provider().unwrap(),
        &router.route_information_provider().unwrap(),
    ));
    assert!(Rc::ptr_eq(
        &config.route_information_parser().unwrap(),
        &router.config().route_information_parser().unwrap(),
    ));
    assert!(Rc::ptr_eq(
        &config.router_delegate(),
        &router.config().router_delegate(),
    ));
    assert!(!dispatcher.dispatch_back());
    let mut runtime = Runtime::new(WidgetsApp::router(router).into()).unwrap();
    frame(&mut runtime);
    assert_eq!(label_count(&runtime, "text"), 1);
    // The external handle shares the dispatcher which mounted the callback.
    assert!(dispatcher.dispatch_back());
}

#[test]
fn router_context_lookup_is_optional_and_required_lookup_has_a_typed_diagnostic() {
    use incular_core::FlutterError;
    use incular_widgets::Builder;
    use std::{
        cell::Cell,
        panic::{AssertUnwindSafe, catch_unwind},
    };

    let queried = Rc::new(Cell::new(false));
    let child = Builder::new({
        let queried = queried.clone();
        move |context| {
            assert!(Router::<String>::maybe_of(context).is_none());
            let result =
                catch_unwind(AssertUnwindSafe(|| Router::<String>::of(context))).unwrap_err();
            let error = result.downcast::<FlutterError>().unwrap();
            assert!(error.to_string().starts_with("Router operation requested"));
            queried.set(true);
            Text::new("dummy").into()
        }
    });
    let mut runtime = Runtime::new(WidgetsApp::new(child).into()).unwrap();
    frame(&mut runtime);
    assert!(queried.get());
    assert_eq!(label_count(&runtime, "dummy"), 1);
}

#[test]
fn a_descendant_sees_the_nearest_router_only_and_keeps_its_component_identity() {
    use incular_widgets::{Builder, Column, RouterDelegate, Widget};

    let inner_concrete = Rc::new(BasicRouterDelegate::<u32>::new(|| {
        Builder::new(|context| {
            assert!(Router::<String>::maybe_of(context).is_none());
            let router = Router::<u32>::of(context);
            let same = Router::<u32>::maybe_of(context).unwrap();
            assert!(Rc::ptr_eq(&router, &same));
            Text::new("inner scope").into()
        })
        .into()
    }));
    let inner: Rc<dyn RouterDelegate<u32>> = inner_concrete;
    let inner: Widget =
        Router::from_config(RouterConfig::try_from_parts(inner, None, None).unwrap()).into();

    let outer_delegate = BasicRouterDelegate::<String>::new(move || {
        let outside: Widget = Builder::new(|context| {
            assert!(Router::<u32>::maybe_of(context).is_none());
            assert!(
                Router::<String>::of(context)
                    .route_information_provider()
                    .is_some()
            );
            Text::new("outer scope").into()
        })
        .into();
        Column::new([outside, inner.clone()]).into()
    });
    let root: Widget = Router::with_provider_parser(
        outer_delegate,
        MemoryRouteInformationProvider::new("/"),
        StringRouteInformationParser,
    )
    .into();
    let mut runtime = Runtime::new(WidgetsApp::new(root).into()).unwrap();
    frame(&mut runtime);
    assert_eq!(label_count(&runtime, "inner scope"), 1);
    assert_eq!(label_count(&runtime, "outer scope"), 1);
}
