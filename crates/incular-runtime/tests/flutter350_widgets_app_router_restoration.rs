use std::{cell::RefCell, collections::HashMap, rc::Rc};

use incular_config::{Constraints, TextDirection};
use incular_core::{RestorationBackend, RestorationKey, RestorationScope, Size};
use incular_runtime::Runtime;
use incular_widgets::{
    BasicRouterDelegate, Builder, MemoryRouteInformationProvider, RouteInformation,
    RouteInformationListener, RouteInformationProvider, RouteInformationReportingType,
    RouteInformationSubscription, Router, RouterDelegate, RouterDelegateListener,
    RouterDelegateSubscription, RouterError, StringRouteInformationParser, Text,
    UnmanagedRestorationScope, Widget, current_restoration_scope,
};
use serde_json::Value;

#[derive(Default)]
struct Store(RefCell<HashMap<Vec<RestorationKey>, Value>>);

impl Store {
    fn checkpoint(&self) -> Rc<Self> {
        Rc::new(Self(RefCell::new(self.0.borrow().clone())))
    }

    fn stored_route(&self) -> Option<String> {
        let data = self.0.borrow();
        let value = data.get(&[restoration_key("router"), restoration_key("route")][..])?;
        Some(
            RouteInformation::from_json(value)
                .unwrap()
                .location()
                .to_owned(),
        )
    }
}

impl RestorationBackend for Store {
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

fn restoration_key(name: &str) -> RestorationKey {
    RestorationKey::new(name).unwrap()
}

fn with_checkpoint(store: Rc<Store>, router: Widget) -> Widget {
    UnmanagedRestorationScope::with_scope(RestorationScope::root(store), router).into()
}

#[derive(Clone)]
struct TestProvider(MemoryRouteInformationProvider);

impl TestProvider {
    fn new() -> Self {
        Self(MemoryRouteInformationProvider::new("/home"))
    }

    fn incoming(&self, route: &str) {
        self.0.set_value(route);
    }
}

impl RouteInformationProvider for TestProvider {
    fn value(&self) -> RouteInformation {
        self.0.value()
    }

    fn set_platform_route_information(&self, information: RouteInformation) {
        self.0.set_platform_route_information(information);
    }

    fn subscribe(&self, listener: RouteInformationListener) -> RouteInformationSubscription {
        self.0.subscribe(listener)
    }

    // This provider represents the platform's last incoming value, as in
    // the pinned Flutter fixture. Router reports must not move it.
    fn router_reports_new_route_information(
        &self,
        _: RouteInformation,
        _: RouteInformationReportingType,
    ) -> Result<(), RouterError> {
        Ok(())
    }
}

#[derive(Default)]
struct Paths {
    current: Option<String>,
    incoming: Vec<String>,
    restored: Vec<String>,
}

#[derive(Clone)]
struct TestDelegate {
    paths: Rc<RefCell<Paths>>,
    source: BasicRouterDelegate<String>,
}

impl TestDelegate {
    fn new() -> Self {
        Self {
            paths: Rc::new(RefCell::new(Paths::default())),
            source: BasicRouterDelegate::new(|| unreachable!("this adapter builds the widget")),
        }
    }

    fn direct_update(&self, configuration: &str) {
        self.paths.borrow_mut().current = Some(configuration.to_owned());
        self.source.notify();
    }

    fn verify(&self, incoming: &[&str], restored: &[&str]) {
        let paths = self.paths.borrow();
        assert_eq!(&paths.incoming, incoming);
        assert_eq!(&paths.restored, restored);
    }
}

impl RouterDelegate<String> for TestDelegate {
    fn build(&self) -> Widget {
        let label = format!(
            "Current config: {}",
            self.paths.borrow().current.as_deref().unwrap_or("null")
        );
        Builder::new(move |context| {
            let scope = current_restoration_scope(context).expect("router child scope");
            assert_eq!(scope.path().last().unwrap().as_str(), "router");
            Widget::from(Text::new(&label).text_direction(TextDirection::Ltr)).with_key("route")
        })
        .into()
    }

