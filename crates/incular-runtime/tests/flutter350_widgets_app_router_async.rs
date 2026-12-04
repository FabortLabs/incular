use std::{cell::RefCell, collections::VecDeque, rc::Rc};

use incular_config::Constraints;
use incular_core::{RestorationBackend, RestorationKey, RestorationScope, Size};
use incular_runtime::Runtime;
use incular_widgets::{
    BasicRouterDelegate, MemoryRouteInformationProvider, NavigationNotificationKind,
    RootBackButtonDispatcher, RouteInformation, RouteInformationParser, RouteWork, Router,
    RouterConfig, RouterDelegate, RouterDelegateListener, RouterDelegateSubscription, RouterError,
    Text, UiCompleter, UiFuture, Widget, WidgetsApp,
};

type ParseQueue =
    Rc<RefCell<VecDeque<(RouteInformation, UiCompleter<RouteInformation, RouterError>)>>>;
type DelegateQueue = Rc<RefCell<VecDeque<(RouteInformation, UiCompleter<(), RouterError>)>>>;

type NotificationLog = Rc<RefCell<Vec<(NavigationNotificationKind, Option<RouteInformation>)>>>;

struct AsyncParser(ParseQueue);

impl RouteInformationParser<RouteInformation> for AsyncParser {
    fn parse_route_information_work(
        &self,
        route: &RouteInformation,
    ) -> RouteWork<RouteInformation> {
        let (future, complete) = UiFuture::pending();
        self.0.borrow_mut().push_back((route.clone(), complete));
        RouteWork::from_future(future)
    }

    fn restore_route_information(
        &self,
        route: &RouteInformation,
    ) -> Result<RouteInformation, RouterError> {
        Ok(route.clone())
    }
}

struct AsyncDelegate {
    text: Rc<RefCell<String>>,
    requests: DelegateQueue,
    listeners: BasicRouterDelegate<RouteInformation>,
}

impl RouterDelegate<RouteInformation> for AsyncDelegate {
    fn build(&self) -> Widget {
        Text::new(self.text.borrow().clone()).into()
    }

    fn current_configuration(&self) -> Option<RouteInformation> {
        None
    }

    fn set_new_route_path(&self, _: RouteInformation) -> Result<(), RouterError> {
        panic!("the asynchronous delegate must not use the synchronous hook")
    }

    fn set_new_route_path_work(&self, route: RouteInformation) -> RouteWork<()> {
        let (future, complete) = UiFuture::pending();
        self.requests.borrow_mut().push_back((route, complete));
        RouteWork::from_future(future)
    }

    fn set_initial_route_path_work(&self, route: RouteInformation) -> RouteWork<()> {
        self.set_new_route_path_work(route)
    }

    fn pop_route(&self) -> bool {
        false
    }

    fn subscribe(&self, listener: RouterDelegateListener) -> RouterDelegateSubscription {
        self.listeners.subscribe(listener)
    }
}

fn uri(path: &str) -> RouteInformation {
    RouteInformation::from_platform_uri(path.to_owned(), path.to_owned(), None)
}

struct Harness {
    parses: ParseQueue,
    delegate_requests: DelegateQueue,
    provider: MemoryRouteInformationProvider,
    dispatcher: RootBackButtonDispatcher,
    text: Rc<RefCell<String>>,
    notifications: NotificationLog,
}

impl Harness {
    fn new() -> (
        Self,
        Runtime,
        incular_widgets::NavigationNotificationSubscription,
    ) {
        Self::with_restoration(None)
    }

