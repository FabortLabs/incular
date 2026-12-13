use std::{cell::RefCell, rc::Rc, sync::Arc, time::Duration};

use incular_config::{Constraints, TextDirection};
use incular_core::{
    InputEvent, Offset, PointerPhase, RestorationKey, RestorationScope, Size, time::Instant,
};
use incular_navigation::{
    ModalRoute, Navigator, NavigatorRestoration, Page, PageKey, PageRouteBuilder, RestorableRoute,
    RestorableRouteBuildError, RestorableRouteFuture, RestorableRouteFutureError,
    RestorableRouteId, Route, RouteRegistry, RouteScopeKey, RouteSettings,
};
use incular_platform::WindowOptions;
use incular_runtime::{
    Application, InMemoryRestorationStore, Restorable, RestorationConfig, RouteOutlet, Runtime,
};
use incular_widgets::{
    Builder, Directionality, GestureDetector, HitTestBehavior, SizedBox, Stack, Text, Widget,
    internal::Key,
};
use serde_json::{Value, json};

const VIEW: Size = Size {
    width: 120.,
    height: 90.,
};

fn key(value: &str) -> RestorationKey {
    RestorationKey::new(value).unwrap()
}

fn recipe(name: &str, argument: Value) -> RestorableRoute {
    RestorableRoute::new(RestorableRouteId::new(name).unwrap(), argument)
        .scope_key(RouteScopeKey::new(name).unwrap())
}

fn scoped_counter(scope: &RestorationScope, name: &str) -> Restorable<u32> {
    Restorable::from_scope(
        scope.child(key("counter-routes")).child(key(name)),
        key("count"),
        0,
    )
}

fn label(name: &str, argument: Option<i64>, count: u32) -> String {
    format!(
        "{name}:{}:{count}",
        argument.map_or(String::new(), |arg| arg.to_string())
    )
}

fn counter_route(
    name: &'static str,
    scope: &RestorationScope,
    arguments: &Value,
    named: bool,
    animated: bool,
) -> Result<Route, RestorableRouteBuildError> {
    counter_route_with_scope(name, scope, arguments, named, animated, false)
}

fn counter_route_with_scope(
    name: &'static str,
    scope: &RestorationScope,
    arguments: &Value,
    named: bool,
    animated: bool,
    ambient: bool,
) -> Result<Route, RestorableRouteBuildError> {
    let arg =
        match arguments {
            Value::Null => None,
            value => Some(value.as_i64().ok_or_else(|| {
                RestorableRouteBuildError::invalid_arguments("expected an integer")
            })?),
        };
    let counter = if ambient {
        Restorable::detached(key("count"), 0_u32)
    } else {
        scoped_counter(scope, name)
    };
    let scope_owner = counter.clone();
    let control = Builder::new(move |_| {
        let increment = counter.clone();
        GestureDetector::new(SizedBox::expand().child(Text::new(label(name, arg, counter.get()))))
            .behavior(HitTestBehavior::Opaque)
            .on_tap(move || increment.update(|value| *value += 1))
            .into()
    });
    let settings = if named {
        RouteSettings::new(name).with_arguments(arguments).unwrap()
    } else {
        RouteSettings::default()
    };
    let child = if ambient {
        scope_owner.bind_to_ambient_scope(control)
    } else {
        control.into()
    };
    let child = child.with_key(name);
    let route = if animated {
        PageRouteBuilder::new(name, child)
            .transition_duration(Duration::from_millis(300))
            .reverse_transition_duration(Duration::from_millis(300))
            .build()
    } else {
        Route::new(name, child)
    };
    Ok(route.settings(settings))
}

type PageList = Restorable<Vec<(String, bool)>>;

fn page_descriptors(pages: &PageList) -> Vec<Page> {
    pages
        .get()
        .into_iter()
        .map(|(name, saved)| {
            let name = match name.as_str() {
                "home" => "home",
                "bar" => "bar",
                "p1" => "p1",
                "p2" => "p2",
                "p3" => "p3",
                unexpected => panic!("unknown fixture page {unexpected}"),
            };
            let content = Widget::with_mounted_value(
                move || {
                    let counter = Restorable::detached(key("count"), 0_u32);
                    let control = Builder::new({
                        let counter = counter.clone();
                        move |_| {
                            let increment = counter.clone();
                            GestureDetector::new(SizedBox::expand().child(Text::new(label(
                                name,
                                None,
                                counter.get(),
                            ))))
                            .behavior(HitTestBehavior::Opaque)
                            .on_tap(move || increment.update(|value| *value += 1))
                            .into()
                        }
                    });
                    counter.bind_to_ambient_scope(control)
                },
                |mounted, _| mounted.clone(),
            )
            .with_key(name);
            let page = Page::new(name, content).key(PageKey::new(name).unwrap());
            if saved {
                page.restoration_id(RouteScopeKey::new(name).unwrap())
            } else {
                page
            }
        })
        .collect()
}

fn mount_outlet(nav: &Navigator) -> (Runtime, Rc<RefCell<RouteOutlet>>, Instant) {
    let mut rt = Runtime::new(
        Directionality::new(TextDirection::Ltr, Stack::new(Vec::<Widget>::new())).into(),
    )
    .unwrap();
    let mut route_outlet = RouteOutlet::new(nav, &rt.spawner().scope());
    route_outlet.set_modal_route_scopes(true);
    let outlet = Rc::new(RefCell::new(route_outlet));
    rt.register_builder(rt.tree().root().unwrap(), {
        let outlet = outlet.clone();
        move || Directionality::new(TextDirection::Ltr, outlet.borrow().widget()).into()
    })
    .unwrap();
    let clock = Instant::now();
    rt.run_frame_at(Constraints::tight(VIEW), clock).unwrap();
    RouteOutlet::attach(&outlet, &mut rt).unwrap();
    (rt, outlet, clock)
}

struct App {
    backing: Application,
    binding: Option<NavigatorRestoration>,
    pages: Option<PageList>,
    scope: RestorationScope,
    registry: Rc<RouteRegistry>,
    nav: Navigator,
    rt: Runtime,
    outlet: Rc<RefCell<RouteOutlet>>,
    route_future: Rc<RefCell<Option<RestorableRouteFuture<i64>>>>,
    clock: Instant,
}

impl App {
    fn start(store: Arc<InMemoryRestorationStore>) -> Self {
        Self::start_with_transitions(store, false)
    }

    fn start_with_transitions(store: Arc<InMemoryRestorationStore>, animated: bool) -> Self {
        Self::start_with_options(store, animated, true, false, false)
    }

    fn start_scoped(store: Arc<InMemoryRestorationStore>, bound: bool) -> Self {
        Self::start_with_options(store, false, bound, true, false)
    }

