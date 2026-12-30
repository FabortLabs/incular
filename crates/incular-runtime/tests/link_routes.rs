//! A mounted router follows the links that open the app.

use incular_core::{RestorationBackend, RestorationKey, RestorationScope};
use incular_platform::{ApplicationActivation, LaunchActivation, links::DeclaredLinks};
use incular_runtime::Application;
use incular_widgets::{
    BasicRouterDelegate, MemoryRouteInformationProvider, RouteInformation,
    RouteInformationProvider, Router, SizedBox, StringRouteInformationParser, Widget,
};
use serde_json::Value;
use std::{cell::RefCell, collections::BTreeMap, rc::Rc};
use url::Url;

#[derive(Default)]
struct Saved(RefCell<BTreeMap<Vec<RestorationKey>, Value>>);

impl RestorationBackend for Saved {
    fn read_value(&self, path: &[RestorationKey]) -> Option<Value> {
        self.0.borrow().get(path).cloned()
    }

    fn write_value(&self, path: &[RestorationKey], value: Value) {
        self.0.borrow_mut().insert(path.to_vec(), value);
    }

    fn remove_value(&self, path: &[RestorationKey]) {
        self.0.borrow_mut().remove(path);
    }
}

type Delegate = BasicRouterDelegate<String>;

fn delegate() -> Delegate {
    BasicRouterDelegate::new(|| SizedBox::shrink().into())
}

fn router(delegate: &Delegate) -> Router<String> {
    Router::with_default_route_information_provider(delegate.clone(), StringRouteInformationParser)
}

fn route(delegate: &Delegate) -> Option<String> {
    use incular_widgets::RouterDelegate as _;
    delegate.current_configuration()
}

fn application(router: Router<String>) -> Application {
    Application::new(move |_| router.clone().into_widget()).expect("application")
}

fn open(application: &mut Application, address: &str) {
    let url = Url::parse(address).expect("an address");
    application.handle_application_activation(ApplicationActivation::open_urls([url]));
}

#[test]
fn the_host_of_an_own_scheme_starts_the_route() {
    let delegate = delegate();
    let mut application = application(router(&delegate));
    for (address, expected) in [
        (
            "https://example.com/notes/5?edit=1#top",
            "/notes/5?edit=1#top",
        ),
        ("https://example.com", "/"),
        ("notes://today", "/today"),
        ("notes://today/", "/today"),
        ("notes://today/1?edit=1", "/today/1?edit=1"),
        ("notes://today?edit=1", "/today?edit=1"),
        ("notes:///today", "/today"),
        ("notes:today", "/today"),
    ] {
        open(&mut application, address);
        assert_eq!(route(&delegate).as_deref(), Some(expected), "{address}");
    }
}

#[test]
fn files_are_not_followed() {
    let delegate = delegate();
    let mut application = application(router(&delegate));
    open(&mut application, "file:///tmp/a.txt");
    assert_eq!(route(&delegate).as_deref(), Some("/"));
}

#[test]
fn a_link_from_before_the_router_names_its_first_route() {
    let mut application = Application::new(|_| Widget::from(SizedBox::shrink())).unwrap();
    open(&mut application, "notes://today");
    // It goes before the route the app was left at.
    let scope = RestorationScope::root(Rc::new(Saved::default()));
    let key = RestorationKey::new("route").unwrap();
    scope.set_json(&key, RouteInformation::new("/saved").to_json());
    let (first, second) = (delegate(), delegate());
    let first_router = router(&first)
        .restoration_scope(scope.clone(), key.clone())
        .into_widget();
    assert_eq!(route(&first).as_deref(), Some("/today"));
    let second_router = router(&second).into_widget();
    assert_eq!(route(&second).as_deref(), Some("/"));

    // The outermost router follows the next one too.
    open(&mut application, "notes://tomorrow");
    assert_eq!(route(&first).as_deref(), Some("/tomorrow"));
    assert_eq!(route(&second).as_deref(), Some("/"));
    drop((first_router, second_router));
}

#[test]
fn an_app_can_keep_links_from_its_router() {
    let delegate = delegate();
    let mut application = application(router(&delegate));
    let provider = Rc::new(MemoryRouteInformationProvider::root());
    let bridge = application.bridge_activation_routes(provider.clone(), |_| {
        Some(RouteInformation::new("/bridged"))
    });
    open(&mut application, "notes://today");
    assert_eq!(route(&delegate).as_deref(), Some("/"));
    assert_eq!(provider.value().location(), "/bridged");

    // The app reads the links itself from here on, so they wait for it.
    drop(bridge);
    open(&mut application, "notes://today");
    assert_eq!(route(&delegate).as_deref(), Some("/"));
    application.set_link_routing(true);
    open(&mut application, "notes://today");
    assert_eq!(route(&delegate).as_deref(), Some("/today"));
}

#[test]
fn a_declared_scheme_makes_the_argument_a_link() {
    let mut application = application(router(&delegate()));
    application.set_launch_activation(LaunchActivation::new(["notes://today".into()]));
    application.declare_links(DeclaredLinks::parse("com.example.notes other"));
    assert!(application.launch_activation().urls().is_empty());
    application.declare_links(DeclaredLinks::parse("com.example.notes notes"));
    let launch = application.launch_activation();
    assert_eq!(launch.urls()[0].as_str(), "notes://today");
    assert_eq!(launch.arguments().len(), 1);
}
