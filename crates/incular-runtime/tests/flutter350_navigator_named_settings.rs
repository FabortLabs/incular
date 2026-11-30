use std::{cell::RefCell, rc::Rc, sync::Arc, time::Duration};

use incular_config::{Constraints, TextDirection};
use incular_core::{FlutterError, Size, time::Instant};
use incular_navigation::{
    InitialRouteError, InitialRouteErrorKind, ModalRoute, NavigationEvent, Navigator, Page,
    PageRouteBuilder, RouteRegistry, RouteSettings,
};
use incular_runtime::{RouteOutlet, Runtime};
use incular_widgets::{Directionality, SizedBox, Text, Widget, internal::Key};
use serde_json::{Value, json};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};

struct Host {
    runtime: Runtime,
    outlet: Rc<RefCell<RouteOutlet>>,
    clock: Instant,
}

impl Host {
    fn mount(navigator: &Navigator) -> Self {
        let mut runtime =
            Runtime::new(Directionality::new(TextDirection::Ltr, SizedBox::shrink()).into())
                .unwrap();
        let outlet = Rc::new(RefCell::new(RouteOutlet::new(
            navigator,
            &runtime.spawner().scope(),
        )));
        runtime
            .register_builder(runtime.tree().root().unwrap(), {
                let outlet = outlet.clone();
                move || Directionality::new(TextDirection::Ltr, outlet.borrow().widget()).into()
            })
            .unwrap();
        let clock = Instant::now();
        runtime
            .run_frame_at(Constraints::tight(VIEW), clock)
            .unwrap();
        RouteOutlet::attach(&outlet, &mut runtime).unwrap();
        let mut host = Self {
            runtime,
            outlet,
            clock,
        };
        host.frame(0);
        host
    }

    fn frame(&mut self, millis: u64) {
        RouteOutlet::present_frame_at(
            &self.outlet,
            &mut self.runtime,
            Constraints::tight(VIEW),
            self.clock + Duration::from_millis(millis),
        )
        .unwrap();
        self.runtime.tree().verify_invariants().unwrap();
    }

    fn settle(&mut self, millis: u64) {
        for time in [millis, millis, millis + 500, millis + 516] {
            self.frame(time);
        }
    }

    fn effective_opacity(&self, name: &str) -> bool {
        self.in_page(name, |context| {
            ModalRoute::maybe_of(context).unwrap().is_overlay_opaque()
        })
    }

    fn visible(&self, expected: &str) {
        let tree = self.runtime.tree();
        for name in ["/", "/A", "/B", "/C", "/D", "/A/B", "/A/B/C"] {
            let count = tree
                .semantics()
                .iter()
                .filter(|(_, node)| node.label.as_deref() == Some(name))
                .count();
            assert_eq!(count, usize::from(name == expected), "visible label {name}");
        }
    }