    fn start_paged(store: Arc<InMemoryRestorationStore>) -> Self {
        Self::start_with_options(store, false, true, true, true)
    }

    fn start_with_options(
        store: Arc<InMemoryRestorationStore>,
        animated: bool,
        restore_navigator: bool,
        ambient_counters: bool,
        paged: bool,
    ) -> Self {
        let captured = Rc::new(RefCell::new(None));
        let backing = Application::new_with_restoration(
            WindowOptions::default(),
            RestorationConfig::new("org.incular.navigator-restoration", 1, store)
                .with_debounce(Duration::ZERO),
            {
                let captured = captured.clone();
                move |cx| {
                    *captured.borrow_mut() = cx.restoration_scope();
                    SizedBox::shrink().into()
                }
            },
        )
        .unwrap();
        let scope = captured.borrow_mut().take().unwrap();
        let registry = Rc::new(RouteRegistry::default());
        for name in [
            "home", "Foo", "Bar", "Anchor", "route1", "route2", "route3", "route4", "route5", "r1",
            "r2", "r3",
        ] {
            let state = scope.clone();
            registry
                .register_restorable_route(name, move |args| {
                    counter_route_with_scope(
                        name,
                        &state,
                        args,
                        true,
                        animated && name != "home",
                        ambient_counters,
                    )
                })
                .unwrap();
        }
        let factory_scope = scope.clone();
        registry
            .register_restorable_route("counter-factory", move |args| {
                let name = match args.as_str() {
                    Some("Foo") => "Foo",
                    Some("Bar") => "Bar",
                    Some("route5") => "route5",
                    _ => {
                        return Err(RestorableRouteBuildError::invalid_arguments(
                            "expected a counter route name",
                        ));
                    }
                };
                counter_route(name, &factory_scope, &Value::Null, false, false)
            })
            .unwrap();
        let route_future = Rc::new(RefCell::new(None));
        registry
            .register_restorable_route("future-owner", {
                let handle = route_future.clone();
                let scope = scope.clone();
                let child_registry = Rc::downgrade(&registry);
                move |_| {
                    let child_registry = child_registry.clone();
                    let handle = handle.clone();
                    let scope = scope.clone();
                    let displayed = incular_runtime::Signal::new(None::<i64>);
                    let owner = Builder::new(move |cx| {
                        if handle.borrow().is_none() {
                            let modal = ModalRoute::of(cx).expect("mounted future owner");
                            let future = RestorableRouteFuture::new(
                                modal.navigator(),
                                Some(scope.child(key("future-owner"))),
                                key("result-route"),
                                {
                                    let child_registry = child_registry.clone();
                                    move |nav, argument| {
                                        let registry =
                                            child_registry.upgrade().expect("registry is live");
                                        registry.navigate_restorable(
                                            nav,
                                            recipe(argument.as_str().unwrap(), Value::Null),
                                        )
                                    }
                                },
                                {
                                    let displayed = displayed.clone();
                                    move |value| {
                                        displayed.set(value);
                                    }
                                },
                            );
                            *handle.borrow_mut() = Some(future);
                        }
                        let text = displayed
                            .get()
                            .map_or_else(|| "null".into(), |value| value.to_string());
                        Text::new(format!("Return value: {text}")).into()
                    });
                    Ok(
                        Route::new("future-owner", Widget::from(owner).with_key("future-owner"))
                            .settings(RouteSettings::default()),
                    )
                }
            })
            .unwrap();

        let nav = Navigator::new();
        let pages = paged.then(|| {
            Restorable::from_scope(
                scope.child(key("page-router")),
                key("pages"),
                vec![("home".to_owned(), true)],
            )
        });
        if let Some(list) = &pages {
            nav.set_on_did_remove_page({
                let list = list.clone();
                move |page| list.update(|pages| pages.retain(|(name, _)| *name != page.name))
            });
            nav.set_declarative_pages(page_descriptors(list)).unwrap();
        }
        let binding = if restore_navigator {
            let (binding, report) =
                NavigatorRestoration::bind(&nav, &registry, scope.child(key("navigator")));
            assert_eq!(report.invalid_routes, 0);
            assert!(!report.unsupported_format);
            Some(binding)
        } else {
            None
        };
        if nav.current().is_none() {
            registry
                .navigate_restorable(&nav, recipe("home", Value::Null))
                .unwrap();
        }

        let (rt, outlet, clock) = mount_outlet(&nav);
        let mut app = Self {
            backing,
            binding,
            pages,
            scope,
            registry,
            nav,
            rt,
            outlet,
            route_future,
            clock,
        };
        app.frame();
        if ambient_counters {
            app.frame();
        }
        app
    }

    fn add_page(&mut self, name: &str, restore_state: bool) {
        let list = self.pages.as_ref().unwrap();
        list.update(|pages| pages.push((name.to_owned(), restore_state)));
        self.nav
            .set_declarative_pages(page_descriptors(list))
            .unwrap();
        self.frame();
        self.frame();
    }

    fn remove_page(&mut self, name: &str) {
        let list = self.pages.as_ref().unwrap();
        list.update(|pages| pages.retain(|(page, _)| page != name));
        self.nav
            .set_declarative_pages(page_descriptors(list))
            .unwrap();
        self.frame();
        self.frame();
    }

    fn push_page_attachment(&mut self, name: &str) {
        let route = RestorableRoute::new(RestorableRouteId::new(name).unwrap(), Value::Null);
        self.registry.navigate_restorable(&self.nav, route).unwrap();
        self.frame();
        self.frame();
    }

    fn pop_page_or_attachment(&mut self) {
        self.nav.pop().expect("mounted route");
        self.frame();
        self.frame();
    }

    fn save(mut self) {
        self.backing.shutdown();
    }

    fn frame(&mut self) {
        self.advance(16);
    }

    fn advance(&mut self, millis: u64) {
        self.clock += Duration::from_millis(millis);
        RouteOutlet::present_frame_at(
            &self.outlet,
            &mut self.rt,
            Constraints::tight(VIEW),
            self.clock,
        )
        .unwrap();
        self.rt.tree().verify_invariants().unwrap();
    }