    fn with_restoration(
        restoration: Option<(RestorationScope, RestorationKey)>,
    ) -> (
        Self,
        Runtime,
        incular_widgets::NavigationNotificationSubscription,
    ) {
        let harness = Self {
            parses: Default::default(),
            delegate_requests: Default::default(),
            provider: MemoryRouteInformationProvider::new(uri("initial")),
            dispatcher: RootBackButtonDispatcher::new(),
            text: Rc::new(RefCell::new("waiting".into())),
            notifications: Default::default(),
        };
        let delegate = AsyncDelegate {
            text: harness.text.clone(),
            requests: harness.delegate_requests.clone(),
            listeners: BasicRouterDelegate::new(|| Text::new("unreachable").into()),
        };
        let config = RouterConfig::with_provider_parser(
            delegate,
            harness.provider.clone(),
            AsyncParser(harness.parses.clone()),
        )
        .with_back_button_dispatcher(harness.dispatcher.clone());
        let mut router = Router::from_config(config);
        if let Some((scope, key)) = restoration {
            router = router.restoration_scope(scope, key);
        }
        let notifications = harness.notifications.clone();
        let lease = router.on_navigation_notification(move |note| {
            notifications
                .borrow_mut()
                .push((note.kind, note.route_information));
        });
        let runtime = Runtime::new(WidgetsApp::router(router).into()).unwrap();
        (harness, runtime, lease)
    }

    fn complete_parse(&self, name: &str) {
        let (route, complete) = self.parses.borrow_mut().pop_front().unwrap();
        assert_eq!(route.uri(), name);
        assert!(complete.complete(route));
    }

    fn complete_delegate(&self, name: &str) {
        let (route, complete) = self.delegate_requests.borrow_mut().pop_front().unwrap();
        assert_eq!(route.uri(), name);
        *self.text.borrow_mut() = route.uri().to_owned();
        assert!(complete.complete(()));
    }

    fn committed(&self) -> Vec<String> {
        self.notifications
            .borrow()
            .iter()
            .filter(|(kind, _)| *kind == NavigationNotificationKind::RouteInformationChanged)
            .map(|(_, route)| route.as_ref().unwrap().uri().to_owned())
            .collect()
    }
}

fn expect_frame(runtime: &mut Runtime, label: &str) {
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    let labels: Vec<_> = runtime
        .tree()
        .semantics()
        .iter()
        .filter_map(|(_, node)| node.label.as_deref())
        .collect();
    assert_eq!(labels, [label]);
}

#[test]
fn a_pending_parse_and_delegate_keep_the_previous_route_visible() {
    let (h, mut runtime, _lease) = Harness::new();
    expect_frame(&mut runtime, "waiting");
    h.complete_parse("initial");
    expect_frame(&mut runtime, "waiting");
    assert!(h.committed().is_empty());
    h.complete_delegate("initial");
    expect_frame(&mut runtime, "initial");
    assert_eq!(h.committed(), ["initial"]);

    h.provider.set_value(uri("update"));
    expect_frame(&mut runtime, "initial");
    h.complete_parse("update");
    expect_frame(&mut runtime, "initial");
    h.complete_delegate("update");
    expect_frame(&mut runtime, "update");
    assert_eq!(h.committed(), ["initial", "update"]);
}

#[test]
fn superseded_parse_never_reaches_the_delegate_even_before_the_newer_parse_finishes() {
    let (h, mut runtime, _lease) = Harness::new();
    expect_frame(&mut runtime, "waiting");
    h.provider.set_value(uri("update"));
    expect_frame(&mut runtime, "waiting");
    h.complete_parse("initial");
    expect_frame(&mut runtime, "waiting");
    assert!(h.delegate_requests.borrow().is_empty());
    assert!(h.notifications.borrow().is_empty());

    h.complete_parse("update");
    h.complete_delegate("update");
    expect_frame(&mut runtime, "update");
    assert_eq!(h.committed(), ["update"]);
}