    fn current_configuration(&self) -> Option<String> {
        self.paths.borrow().current.clone()
    }

    fn set_new_route_path(&self, configuration: String) -> Result<(), RouterError> {
        let mut paths = self.paths.borrow_mut();
        paths.current = Some(configuration.clone());
        paths.incoming.push(configuration);
        Ok(())
    }

    fn set_restored_route_path(&self, configuration: String) -> Result<(), RouterError> {
        let mut paths = self.paths.borrow_mut();
        paths.current = Some(configuration.clone());
        paths.restored.push(configuration);
        Ok(())
    }

    fn pop_route(&self) -> bool {
        false
    }

    fn subscribe(&self, listener: RouterDelegateListener) -> RouterDelegateSubscription {
        self.source.subscribe(listener)
    }
}

fn router(delegate: TestDelegate, provider: Option<TestProvider>) -> Widget {
    let router = if let Some(provider) = provider {
        Router::with_provider_parser(delegate, provider, StringRouteInformationParser)
    } else {
        Router::with_route_information_parser(delegate, StringRouteInformationParser)
    };
    router.restoration_id(restoration_key("router")).into()
}

fn frame(runtime: &mut Runtime, value: &str) {
    runtime
        .run_frame(Constraints::tight(Size::new(500., 75.)))
        .unwrap();
    let text = format!("Current config: {value}");
    let labels: Vec<_> = runtime
        .tree()
        .semantics()
        .iter()
        .filter_map(|(_, node)| node.label.as_deref())
        .collect();
    assert_eq!(labels, [text]);
}

fn rollback(runtime: &mut Runtime, store: Rc<Store>, same_router: Widget) {
    let root = runtime.tree().root().unwrap();
    runtime
        .tree_mut()
        .update(root, with_checkpoint(store, same_router))
        .unwrap();
}

#[test]
fn a_provider_free_router_restores_on_relaunch_and_live_checkpoint_replacement() {
    let store = Rc::new(Store::default());
    let delegate = TestDelegate::new();
    let mut runtime = Runtime::new(with_checkpoint(
        store.clone(),
        router(delegate.clone(), None),
    ))
    .unwrap();
    frame(&mut runtime, "null");
    delegate.verify(&[], &[]);
    assert_eq!(store.stored_route(), None);

    delegate.direct_update("/foo");
    frame(&mut runtime, "/foo");
    delegate.verify(&[], &[]);
    assert_eq!(store.stored_route().as_deref(), Some("/foo"));

    let saved = store.checkpoint();
    let fresh = TestDelegate::new();
    let mounted_router = router(fresh.clone(), None);
    let mut runtime = Runtime::new(with_checkpoint(saved.clone(), mounted_router.clone())).unwrap();
    frame(&mut runtime, "/foo");
    fresh.verify(&[], &["/foo"]);

    let older = saved.checkpoint();
    let element = runtime.tree().element_with_key(&"route".into()).unwrap();
    fresh.direct_update("/bar");
    frame(&mut runtime, "/bar");
    fresh.verify(&[], &["/foo"]);
    assert_eq!(saved.stored_route().as_deref(), Some("/bar"));

    rollback(&mut runtime, older.clone(), mounted_router);
    frame(&mut runtime, "/foo");
    fresh.verify(&[], &["/foo", "/foo"]);
    assert_eq!(
        runtime.tree().element_with_key(&"route".into()),
        Some(element)
    );
    assert_eq!(older.stored_route().as_deref(), Some("/foo"));
}

#[test]
fn a_saved_route_beats_the_current_provider_at_both_relaunch_and_live_rollback() {
    let store = Rc::new(Store::default());
    let delegate = TestDelegate::new();
    let provider = TestProvider::new();
    let mut runtime = Runtime::new(with_checkpoint(
        store.clone(),
        router(delegate.clone(), Some(provider.clone())),
    ))
    .unwrap();
    frame(&mut runtime, "/home");
    delegate.verify(&["/home"], &[]);

    provider.incoming("/foo");
    frame(&mut runtime, "/foo");
    delegate.verify(&["/home", "/foo"], &[]);
    assert_eq!(store.stored_route().as_deref(), Some("/foo"));

    let saved = store.checkpoint();
    let fresh = TestDelegate::new();
    let fresh_provider = TestProvider::new();
    let mounted_router = router(fresh.clone(), Some(fresh_provider.clone()));
    let mut runtime = Runtime::new(with_checkpoint(saved.clone(), mounted_router.clone())).unwrap();
    frame(&mut runtime, "/foo");
    assert_eq!(fresh_provider.value().location(), "/home");
    fresh.verify(&[], &["/foo"]);

    let older = saved.checkpoint();
    let element = runtime.tree().element_with_key(&"route".into()).unwrap();
    fresh_provider.incoming("/bar");
    frame(&mut runtime, "/bar");
    fresh.verify(&["/bar"], &["/foo"]);
    assert_eq!(saved.stored_route().as_deref(), Some("/bar"));

    rollback(&mut runtime, older.clone(), mounted_router);
    frame(&mut runtime, "/foo");
    assert_eq!(fresh_provider.value().location(), "/bar");
    fresh.verify(&["/bar"], &["/foo", "/foo"]);
    assert_eq!(
        runtime.tree().element_with_key(&"route".into()),
        Some(element)
    );
    assert_eq!(older.stored_route().as_deref(), Some("/foo"));
}

#[test]
fn a_late_platform_parse_cannot_overwrite_a_mounted_rollback() {
    use incular_widgets::{RouteInformationParser, RouteWork, UiCompleter, UiFuture};

    struct DelayedParser(Rc<RefCell<Option<UiCompleter<String, RouterError>>>>);

    impl RouteInformationParser<String> for DelayedParser {
        fn parse_route_information_work(&self, input: &RouteInformation) -> RouteWork<String> {
            if input.location() == "/pending" {
                let (future, complete) = UiFuture::pending();
                assert!(self.0.replace(Some(complete)).is_none());
                RouteWork::from_future(future)
            } else {
                RouteWork::ready(Ok(input.location().to_owned()))
            }
        }

        fn restore_route_information(
            &self,
            input: &String,
        ) -> Result<RouteInformation, RouterError> {
            Ok(RouteInformation::new(input))
        }
    }

    let store = Rc::new(Store::default());
    let old = store.checkpoint();
    old.write_value(
        &[restoration_key("router"), restoration_key("route")],
        RouteInformation::new("/foo").to_json(),
    );
    let delegate = TestDelegate::new();
    let provider = TestProvider::new();
    let completion = Rc::new(RefCell::new(None));
    let widget: Widget = Router::with_provider_parser(
        delegate.clone(),
        provider.clone(),
        DelayedParser(completion.clone()),
    )
    .restoration_id(restoration_key("router"))
    .into();
    let mut runtime = Runtime::new(with_checkpoint(store.clone(), widget.clone())).unwrap();
    frame(&mut runtime, "/home");
    provider.incoming("/bar");
    frame(&mut runtime, "/bar");
    provider.incoming("/pending");
    frame(&mut runtime, "/bar");

    rollback(&mut runtime, old.clone(), widget);
    frame(&mut runtime, "/foo");
    assert!(
        completion
            .borrow_mut()
            .take()
            .unwrap()
            .complete("/pending".into())
    );
    frame(&mut runtime, "/foo");
    delegate.verify(&["/home", "/bar"], &["/foo"]);
    assert_eq!(old.stored_route().as_deref(), Some("/foo"));
    assert_eq!(provider.value().location(), "/pending");
}