    fn tap(&mut self) {
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            let _ = self.rt.handle_input(InputEvent::Pointer {
                phase,
                position: Offset::new(40., 30.),
            });
        }
        self.frame();
    }

    fn push(&mut self, name: &str, arg: i64) {
        self.registry
            .navigate_restorable(&self.nav, recipe(name, json!(arg)))
            .unwrap();
        self.frame();
    }

    fn mounted(&self, name: &str) -> bool {
        self.rt.tree().element_with_key(&Key::from(name)).is_some()
    }

    fn counter_is_visible(&self, name: &str, argument: Option<i64>, count: u32) -> bool {
        let expected = label(name, argument, count);
        self.rt
            .tree()
            .semantics()
            .iter()
            .any(|(_, node)| node.label.as_deref() == Some(expected.as_str()))
    }

    fn expect_counter(&self, name: &str, argument: Option<i64>, count: u32) {
        let current = self.nav.routes().pop().unwrap();
        assert_eq!(current.settings.name(), name);
        assert_eq!(current.settings.raw_arguments().as_i64(), argument);
        assert!(
            self.counter_is_visible(name, argument, count),
            "expected visible {}",
            label(name, argument, count)
        );
    }

    fn expect_home_under_foo(&self, home_survives: bool) {
        assert_eq!(self.mounted("home"), home_survives);
        assert!(!self.counter_is_visible("home", None, 1));
        if home_survives {
            assert_eq!(scoped_counter(&self.scope, "home").get(), 1);
        }
    }
}

#[test]
fn restoration_smoke_restarts_and_rolls_back_the_live_route_counter() {
    let store = Arc::new(InMemoryRestorationStore::new());
    let mut app = App::start(store.clone());
    app.expect_counter("home", None, 0);
    app.tap();
    app.expect_counter("home", None, 1);
    app.save();

    let mut app = App::start(store.clone());
    app.expect_counter("home", None, 1);
    app.tap();
    app.expect_counter("home", None, 2);
    app.save();
    let checkpoint = store.bytes().unwrap();

    let mut app = App::start(store.clone());
    app.tap();
    app.expect_counter("home", None, 3);
    app.save();
    assert_ne!(store.bytes().as_deref(), Some(checkpoint.as_slice()));

    store.set_bytes(Some(checkpoint));
    App::start(store).expect_counter("home", None, 2);
}

fn factory_recipe() -> RestorableRoute {
    recipe("counter-factory", json!("Foo")).scope_key(RouteScopeKey::new("Foo").unwrap())
}

fn expect_foo(app: &App, named: bool, count: u32) {
    if named {
        app.expect_counter("Foo", Some(3), count);
    } else {
        let current = app.nav.current().unwrap();
        assert_eq!(current.settings.name_option(), None);
        assert!(current.settings.raw_arguments().is_null());
        assert!(app.counter_is_visible("Foo", None, count));
        let recipe = app.nav.current_restorable_route().unwrap();
        assert_eq!(
            recipe.route_id,
            RestorableRouteId::new("counter-factory").unwrap()
        );
        assert_eq!(recipe.arguments, json!("Foo"));
    }
}

fn route_change_round_trip(home_survives: bool, named: bool, change: impl FnOnce(&mut App)) {
    let store = Arc::new(InMemoryRestorationStore::new());
    let mut app = App::start(store.clone());
    app.expect_counter("home", None, 0);
    if home_survives {
        app.tap();
        app.expect_counter("home", None, 1);
    }
    change(&mut app);
    app.frame();
    app.expect_home_under_foo(home_survives);
    expect_foo(&app, named, 0);
    app.tap();
    expect_foo(&app, named, 1);
    app.save();

    let app = App::start(store.clone());
    app.expect_home_under_foo(home_survives);
    expect_foo(&app, named, 1);
    app.save();
    let checkpoint = store.bytes().unwrap();

    let mut app = App::start(store.clone());
    app.tap();
    expect_foo(&app, named, 2);
    if named {
        app.push("Bar", 4);
        app.expect_counter("Bar", Some(4), 0);
    } else {
        app.registry
            .navigate_restorable(&app.nav, recipe("Bar", Value::Null))
            .unwrap();
        app.frame();
        app.expect_counter("Bar", None, 0);
    }
    app.save();

    store.set_bytes(Some(checkpoint));
    let mut app = App::start(store);
    assert!(!app.mounted("Bar"));
    app.expect_home_under_foo(home_survives);
    expect_foo(&app, named, 1);
    if home_survives {
        let popped = app.nav.pop().unwrap();
        assert_eq!(popped.settings.name_option(), named.then_some("Foo"));
        app.frame();
        app.expect_counter("home", None, 1);
    }
}

#[test]
fn restorable_named_push_preserves_covered_route_state_and_argument() {
    route_change_round_trip(true, true, |app| app.push("Foo", 3));
}

#[test]
fn restorable_named_push_and_remove_until_does_not_resurrect_the_root() {
    route_change_round_trip(false, true, |app| {
        app.registry
            .navigate_restorable_and_remove_until(&app.nav, recipe("Foo", json!(3)), |_| false)
            .unwrap();
    });
}

#[test]
fn a_rebound_navigator_saves_recipe_state_to_only_the_new_scope() {
    let store = Arc::new(InMemoryRestorationStore::new());
    let mut app = App::start(store.clone());
    let original_scope = app.scope.child(key("navigator"));
    let storage_key = key("stack");
    let original = original_scope.get_json(&storage_key).unwrap();
    let new_scope = app.scope.child(key("second-navigator"));
    let (rebound, report) = NavigatorRestoration::bind(&app.nav, &app.registry, new_scope.clone());
    assert_eq!(report.restored_routes, 0);
    assert_eq!(new_scope.get_json(&storage_key), Some(original.clone()));

    app.push("Foo", 3);
    assert!(app.nav.set_current_restorable_state(json!({"tab": 2})));
    let data = new_scope.get_json(&storage_key).unwrap();
    assert_eq!(data["routes"][1]["state"], json!({"tab": 2}));
    assert_eq!(
        original_scope.get_json(&storage_key),
        Some(original.clone())
    );
    drop(rebound);
    assert!(app.nav.set_current_restorable_state(json!({"tab": 4})));
    assert_eq!(new_scope.get_json(&storage_key), Some(data));
    assert_eq!(original_scope.get_json(&storage_key), Some(original));
    app.save();
    assert!(store.bytes().is_some());
}

#[test]
fn restorable_named_replacement_keeps_only_the_incoming_counter() {
    route_change_round_trip(false, true, |app| {
        app.registry
            .navigate_restorable_replacement(&app.nav, recipe("Foo", json!(3)))
            .unwrap()
            .unwrap();
    });
}

#[test]
fn restorable_named_pop_and_push_removes_the_previous_root() {
    route_change_round_trip(false, true, |app| {
        app.registry
            .pop_and_navigate_restorable(&app.nav, recipe("Foo", json!(3)))
            .unwrap()
            .unwrap();
    });
}

#[test]
fn restorable_factory_push_keeps_the_factory_argument_out_of_route_settings() {
    route_change_round_trip(true, false, |app| {
        app.registry
            .navigate_restorable(&app.nav, factory_recipe())
            .unwrap();
    });
}