    fn in_page<T>(
        &self,
        name: &str,
        operation: impl FnOnce(&incular_widgets::BuildContext<'_>) -> T,
    ) -> T {
        let tree = self.runtime.tree();
        let element = tree
            .element_with_key(&Key::from(name))
            .expect("mounted route label");
        tree.with_element_context(element, operation).unwrap()
    }
}

fn exercise_named_arguments(use_mounted_lookup: bool) {
    let navigator = Navigator::new();
    let registry = RouteRegistry::new();
    let calls = Rc::new(RefCell::new(Vec::<(String, Value)>::new()));
    registry.set_on_generate_route({
        let calls = calls.clone();
        move |settings| {
            let name = settings.name_option()?;
            calls
                .borrow_mut()
                .push((name.into(), settings.raw_arguments().clone()));
            Some(
                PageRouteBuilder::new(name, Widget::from(Text::new(name)).with_key(name))
                    .settings(settings.clone())
                    .build(),
            )
        }
    });

    let root = registry.navigate(&navigator, "/").expect("generated root");
    let mut host = Host::mount(&navigator);
    host.visible("/");
    assert_eq!(calls.take(), [("/".into(), Value::Null)]);

    let mut previous = "/";
    for (index, (to, argument)) in [
        ("/A", "pushNamed"),
        ("/B", "popAndPushNamed"),
        ("/C", "pushNamedAndRemoveUntil"),
        ("/D", "pushReplacementNamed"),
    ]
    .into_iter()
    .enumerate()
    {
        let acting = if use_mounted_lookup {
            host.in_page(previous, Navigator::of)
        } else {
            navigator.clone()
        };
        let settings = RouteSettings::new(to).with_arguments(&argument).unwrap();
        let pending = match index {
            0 => registry.navigate_with_settings::<()>(&acting, settings),
            1 => registry.pop_and_navigate_with_settings::<()>(&acting, settings),
            2 => {
                registry.navigate_and_remove_until_with_settings::<()>(&acting, settings, |route| {
                    route.id == root
                })
            }
            3 => registry.navigate_replacement_with_settings::<()>(&acting, settings),
            _ => unreachable!(),
        }
        .expect("generated destination");
        host.settle(550 * (index as u64 + 1));
        host.visible(to);
        assert_eq!(calls.take(), [(to.into(), json!(argument))]);
        let routes = navigator.routes();
        assert_eq!(routes.len(), 2);
        assert_eq!(routes[0].id, root);
        assert_eq!(routes[1].id, pending.id());
        assert_eq!(
            host.in_page(to, |context| ModalRoute::settings_of(context)
                .unwrap()
                .raw_arguments()
                .clone()),
            json!(argument)
        );
        previous = to;
    }
}

/// navigator_test.dart:2601
#[test]
fn named_route_arguments_reach_the_generator_via_mounted_navigator_lookup() {
    exercise_named_arguments(true);
}

/// navigator_test.dart:2670
#[test]
fn named_route_arguments_reach_the_generator_via_navigator_handle() {
    exercise_named_arguments(false);
}

#[test]
fn named_route_generation_preserves_opaque_arguments_and_leaves_unresolved_history_intact() {
    let navigator = Navigator::new();
    let registry = RouteRegistry::new();
    let object = Arc::new(vec![1_u32, 2, 3]);
    registry.set_on_generate_route({
        let object = object.clone();
        move |settings| {
            let name = settings.name_option()?;
            if name != "/A" {
                return None;
            }
            assert!(Arc::ptr_eq(
                &settings.shared_arguments::<Vec<u32>>().unwrap(),
                &object
            ));
            Some(
                PageRouteBuilder::new(name, Widget::from(Text::new(name)).with_key(name))
                    .settings(settings.clone())
                    .build(),
            )
        }
    });
    let a = registry
        .navigate_with_settings::<()>(
            &navigator,
            RouteSettings::new("/A").with_shared_arguments(object.clone()),
        )
        .unwrap();
    let host = Host::mount(&navigator);
    host.visible("/A");
    let mounted = host.in_page("/A", |ctx| {
        ModalRoute::settings_of(ctx)
            .unwrap()
            .shared_arguments::<Vec<u32>>()
            .unwrap()
    });
    assert!(Arc::ptr_eq(&mounted, &object));
    let missing = RouteSettings::new("/missing");
    assert!(
        registry
            .pop_and_navigate_with_settings::<()>(&navigator, missing.clone())
            .is_none()
    );
    assert!(
        registry
            .navigate_replacement_with_settings::<()>(&navigator, missing.clone())
            .is_none()
    );
    assert!(
        registry
            .navigate_and_remove_until_with_settings::<()>(&navigator, missing, |_| panic!())
            .is_none()
    );
    assert!(!a.is_complete());
    assert_eq!(navigator.current().unwrap().id, a.id());
}

fn startup_page(name: &'static str) -> Page {
    Page::new(name, Widget::from(Text::new(name)).with_key(name))
}

fn mounted(host: &Host, name: &str) -> bool {
    host.runtime
        .tree()
        .element_with_key(&Key::from(name))
        .is_some()
}

/// navigator_test.dart:2734
#[test]
fn initial_absolute_route_skips_unregistered_prefixes_and_preserves_the_back_stack() {
    let nav = Navigator::new();
    let registry = RouteRegistry::new();
    for name in ["/", "/A", "/A/B/C"] {
        registry.register(name, move || startup_page(name));
    }
    registry.set_on_unknown_route(|_| panic!("startup gaps must not use the fallback"));
    let missing = Rc::new(RefCell::new(Vec::new()));
    registry.set_on_generate_route({
        let missing = missing.clone();
        move |settings| {
            assert!(settings.raw_arguments().is_null());
            missing.borrow_mut().push(settings.name().to_owned());
            None
        }
    });
    let pushed = Rc::new(RefCell::new(Vec::new()));
    let _observer = nav.observe({
        let nav = nav.clone();
        let pushed = pushed.clone();
        move |event| {
            if let NavigationEvent::Pushed { route, .. } = event {
                assert_eq!(
                    nav.routes().len(),
                    3,
                    "startup commits the entire history first"
                );
                pushed.borrow_mut().push(route.name);
            }
        }
    });
    let report = registry.initialize_named_routes(&nav, "/A/B/C").unwrap();
    assert_eq!(*missing.borrow(), ["/A/B"]);
    assert_eq!(*pushed.borrow(), ["/", "/A", "/A/B/C"]);
    assert_eq!(report.warning, None);
    assert_eq!(
        report.routes,
        nav.routes()
            .iter()
            .map(|route| route.id)
            .collect::<Vec<_>>()
    );

    let mut host = Host::mount(&nav);
    assert!(
        ["/", "/A", "/A/B/C"]
            .into_iter()
            .all(|name| mounted(&host, name))
    );
    host.visible("/A/B/C");
    host.in_page("/A/B/C", |ctx| {
        assert!(ModalRoute::is_current_of(ctx).unwrap());
        assert!(Navigator::of(ctx).pop().is_some());
    });
    host.settle(550);
    host.visible("/A");
    assert!(mounted(&host, "/"));
    assert!(!mounted(&host, "/A/B/C"));
}

/// navigator_test.dart:2765
#[test]
fn a_missing_full_initial_route_discards_prefixes_and_reports_root_fallback() {
    let nav = Navigator::new();
    let registry = RouteRegistry::new();
    let built = Rc::new(RefCell::new(Vec::new()));
    for name in ["/", "/A", "/A/B"] {
        let built = built.clone();
        registry.register(name, move || {
            built.borrow_mut().push(name);
            startup_page(name)
        });
    }
    registry.set_on_unknown_route(|_| panic!("no unknown-route lookup for the link probe"));
    let reports = Rc::new(RefCell::new(Vec::new()));
    let warned = FlutterError::with_error_handler(
        {
            let reports = reports.clone();
            move |details| {
                reports
                    .borrow_mut()
                    .push(details.summary().as_str().to_owned())
            }
        },
        || registry.initialize_named_routes(&nav, "/A/B/C").unwrap(),
    );
    assert_eq!(*reports.borrow(), ["Could not navigate to initial route."]);
    assert_eq!(*built.borrow(), ["/", "/A", "/A/B", "/"]);
    let warning = warned.warning.unwrap();
    assert_eq!(warning.requested, "/A/B/C");
    assert_eq!(
        warning.to_string(),
        "Could not navigate to initial route.\nThe requested route name was: \"/A/B/C\"\nThere was no corresponding route in the app, and therefore the initial route specified will be ignored and \"/\" will be used instead."
    );
    assert_eq!(warned.routes, [nav.current().unwrap().id]);
    let host = Host::mount(&nav);
    host.visible("/");
    assert!(!mounted(&host, "/A"));
    assert!(!mounted(&host, "/A/B"));
}

fn assert_required_root_error(error: &InitialRouteError, summary: &str, description: &str) {
    let node = error.to_diagnostics_node();
    let parts = node.properties();
    assert_eq!(
        parts
            .iter()
            .map(|node| node.node_type())
            .collect::<Vec<_>>(),
        [
            "ErrorSummary",
            "ErrorDescription",
            "DiagnosticsProperty<NavigatorState>"
        ]
    );
    let printed = error.to_string();
    let (_, token_path) = printed.split_once("NavigatorState#").unwrap();
    let (token, state) = token_path.split_at(5);
    assert!(token.chars().all(|c| c.is_ascii_hexdigit()));
    assert_eq!(state.trim(), "(lifecycle state: initialized)");
    let normalized = printed.replacen(
        &format!("NavigatorState#{token}"),
        "NavigatorState#00000",
        1,
    );
    assert_eq!(
        normalized,
        format!(
            "FlutterError\n   {summary}\n   {description}\n   The Navigator was:\n     NavigatorState#00000(lifecycle state: initialized)\n"
        )
    );
}

/// navigator_test.dart:2851
#[test]
fn a_required_initial_route_rejects_a_null_generator_without_a_fallback() {
    let nav = Navigator::new();
    let registry = RouteRegistry::new();
    registry.set_on_generate_route(|settings| {
        assert_eq!(settings, &RouteSettings::new("/"));
        None
    });
    let error = registry.initialize_named_routes(&nav, "/").unwrap_err();
    assert_eq!(error.kind(), InitialRouteErrorKind::GeneratorReturnedNone);
    assert_required_root_error(
        &error,
        "Navigator.onGenerateRoute returned null when requested to build\n   route \"/\".",
        "The onGenerateRoute callback must never return null, unless an\n   onUnknownRoute callback is provided as well.",
    );
    assert!(nav.routes().is_empty());
    assert_eq!(nav.revision(), 0);
}

/// navigator_test.dart:2877
#[test]
fn a_required_initial_route_rejects_a_null_unknown_route_fallback() {
    let nav = Navigator::new();
    let registry = RouteRegistry::new();
    let calls = Rc::new(RefCell::new(Vec::new()));
    registry.set_on_generate_route({
        let calls = calls.clone();
        move |settings| {
            assert_eq!(settings, &RouteSettings::new("/"));
            calls.borrow_mut().push("generate");
            None
        }
    });
    registry.set_on_unknown_route({
        let calls = calls.clone();
        move |settings| {
            assert_eq!(settings, &RouteSettings::new("/"));
            calls.borrow_mut().push("unknown");
            None
        }
    });
    let error = registry.initialize_named_routes(&nav, "/").unwrap_err();
    assert_eq!(*calls.borrow(), ["generate", "unknown"]);
    assert_eq!(
        error.kind(),
        InitialRouteErrorKind::UnknownRouteReturnedNone
    );
    assert_required_root_error(
        &error,
        "Navigator.onUnknownRoute returned null when requested to build\n   route \"/\".",
        "The onUnknownRoute callback must never return null.",
    );
    assert!(nav.routes().is_empty());
    assert_eq!(nav.revision(), 0);
}

#[test]
fn a_successful_unknown_route_supplies_only_the_required_startup_root() {
    let nav = Navigator::new();
    let registry = RouteRegistry::new();
    let calls = Rc::new(RefCell::new(Vec::new()));
    registry.set_on_generate_route({
        let calls = calls.clone();
        move |settings| {
            calls
                .borrow_mut()
                .push(format!("generate {}", settings.name()));
            None
        }
    });
    registry.set_on_unknown_route({
        let calls = calls.clone();
        move |settings| {
            calls
                .borrow_mut()
                .push(format!("unknown {}", settings.name()));
            Some(startup_page("/").into())
        }
    });
    let initial = registry
        .initialize_named_routes(&nav, "/missing/child")
        .unwrap();
    assert!(initial.warning.is_some());
    assert_eq!(
        *calls.borrow(),
        [
            "generate /",
            "generate /missing",
            "generate /missing/child",
            "generate /",
            "unknown /"
        ]
    );
    let host = Host::mount(&nav);
    host.visible("/");
    assert_eq!(
        registry
            .initialize_named_routes(&nav, "/")
            .unwrap_err()
            .kind(),
        InitialRouteErrorKind::AlreadyInitialized
    );
    assert_eq!(calls.borrow().len(), 5);
    assert_eq!(nav.routes()[0].id, initial.routes[0]);
}

fn named_route_with_duration(name: &str, duration: Duration) -> PageRouteBuilder {
    PageRouteBuilder::new(name, Widget::from(Text::new(name)).with_key(name))
        .transition_duration(duration)
        .reverse_transition_duration(duration)
}

fn animated_named_routes(duration: Duration) -> RouteRegistry {
    let registry = RouteRegistry::new();
    registry.set_on_generate_route(move |settings| {
        let name = settings.name_option()?;
        Some(
            named_route_with_duration(name, duration)
                .settings(settings.clone())
                .build(),
        )
    });
    registry
}

/// navigator_test.dart:2905
#[test]
fn the_top_initial_route_is_opaque_on_the_first_mounted_frame() {
    let nav = Navigator::new();
    let registry = animated_named_routes(Duration::from_millis(300));
    registry.initialize_named_routes(&nav, "/A/B").unwrap();

    let host = Host::mount(&nav);
    assert!(host.effective_opacity("/A/B"));
    host.visible("/A/B");
    assert!(mounted(&host, "/") && mounted(&host, "/A"));
}

/// navigator_test.dart:2931
#[test]
fn a_zero_duration_named_push_is_opaque_after_one_frame() {
    let nav = Navigator::new();
    let registry = animated_named_routes(Duration::ZERO);
    registry.initialize_named_routes(&nav, "/").unwrap();
    let mut host = Host::mount(&nav);
    host.visible("/");

    registry.navigate(&nav, "/A").unwrap();
    host.frame(16);
    assert!(host.effective_opacity("/A"));
    host.visible("/A");
    assert!(mounted(&host, "/"));
}

/// navigator_test.dart:2960
#[test]
fn an_immediate_replacement_below_the_top_is_ready_to_occlude_its_predecessor() {
    let nav = Navigator::new();
    let registry = animated_named_routes(Duration::ZERO);
    registry.initialize_named_routes(&nav, "/A/B").unwrap();
    let mut host = Host::mount(&nav);
    host.visible("/A/B");

    let old = host.in_page("/A", |context| ModalRoute::maybe_of(context).unwrap().id());
    nav.replace_route(old, named_route_with_duration("/C", Duration::ZERO).build())
        .unwrap();
    host.frame(16);
    assert!(host.effective_opacity("/C"));
    host.visible("/A/B");
    assert!(!mounted(&host, "/A"));
    assert!(mounted(&host, "/") && mounted(&host, "/C"));

    assert_eq!(nav.pop().unwrap().name, "/A/B");
    host.settle(32);
    host.visible("/C");
    assert!(mounted(&host, "/") && !mounted(&host, "/A") && !mounted(&host, "/A/B"));
}

#[test]
fn opaque_page_configuration_does_not_hide_the_previous_page_during_push() {
    let nav = Navigator::new();
    let registry = animated_named_routes(Duration::from_millis(300));
    registry.initialize_named_routes(&nav, "/").unwrap();
    let mut host = Host::mount(&nav);
    registry.navigate(&nav, "/A").unwrap();

    host.frame(16);
    host.frame(16);
    host.frame(166);
    assert!(host.in_page("/A", |ctx| ModalRoute::opaque_of(ctx).unwrap()));
    assert!(!host.effective_opacity("/A"));
    let lower_visible = host
        .runtime
        .tree()
        .semantics()
        .iter()
        .any(|(_, node)| node.label.as_deref() == Some("/"));
    assert!(
        lower_visible,
        "the page behind an in-flight opaque push remains visible"
    );
    host.frame(333);
    host.frame(349);
    assert!(host.effective_opacity("/A"));
    host.visible("/A");
}