#[test]
fn stale_delegate_and_parser_errors_do_not_report_or_rebuild() {
    let (h, mut runtime, _lease) = Harness::new();
    expect_frame(&mut runtime, "waiting");
    h.complete_parse("initial");
    h.provider.set_value(uri("stale"));
    h.provider.set_value(uri("current"));
    let (_, obsolete_delegate) = h.delegate_requests.borrow_mut().pop_front().unwrap();
    assert!(obsolete_delegate.complete_error(RouterError::Delegate("stale".into())));
    let (_, obsolete_parser) = h.parses.borrow_mut().pop_front().unwrap();
    assert!(obsolete_parser.complete_error(RouterError::Parse("stale".into())));
    expect_frame(&mut runtime, "waiting");
    assert!(h.notifications.borrow().is_empty());

    h.complete_parse("current");
    h.complete_delegate("current");
    expect_frame(&mut runtime, "current");
    assert_eq!(h.committed(), ["current"]);
}

#[test]
fn starting_back_dispatch_and_dropping_the_runtime_cancel_pending_route_work() {
    let (h, mut runtime, _lease) = Harness::new();
    expect_frame(&mut runtime, "waiting");
    assert!(!h.dispatcher.dispatch_back());
    h.complete_parse("initial");
    assert!(h.delegate_requests.borrow().is_empty());

    h.provider.set_value(uri("update"));
    drop(runtime);
    h.complete_parse("update");
    assert!(h.delegate_requests.borrow().is_empty());
    assert!(h.committed().is_empty());
}

#[test]
fn a_current_rejection_reports_once_and_leaves_the_committed_route_visible() {
    let (h, mut runtime, _lease) = Harness::new();
    h.complete_parse("initial");
    h.complete_delegate("initial");
    expect_frame(&mut runtime, "initial");

    h.provider.set_value(uri("reject"));
    h.complete_parse("reject");
    let (route, completion) = h.delegate_requests.borrow_mut().pop_front().unwrap();
    assert!(completion.complete_error(RouterError::Delegate("rejected".into())));
    assert!(!completion.complete(()));
    expect_frame(&mut runtime, "initial");
    assert_eq!(
        *h.notifications.borrow(),
        [
            (
                NavigationNotificationKind::RouteInformationChanged,
                Some(uri("initial"))
            ),
            (NavigationNotificationKind::ParseFailed, Some(route)),
        ]
    );
    h.provider.set_value(uri("recover"));
    h.complete_parse("recover");
    h.complete_delegate("recover");
    expect_frame(&mut runtime, "recover");
}

struct TestRestoration(RefCell<Option<serde_json::Value>>);

impl RestorationBackend for TestRestoration {
    fn read_value(&self, _: &[RestorationKey]) -> Option<serde_json::Value> {
        self.0.borrow().clone()
    }

    fn write_value(&self, _: &[RestorationKey], value: serde_json::Value) {
        self.0.replace(Some(value));
    }

    fn remove_value(&self, _: &[RestorationKey]) {
        self.0.take();
    }
}

#[test]
fn a_failed_deferred_restore_falls_back_once_without_losing_the_initial_route() {
    let storage = Rc::new(TestRestoration(RefCell::new(Some(uri("saved").to_json()))));
    let (h, mut runtime, _lease) = Harness::with_restoration(Some((
        RestorationScope::root(storage.clone()),
        RestorationKey::new("router").unwrap(),
    )));
    expect_frame(&mut runtime, "waiting");
    let (route, restore) = h.parses.borrow_mut().pop_front().unwrap();
    assert_eq!(route.uri(), "saved");
    assert!(h.parses.borrow().is_empty());

    assert!(restore.complete_error(RouterError::Parse("obsolete save".into())));
    expect_frame(&mut runtime, "waiting");
    assert_eq!(
        *h.notifications.borrow(),
        [(NavigationNotificationKind::ParseFailed, Some(route))]
    );

    h.complete_parse("initial");
    h.complete_delegate("initial");
    expect_frame(&mut runtime, "initial");
    assert_eq!(h.committed(), ["initial"]);
    assert_eq!(*storage.0.borrow(), Some(uri("initial").to_json()));
}