#[test]
fn restorable_factory_push_also_mounts_immediately() {
    let mut app = App::start(Arc::new(InMemoryRestorationStore::new()));
    app.tap();
    app.expect_counter("home", None, 1);
    app.registry
        .navigate_restorable(&app.nav, factory_recipe())
        .unwrap();
    app.frame();
    expect_foo(&app, false, 0);
    app.expect_home_under_foo(true);
}

#[test]
fn restorable_factory_replacement_restores_the_same_anonymous_route() {
    route_change_round_trip(false, false, |app| {
        app.registry
            .navigate_restorable_replacement(&app.nav, factory_recipe())
            .unwrap()
            .unwrap();
    });
}

#[test]
fn restorable_factory_replacement_also_mounts_immediately() {
    let mut app = App::start(Arc::new(InMemoryRestorationStore::new()));
    app.tap();
    app.expect_counter("home", None, 1);
    app.registry
        .navigate_restorable_replacement(&app.nav, factory_recipe())
        .unwrap()
        .unwrap();
    app.frame();
    expect_foo(&app, false, 0);
    app.expect_home_under_foo(false);
}

#[test]
fn restorable_factory_bulk_push_does_not_restore_a_retired_root() {
    route_change_round_trip(false, false, |app| {
        app.registry
            .navigate_restorable_and_remove_until(&app.nav, factory_recipe(), |_| false)
            .unwrap();
    });
}

#[test]
fn failed_restorable_replacement_and_pop_and_push_leave_the_saved_history_unchanged() {
    let mut app = App::start(Arc::new(InMemoryRestorationStore::new()));
    app.tap();
    let initial = app.nav.restoration_snapshot();
    let current = app.nav.current().unwrap().id;
    assert!(
        app.registry
            .navigate_restorable_replacement(&app.nav, recipe("Foo", json!(true)))
            .is_err()
    );
    assert!(
        app.registry
            .pop_and_navigate_restorable(&app.nav, recipe("Foo", json!(true)))
            .is_err()
    );
    app.nav
        .set_pop_guard(|_| incular_navigation::PopDecision::Deny);
    assert!(
        app.registry
            .pop_and_navigate_restorable(&app.nav, recipe("Foo", json!(3)))
            .unwrap()
            .is_none()
    );
    app.frame();
    assert_eq!(app.nav.current().unwrap().id, current);
    assert_eq!(app.nav.restoration_snapshot(), initial);
    app.expect_counter("home", None, 1);
}

#[test]
fn restorable_factory_bulk_push_mounts_the_new_root() {
    let mut app = App::start(Arc::new(InMemoryRestorationStore::new()));
    app.tap();
    app.expect_counter("home", None, 1);
    app.registry
        .navigate_restorable_and_remove_until(&app.nav, factory_recipe(), |_| false)
        .unwrap();
    app.frame();
    expect_foo(&app, false, 0);
    app.expect_home_under_foo(false);
}

fn replace_current_with_factory(app: &mut App) {
    let current = app.nav.current().unwrap();
    assert_eq!(current.settings.name(), "home");
    app.registry
        .replace_restorable(&app.nav, current.id, factory_recipe())
        .unwrap()
        .unwrap();
}

#[test]
fn a_factory_route_replaced_in_place_is_restorable() {
    route_change_round_trip(false, false, replace_current_with_factory);
}

#[test]
fn a_factory_route_replaced_in_place_mounts_without_a_push() {
    let mut app = App::start(Arc::new(InMemoryRestorationStore::new()));
    app.expect_counter("home", None, 0);
    replace_current_with_factory(&mut app);
    app.frame();
    expect_foo(&app, false, 0);
    app.expect_home_under_foo(false);
}

fn replace_beneath_anchor(app: &mut App) {
    let home = app.nav.current().unwrap().id;
    assert_eq!(
        app.registry
            .replace_restorable_route_below(&app.nav, home, factory_recipe())
            .unwrap(),
        None
    );
    app.registry
        .navigate_restorable(&app.nav, recipe("Anchor", Value::Null))
        .unwrap();
    app.frame();
    app.tap();
    app.expect_counter("Anchor", None, 1);
    assert!(app.mounted("home"));
    assert!(!app.counter_is_visible("home", None, 0));
    let anchor = app.nav.current().unwrap();
    assert_eq!(anchor.settings.name(), "Anchor");
    let anchor_key = Key::from("Anchor");
    let retained = app.rt.tree().element_with_key(&anchor_key).unwrap();
    app.registry
        .replace_restorable_route_below(&app.nav, anchor.id, factory_recipe())
        .unwrap()
        .unwrap();
    app.frame();
    assert_eq!(app.nav.current().unwrap().id, anchor.id);
    assert_eq!(app.rt.tree().element_with_key(&anchor_key), Some(retained));
    assert_replaced_beneath_anchor(app, 1);
}

fn assert_replaced_beneath_anchor(app: &App, anchor_count: u32) {
    assert!(!app.mounted("home"));
    assert!(app.mounted("Foo"));
    assert!(!app.counter_is_visible("Foo", None, 0));
    app.expect_counter("Anchor", None, anchor_count);
}

#[test]
fn replacing_below_an_anchor_keeps_its_live_element_and_restores_both_counters() {
    let store = Arc::new(InMemoryRestorationStore::new());
    let mut app = App::start(store.clone());
    app.expect_counter("home", None, 0);
    replace_beneath_anchor(&mut app);
    app.tap();
    app.expect_counter("Anchor", None, 2);
    app.save();
    let checkpoint = store.bytes().unwrap();

    let mut app = App::start(store.clone());
    assert_replaced_beneath_anchor(&app, 2);
    app.tap();
    app.expect_counter("Anchor", None, 3);
    app.registry
        .navigate_restorable(&app.nav, recipe("Bar", Value::Null))
        .unwrap();
    app.frame();
    app.expect_counter("Bar", None, 0);
    app.save();

    store.set_bytes(Some(checkpoint));
    let mut app = App::start(store);
    assert!(!app.mounted("Bar"));
    assert_replaced_beneath_anchor(&app, 2);
    assert_eq!(app.nav.pop().unwrap().settings.name(), "Anchor");
    app.frame();
    expect_foo(&app, false, 0);
}

#[test]
fn replacing_below_an_anchor_also_mounts_the_new_predecessor() {
    let mut app = App::start(Arc::new(InMemoryRestorationStore::new()));
    app.expect_counter("home", None, 0);
    replace_beneath_anchor(&mut app);
    app.nav.pop().unwrap();
    app.frame();
    expect_foo(&app, false, 0);
}

fn push_named_without_arguments(app: &mut App, name: &str) {
    app.registry
        .navigate_restorable(&app.nav, recipe(name, Value::Null))
        .unwrap();
    app.frame();
}

#[test]
fn a_snapshot_from_before_the_pop_can_restore_the_route_and_its_old_counter() {
    let store = Arc::new(InMemoryRestorationStore::new());
    let mut app = App::start(store.clone());
    app.tap();
    app.expect_counter("home", None, 1);
    push_named_without_arguments(&mut app, "Foo");
    app.tap();
    app.tap();
    app.expect_home_under_foo(true);
    app.expect_counter("Foo", None, 2);
    app.save();
    let checkpoint = store.bytes().unwrap();

    let mut app = App::start(store.clone());
    app.tap();
    app.expect_counter("Foo", None, 3);
    assert_eq!(app.nav.pop().unwrap().settings.name(), "Foo");
    app.frame();
    assert!(!app.mounted("Foo"));
    app.expect_counter("home", None, 1);
    app.save();

    store.set_bytes(Some(checkpoint));
    let app = App::start(store);
    app.expect_home_under_foo(true);
    app.expect_counter("Foo", None, 2);
}

#[test]
fn restarting_after_a_pop_does_not_restore_the_retired_top_route() {
    let store = Arc::new(InMemoryRestorationStore::new());
    let mut app = App::start(store.clone());
    app.expect_counter("home", None, 0);
    push_named_without_arguments(&mut app, "Foo");
    app.expect_counter("Foo", None, 0);
    push_named_without_arguments(&mut app, "Bar");
    app.expect_counter("Bar", None, 0);
    assert_eq!(app.nav.pop().unwrap().settings.name(), "Bar");
    app.frame();
    assert!(!app.mounted("Bar"));
    assert!(app.mounted("home"));
    app.expect_counter("Foo", None, 0);
    app.save();

    let app = App::start(store);
    assert!(!app.mounted("Bar"));
    assert!(app.mounted("home"));
    app.expect_counter("Foo", None, 0);
}

#[test]
fn a_restored_stack_reveals_each_mounted_predecessor_in_order() {
    let store = Arc::new(InMemoryRestorationStore::new());
    let mut app = App::start(store.clone());
    app.expect_counter("home", None, 0);
    for route in ["route1", "route2", "route3", "route4"] {
        push_named_without_arguments(&mut app, route);
        app.expect_counter(route, None, 0);
    }
    app.save();
    let mut app = App::start(store);
    app.expect_counter("route4", None, 0);
    for route in ["home", "route1", "route2", "route3"] {
        assert!(app.mounted(route));
        assert!(!app.counter_is_visible(route, None, 0));
    }
    for route in ["route3", "route2", "route1", "home"] {
        app.nav.pop().unwrap();
        app.frame();
        app.expect_counter(route, None, 0);
    }
}

#[test]
fn a_restored_push_is_presented_settled_not_replayed() {
    let store = Arc::new(InMemoryRestorationStore::new());
    let mut app = App::start_with_transitions(store.clone(), true);
    app.expect_counter("home", None, 0);
    let unkeyed = RestorableRoute::new(RestorableRouteId::new("Foo").unwrap(), Value::Null);
    app.registry.navigate_restorable(&app.nav, unkeyed).unwrap();
    app.frame();
    app.advance(75);
    app.expect_counter("Foo", None, 0);
    let original = app.nav.current().unwrap();
    let animation = original.transition.animation().unwrap();
    let live = ModalRoute::new(original, app.nav.clone());
    let id_signal = live.restoration_scope_id().unwrap();
    let id = id_signal
        .get()
        .expect("the bound navigator assigns an automatic ID");
    assert!(live.is_active());
    assert!(animation.value() > 0. && animation.value() < 1.);
    drop(live);
    app.save();

    let app = App::start_with_transitions(store, true);
    assert!(app.mounted("home"));
    app.expect_counter("Foo", None, 0);
    let restored = app.nav.current().unwrap();
    let restored_animation = restored.transition.animation().unwrap();
    let live = ModalRoute::new(restored, app.nav.clone());
    assert!(live.is_active());
    assert!(restored_animation.is_completed());
    assert!(
        animation.value() < 1.,
        "the new route does not reuse the old controller"
    );
    assert_eq!(id_signal.get().as_ref(), Some(&id));
    assert_eq!(
        live.restoration_scope_id().unwrap().get().as_ref(),
        Some(&id)
    );
}

#[test]
fn a_popping_route_loses_its_id_before_its_exit_animation_ends() {
    let store = Arc::new(InMemoryRestorationStore::new());
    let mut app = App::start_with_transitions(store.clone(), true);
    app.tap();
    app.expect_counter("home", None, 1);
    push_named_without_arguments(&mut app, "Foo");
    app.advance(325);
    app.expect_counter("Foo", None, 0);

    let route = app.nav.current().unwrap();
    let animation = route.transition.animation().unwrap();
    let modal = ModalRoute::new(route, app.nav.clone());
    let live_id = modal.restoration_scope_id().unwrap();
    assert!(live_id.get().is_some());
    assert!(modal.is_active());
    assert!(animation.is_completed());
    let log = Rc::new(RefCell::new(Vec::new()));
    let _subscription = live_id.subscribe({
        let live_id = live_id.clone();
        let log = log.clone();
        move || log.borrow_mut().push(live_id.get())
    });
    assert!(log.borrow().is_empty());

    assert_eq!(app.nav.pop().unwrap().settings.name(), "Foo");
    assert_eq!(*log.borrow(), [None]);
    assert_eq!(live_id.get(), None);
    assert!(!modal.is_active());
    app.frame();
    app.advance(75);
    assert!(
        app.mounted("Foo"),
        "its exit animation still owns the visual"
    );
    assert!(animation.value() > 0. && animation.value() < 1.);
    drop(modal);
    app.save();

    let app = App::start_with_transitions(store, true);
    assert!(!app.mounted("Foo"));
    app.expect_counter("home", None, 1);
    assert_eq!(*log.borrow(), [None]);
}

#[test]
fn automatic_restoration_ids_do_not_reuse_the_popped_id_after_restart() {
    let store = Arc::new(InMemoryRestorationStore::new());
    let mut app = App::start(store.clone());
    let unkeyed = || RestorableRoute::new(RestorableRouteId::new("Foo").unwrap(), Value::Null);
    app.registry
        .navigate_restorable(&app.nav, unkeyed())
        .unwrap();
    app.frame();
    let retired = app.nav.current().unwrap().restoration_scope_id().unwrap();
    let old_id = retired.get().unwrap();
    app.nav.pop().unwrap();
    assert_eq!(retired.get(), None);
    app.save();

    let mut app = App::start(store);
    app.expect_counter("home", None, 0);
    app.registry
        .navigate_restorable(&app.nav, unkeyed())
        .unwrap();
    app.frame();
    assert_ne!(
        app.nav
            .current()
            .unwrap()
            .restoration_scope_id()
            .unwrap()
            .get()
            .unwrap(),
        old_id
    );
}

fn stack_with_a_non_restorable_gap(
    app: &mut App,
    top_from_factory: bool,
) -> incular_navigation::RouteId {
    app.expect_counter("home", None, 0);
    for route in ["route1", "route2"] {
        push_named_without_arguments(app, route);
        app.expect_counter(route, None, 0);
    }
    let transient = counter_route("route3", &app.scope, &Value::Null, true, false).unwrap();
    let gap = app.nav.push(transient);
    app.frame();
    app.expect_counter("route3", None, 0);
    push_named_without_arguments(app, "route4");
    app.expect_counter("route4", None, 0);
    if top_from_factory {
        app.registry
            .navigate_restorable(&app.nav, recipe("counter-factory", json!("route5")))
            .unwrap();
        app.frame();
        assert!(app.counter_is_visible("route5", None, 0));
        assert!(app.nav.current().unwrap().settings.name_option().is_none());
    } else {
        push_named_without_arguments(app, "route5");
        app.expect_counter("route5", None, 0);
    }
    assert!(app.mounted("route3"));
    assert_eq!(app.nav.restoration_snapshot().routes.len(), 3);
    gap
}

#[test]
fn restoration_truncates_a_stack_at_an_ordinary_route() {
    let store = Arc::new(InMemoryRestorationStore::new());
    let mut app = App::start(store.clone());
    stack_with_a_non_restorable_gap(&mut app, true);
    app.save();

    let app = App::start(store);
    for excluded in ["route3", "route4", "route5"] {
        assert!(!app.mounted(excluded), "{excluded} must not be recreated");
    }
    for mounted in ["home", "route1"] {
        assert!(app.mounted(mounted));
    }
    app.expect_counter("route2", None, 0);
}

#[test]
fn removing_an_ordinary_route_makes_the_routes_above_it_restorable() {
    let store = Arc::new(InMemoryRestorationStore::new());
    let mut app = App::start(store.clone());
    let gap = stack_with_a_non_restorable_gap(&mut app, false);
    let top = app.nav.current().unwrap();
    let scope = top.restoration_scope_id().unwrap();
    assert_eq!(
        scope.get(),
        None,
        "the non-restorable gap disables the upper route ID"
    );
    let upper_key = Key::from("route5");
    let original_upper = app.rt.tree().element_with_key(&upper_key).unwrap();
    let removed = app.nav.remove_route(gap).unwrap();
    assert_eq!(removed.settings.name(), "route3");
    assert_eq!(scope.get(), Some(RouteScopeKey::new("route5").unwrap()));
    app.frame();
    assert_eq!(
        app.rt.tree().element_with_key(&upper_key),
        Some(original_upper)
    );
    assert!(!app.mounted("route3"));
    assert_eq!(app.nav.restoration_snapshot().routes.len(), 5);
    app.save();

    let app = App::start(store);
    assert!(!app.mounted("route3"));
    for mounted in ["home", "route1", "route2", "route4"] {
        assert!(app.mounted(mounted));
        assert!(!app.counter_is_visible(mounted, None, 0));
    }
    app.expect_counter("route5", None, 0);
}

fn push_future_owner(app: &mut App) -> RestorableRouteFuture<i64> {
    app.registry
        .navigate_restorable(&app.nav, recipe("future-owner", Value::Null))
        .unwrap();
    app.frame();
    assert!(return_value_visible(app, "null"));
    let future = app.route_future.borrow().as_ref().unwrap().clone();
    assert!(future.route().is_none());
    assert!(!future.is_present());
    assert!(!future.enabled());
    future
}

fn return_value_visible(app: &App, value: &str) -> bool {
    let label = format!("Return value: {value}");
    app.rt
        .tree()
        .semantics()
        .iter()
        .any(|(_, node)| node.label.as_deref() == Some(&label))
}

#[test]
fn a_mounted_restorable_route_future_reconnects_and_delivers_a_typed_pop() {
    let store = Arc::new(InMemoryRestorationStore::new());
    let mut app = App::start(store.clone());
    app.expect_counter("home", None, 0);
    let future = push_future_owner(&mut app);
    future.present(json!("Foo")).unwrap();
    assert!(matches!(
        future.present(json!("Foo")),
        Err(RestorableRouteFutureError::AlreadyPresent)
    ));
    app.frame();
    app.expect_counter("Foo", None, 0);
    assert_eq!(future.route().unwrap().settings.name(), "Foo");
    assert!(future.is_present());
    assert!(future.enabled());
    app.save();
    drop(future);

    let mut app = App::start(store);
    app.expect_counter("Foo", None, 0);
    assert!(app.mounted("future-owner"));
    let restored = app.route_future.borrow().as_ref().unwrap().clone();
    assert_eq!(restored.route().unwrap().settings.name(), "Foo");
    assert!(restored.is_present());
    assert!(restored.enabled());
    assert_eq!(
        app.nav.pop_with_result(10_i64).unwrap().settings.name(),
        "Foo"
    );
    app.frame();
    assert!(return_value_visible(&app, "10"));
    assert!(restored.route().is_none());
    assert!(!restored.is_present());
    assert!(!restored.enabled());
}

#[test]
fn a_route_future_without_a_restorable_target_is_present_but_not_enabled() {
    let store = Arc::new(InMemoryRestorationStore::new());
    let mut app = App::start(store.clone());
    app.expect_counter("home", None, 0);
    let transient = counter_route("unrestorable", &app.scope, &Value::Null, true, false).unwrap();
    app.nav.push(transient);
    app.frame();
    app.expect_counter("unrestorable", None, 0);
    let future = push_future_owner(&mut app);
    future.present(json!("Foo")).unwrap();
    app.frame();
    app.expect_counter("Foo", None, 0);
    assert_eq!(future.route().unwrap().settings.name(), "Foo");
    assert!(future.is_present());
    assert!(!future.enabled());
    let saved = app
        .scope
        .child(key("future-owner"))
        .get_json(&key("result-route"));
    assert!(saved.is_none());
    app.save();

    let app = App::start(store);
    app.expect_counter("home", None, 0);
    for name in ["future-owner", "unrestorable", "Foo"] {
        assert!(!app.mounted(name));
    }
    assert!(app.route_future.borrow().is_none());
}

#[test]
fn replacing_a_route_result_owner_can_reattach_without_consuming_the_value() {
    let mut app = App::start(Arc::new(InMemoryRestorationStore::new()));
    let owner_scope = app.scope.child(key("remount-owner"));
    let link = key("pending");
    let results = Rc::new(RefCell::new(Vec::new()));
    let first = RestorableRouteFuture::<i64>::new(
        &app.nav,
        Some(owner_scope.clone()),
        link.clone(),
        {
            let registry = app.registry.clone();
            move |nav, _| registry.navigate_restorable(nav, recipe("Foo", Value::Null))
        },
        |_| panic!("disposed owner must not receive the route result"),
    );
    first.present(Value::Null).unwrap();
    app.frame();
    app.expect_counter("Foo", None, 0);

    let duplicate = RestorableRouteFuture::<i64>::new(
        &app.nav,
        Some(owner_scope.clone()),
        link.clone(),
        |_, _| unreachable!(),
        |_| unreachable!(),
    );
    assert!(!duplicate.is_present());
    assert!(owner_scope.get_json(&link).is_some());
    drop(duplicate);
    drop(first);

    let replacement = RestorableRouteFuture::<i64>::new(
        &app.nav,
        Some(owner_scope.clone()),
        link.clone(),
        |_, _| unreachable!(),
        {
            let results = results.clone();
            move |result| results.borrow_mut().push(result)
        },
    );
    assert!(replacement.is_present());
    assert!(replacement.enabled());
    assert_eq!(
        app.nav.pop_with_result(27_i64).unwrap().settings.name(),
        "Foo"
    );
    app.frame();
    app.expect_counter("home", None, 0);
    assert_eq!(*results.borrow(), [Some(27)]);
    assert!(owner_scope.get_json(&link).is_none());
}

#[test]
fn moving_a_navigator_in_and_out_of_a_scope_keeps_live_routes_but_changes_restart() {
    let store = Arc::new(InMemoryRestorationStore::new());
    let mut app = App::start_scoped(store.clone(), false);
    app.expect_counter("home", None, 0);
    app.tap();
    app.expect_counter("home", None, 1);
    push_named_without_arguments(&mut app, "Foo");
    app.expect_counter("Foo", None, 0);
    assert!(app.mounted("home"));
    app.save();

    let mut app = App::start_scoped(store.clone(), false);
    assert!(!app.mounted("Foo"));
    app.expect_counter("home", None, 0);
    app.tap();
    app.expect_counter("home", None, 1);
    push_named_without_arguments(&mut app, "Foo");
    app.tap();
    app.expect_counter("Foo", None, 1);
    let home_key = Key::from("home");
    let foo_key = Key::from("Foo");
    let home = app.rt.tree().element_with_key(&home_key).unwrap();
    let foo = app.rt.tree().element_with_key(&foo_key).unwrap();

    let (binding, report) =
        NavigatorRestoration::bind(&app.nav, &app.registry, app.scope.child(key("navigator")));
    assert_eq!(
        report.restored_routes, 0,
        "the new scope had no former routes"
    );
    app.binding = Some(binding);
    app.frame();
    assert_eq!(app.rt.tree().element_with_key(&home_key), Some(home));
    assert_eq!(app.rt.tree().element_with_key(&foo_key), Some(foo));
    app.expect_counter("Foo", None, 1);
    let home_scope = app
        .nav
        .route_restoration_context(&app.nav.routes()[0])
        .unwrap()
        .unwrap();
    assert_eq!(home_scope.get_json(&key("count")), Some(json!(1)));
    app.save();

    let mut app = App::start_scoped(store.clone(), true);
    app.expect_counter("Foo", None, 1);
    assert!(app.mounted("home"));
    let foo = app.rt.tree().element_with_key(&foo_key).unwrap();
    let status = app.nav.current().unwrap().restoration_scope_id().unwrap();
    assert!(status.get().is_some());
    app.binding.take().unwrap().detach();
    app.frame();
    assert_eq!(status.get(), None);
    assert_eq!(app.rt.tree().element_with_key(&foo_key), Some(foo));
    app.expect_counter("Foo", None, 1);
    app.nav.pop().unwrap();
    app.frame();
    app.expect_counter("home", None, 1);
    app.save();

    let app = App::start_scoped(store, false);
    assert!(!app.mounted("Foo"));
    app.expect_counter("home", None, 0);
}

#[test]
fn restoring_a_declarative_page_reconnects_its_own_pageless_routes() {
    let store = Arc::new(InMemoryRestorationStore::new());
    let mut app = App::start_paged(store.clone());
    app.expect_counter("home", None, 0);
    app.tap();
    app.expect_counter("home", None, 1);
    app.push_page_attachment("Foo");
    app.tap();
    app.tap();
    app.expect_counter("Foo", None, 2);
    app.save();
    let checkpoint = store.bytes().unwrap();

    let mut app = App::start_paged(store.clone());
    app.expect_counter("Foo", None, 2);
    app.pop_page_or_attachment();
    app.expect_counter("home", None, 1);
    app.add_page("bar", true);
    app.tap();
    app.expect_counter("bar", None, 1);
    app.push_page_attachment("Foo");
    app.expect_counter("Foo", None, 0);
    app.save();

    store.set_bytes(Some(checkpoint));
    let mut app = App::start_paged(store);
    assert!(!app.mounted("bar"));
    app.expect_counter("Foo", None, 2);
    app.pop_page_or_attachment();
    app.expect_counter("home", None, 1);
    app.add_page("bar", true);
    app.expect_counter("bar", None, 0);
}

#[test]
fn following_a_non_restoring_page_a_new_page_can_restore_its_pageless_routes() {
    let store = Arc::new(InMemoryRestorationStore::new());
    let mut app = App::start_paged(store.clone());
    app.tap();
    app.expect_counter("home", None, 1);
    for (page, restore, child) in [("p1", true, "r1"), ("p2", false, "r2"), ("p3", true, "r3")] {
        app.add_page(page, restore);
        app.tap();
        app.expect_counter(page, None, 1);
        app.push_page_attachment(child);
        app.tap();
        app.expect_counter(child, None, 1);
        let id = app.nav.current().unwrap().restoration_scope_id().unwrap();
        assert_eq!(id.get().is_some(), restore);
    }
    app.save();

    let mut app = App::start_paged(store);
    assert!(!app.mounted("r2"));
    app.expect_counter("r3", None, 1);
    for (page, count) in [("p3", 1), ("p2", 0), ("r1", 1), ("p1", 1), ("home", 1)] {
        app.pop_page_or_attachment();
        app.expect_counter(page, None, count);
    }
}

#[test]
fn removing_a_page_retires_its_pageless_stack_and_its_restoration_bucket() {
    let store = Arc::new(InMemoryRestorationStore::new());
    let mut app = App::start_paged(store.clone());
    app.tap();
    app.expect_counter("home", None, 1);
    app.add_page("p1", true);
    app.tap();
    app.expect_counter("p1", None, 1);
    app.push_page_attachment("r1");
    app.tap();
    app.expect_counter("r1", None, 1);
    app.add_page("p2", true);
    app.tap();
    app.expect_counter("p2", None, 1);
    app.remove_page("p1");
    assert!(app.mounted("home"));
    assert!(!app.mounted("p1"));
    assert!(!app.mounted("r1"));
    app.expect_counter("p2", None, 1);
    app.save();

    let mut app = App::start_paged(store);
    assert!(app.mounted("home"));
    assert!(!app.mounted("p1"));
    assert!(!app.mounted("r1"));
    app.expect_counter("p2", None, 1);
    app.add_page("p1", true);
    app.expect_counter("p1", None, 0);
}

fn expect_startup_label(navigator: &Navigator, label: &str) {
    let (mut rt, outlet, clock) = mount_outlet(navigator);
    RouteOutlet::present_frame_at(
        &outlet,
        &mut rt,
        Constraints::tight(VIEW),
        clock + Duration::from_millis(16),
    )
    .unwrap();
    assert!(
        rt.tree()
            .semantics()
            .iter()
            .any(|(_, node)| node.label.as_deref() == Some(label))
    );
    rt.tree().verify_invariants().unwrap();
}

#[test]
fn reinitializing_a_generated_anonymous_root_reports_the_restorable_name_requirement() {
    use incular_core::FlutterError;
    use incular_navigation::InitialRouteErrorKind;

    let store = Arc::new(InMemoryRestorationStore::new());
    let owner = App::start(store.clone());
    let initial = Navigator::new();
    let scope = owner.scope.child(key("generated-startup"));
    let registry = RouteRegistry::new();
    let (_binding, report) = NavigatorRestoration::bind_with_generated_initial_routes(
        &initial,
        &registry,
        scope,
        || {
            vec![
                Route::new("", Text::new("Anonymous initial route"))
                    .settings(RouteSettings::default()),
            ]
        },
    )
    .unwrap();
    assert_eq!(report.restored_routes, 0);
    assert!(initial.current().unwrap().settings.name_option().is_none());
    expect_startup_label(&initial, "Anonymous initial route");
    owner.save();
    assert!(store.bytes().is_some());

    let owner = App::start(store);
    let restarted = Navigator::new();
    let reports = Rc::new(RefCell::new(Vec::new()));
    let outcome = FlutterError::with_error_handler(
        {
            let reports = reports.clone();
            move |details| {
                reports
                    .borrow_mut()
                    .push(details.summary().as_str().to_owned())
            }
        },
        || {
            NavigatorRestoration::bind_with_generated_initial_routes(
                &restarted,
                &registry,
                owner.scope.child(key("generated-startup")),
                || {
                    panic!(
                        "cold-start generator must not silently replace an earlier saved history"
                    )
                },
            )
        },
    );
    let error = match outcome {
        Err(error) => error,
        Ok(_) => panic!("the anonymous root has no restorable recipe"),
    };
    assert_eq!(
        error.kind(),
        InitialRouteErrorKind::UnrestorableGeneratedInitialRoutes
    );
    let diagnostic = error
        .to_string()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert!(
        diagnostic.contains("All routes returned by onGenerateInitialRoutes are not restorable.")
    );
    assert!(diagnostic.contains("named RouteSettings"));
    assert!(diagnostic.contains("app's routes table"));
    assert!(restarted.current().is_none());
    if cfg!(debug_assertions) {
        assert_eq!(reports.borrow().len(), 1);
        assert!(
            reports.borrow()[0]
                .contains("All routes returned by onGenerateInitialRoutes are not restorable.")
        );
    }
}

#[test]
fn a_registered_generated_root_reopens_without_replaying_the_initial_generator() {
    let store = Arc::new(InMemoryRestorationStore::new());
    let owner = App::start(store.clone());
    let initial = Navigator::new();
    let registry = RouteRegistry::new();
    registry
        .register_restorable_route("/ready", |_| {
            Ok(Route::new("/ready", Text::new("Rebuilt registered route")))
        })
        .unwrap();
    let (_binding, report) = NavigatorRestoration::bind_with_generated_initial_routes(
        &initial,
        &registry,
        owner.scope.child(key("generated-startup")),
        || vec![Route::new("/ready", Text::new("First generated route"))],
    )
    .unwrap();
    assert_eq!(report.restored_routes, 0);
    expect_startup_label(&initial, "First generated route");
    owner.save();

    let owner = App::start(store);
    let restarted = Navigator::new();
    let (_binding, report) = NavigatorRestoration::bind_with_generated_initial_routes(
        &restarted,
        &registry,
        owner.scope.child(key("generated-startup")),
        || panic!("valid restored root takes precedence"),
    )
    .unwrap();
    assert_eq!(report.restored_routes, 1);
    expect_startup_label(&restarted, "Rebuilt registered route");
}

#[test]
fn an_initialized_empty_page_checkpoint_removes_live_attachments_but_an_unused_scope_does_not() {
    let earlier_store = Arc::new(InMemoryRestorationStore::new());
    let earlier = App::start_paged(earlier_store.clone());
    earlier.expect_counter("home", None, 0);
    earlier.save();

    let mut live = App::start_paged(Arc::new(InMemoryRestorationStore::new()));
    live.push_page_attachment("Foo");
    live.expect_counter("Foo", None, 0);
    let original_foo = live.rt.tree().element_with_key(&Key::from("Foo")).unwrap();
    let (new_binding, report) = NavigatorRestoration::bind(
        &live.nav,
        &live.registry,
        live.scope.child(key("never-used")),
    );
    assert_eq!(report.restored_routes, 0);
    live.binding = Some(new_binding);
    live.frame();
    live.expect_counter("Foo", None, 0);
    assert_eq!(
        live.rt.tree().element_with_key(&Key::from("Foo")),
        Some(original_foo)
    );

    let old_checkpoint = App::start_with_options(earlier_store.clone(), false, false, true, true);
    let (restored, report) = NavigatorRestoration::bind(
        &live.nav,
        &live.registry,
        old_checkpoint.scope.child(key("navigator")),
    );
    assert_eq!(
        report.restored_routes, 0,
        "the checkpoint intentionally has no attachments"
    );
    live.binding = Some(restored);
    live.frame();
    live.frame();
    assert!(
        !live.mounted("Foo"),
        "a valid empty checkpoint must retire newer routes"
    );
    live.expect_counter("home", None, 0);
    old_checkpoint.save();

    let reopened = App::start_paged(earlier_store);
    assert!(
        !reopened.mounted("Foo"),
        "the live route must not be written back"
    );
    reopened.expect_counter("home", None, 0);
}
