use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use incular_config::{Constraints, TextDirection};
use incular_core::{FlutterError, InputEvent, Offset, PointerPhase, Size, time::Instant};
use incular_navigation::{
    InitialRouteError, InitialRouteErrorKind, ModalRoute, NavigationEvent, Navigator,
    NavigatorObserver, Page, PageRouteBuilder, Route, RoutePresentation, RouteRegistry,
    RouteSettings,
};
use incular_runtime::{RouteOutlet, RouteOutletObservers, Runtime};
use incular_widgets::{
    Directionality, GestureDetector, HitTestBehavior, SizedBox, Text, Widget, internal::Key,
};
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
        Self::with_observer_list(navigator, None)
    }

    fn with_observer_list(navigator: &Navigator, observers: Option<RouteOutletObservers>) -> Self {
        let mut runtime =
            Runtime::new(Directionality::new(TextDirection::Ltr, SizedBox::shrink()).into())
                .unwrap();
        let mut outlet = RouteOutlet::new(navigator, &runtime.spawner().scope());
        if let Some(observers) = observers {
            outlet = outlet.with_observer_list(observers);
        }
        let outlet = Rc::new(RefCell::new(outlet));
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
        let _ = self.frame_list(millis);
    }

    fn frame_list(&mut self, millis: u64) -> incular_rendering::DisplayList {
        let (list, _) = RouteOutlet::present_frame_at(
            &self.outlet,
            &mut self.runtime,
            Constraints::tight(VIEW),
            self.clock + Duration::from_millis(millis),
        )
        .unwrap();
        self.runtime.tree().verify_invariants().unwrap();
        list
    }

    fn settle(&mut self, millis: u64) {
        for time in [millis, millis, millis + 500, millis + 516] {
            self.frame(time);
        }
    }

    fn tap(&mut self) {
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            let _ = self.runtime.handle_input(InputEvent::Pointer {
                phase,
                position: Offset::new(400., 300.),
            });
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
    use incular_core::Color;
    use incular_rendering::PaintCommand;
    use incular_widgets::{Align, Alignment, Semantics};

    let previous = Color::rgba(255, 0, 0, 255);
    let current = Color::rgba(0, 255, 0, 255);
    let nav = Navigator::new();
    let registry = RouteRegistry::new();
    registry.set_on_generate_route(move |settings| {
        let name = settings.name_option()?;
        let (color, alignment) = if name == "/" {
            (previous, Alignment::TOP_LEFT)
        } else {
            (current, Alignment::TOP_RIGHT)
        };
        let content = Align::new(
            alignment,
            Semantics::new(Widget::box_(Size::new(20., 20.), color))
                .container(true)
                .label(name),
        );
        Some(
            PageRouteBuilder::new(name, Widget::from(content).with_key(name))
                .settings(settings.clone())
                .build(),
        )
    });
    let paints = |list: &incular_rendering::DisplayList, color: Color| {
        list.expanded().commands().iter().any(|command| {
            matches!(command, PaintCommand::Rect { color: fill, .. } | PaintCommand::HardEdgeRect { color: fill, .. } if *fill == color)
        })
    };
    registry.initialize_named_routes(&nav, "/").unwrap();
    let mut host = Host::mount(&nav);
    host.visible("/");
    registry.navigate(&nav, "/A").unwrap();

    host.frame(16);
    host.frame(16);
    let middle = host.frame_list(166);
    assert!(host.in_page("/A", |ctx| ModalRoute::opaque_of(ctx).unwrap()));
    assert!(!host.effective_opacity("/A"));
    assert!(paints(&middle, previous) && paints(&middle, current));
    // The prior page is still painted, but the active route's barrier
    // suppresses its accessibility nodes during the push.
    host.visible("/A");
    host.frame(333);
    let settled = host.frame_list(349);
    assert!(!paints(&settled, previous) && paints(&settled, current));
    assert!(host.effective_opacity("/A"));
    host.visible("/A");
}

fn tap_page(name: &'static str, action: impl Fn(&Navigator) + 'static) -> Widget {
    let action = Rc::new(action);
    Widget::stateful_builder(Rc::new(Cell::new(0)), move |context| {
        let navigator = Navigator::of(context);
        let action = action.clone();
        GestureDetector::new(SizedBox::expand().child(Text::new(name)))
            .behavior(HitTestBehavior::Opaque)
            .on_tap(move || action(&navigator))
            .into()
    })
    .with_key(name)
}

fn tap_routes() -> Rc<RouteRegistry> {
    let registry = Rc::new(RouteRegistry::new());
    registry.set_on_generate_route({
        let registry = Rc::downgrade(&registry);
        move |settings| {
            let name = settings.name_option()?;
            let child = match name {
                "/" => tap_page("/", {
                    let registry = registry.clone();
                    move |nav| {
                        registry.upgrade().unwrap().navigate(nav, "/A").unwrap();
                    }
                }),
                "/A" => tap_page("/A", |nav| {
                    nav.pop().unwrap();
                }),
                "/A/B" => tap_page("/A/B", {
                    let registry = registry.clone();
                    move |nav| {
                        let root = nav.routes()[0].id;
                        assert!(nav.pop_until(|route| route.id == root));
                        registry
                            .upgrade()
                            .unwrap()
                            .navigate_replacement_with_result::<()>(nav, "/C")
                            .unwrap();
                    }
                }),
                "/C" => Widget::from(Text::new("/C")).with_key("/C"),
                _ => return None,
            };
            Some(
                PageRouteBuilder::new(name, child)
                    .settings(settings.clone())
                    .build(),
            )
        }
    });
    registry
}

fn observer_trace(history: Rc<RefCell<Vec<String>>>) -> NavigatorObserver {
    NavigatorObserver::new(move |event| {
        let (kind, route, previous) = match event {
            NavigationEvent::Pushed { route, previous } => ("push", route, previous),
            NavigationEvent::Popped { route, previous } => ("pop", route, previous),
            NavigationEvent::Replaced { route, previous } => ("replace", route, Some(previous)),
            _ => return,
        };
        fn page_name(route: &Route) -> &str {
            assert!(matches!(route.presentation, RoutePresentation::Page { .. }));
            route.settings.name()
        }
        history.borrow_mut().push(format!(
            "{kind} {} {}",
            page_name(&route),
            previous.as_ref().map_or("-", page_name)
        ));
    })
}

fn attach_trace(
    navigator: &Navigator,
    trace: &NavigatorObserver,
) -> incular_navigation::NavigatorObserverMount {
    trace.bind_mounted(navigator)
}

/// navigator_test.dart:779
#[test]
fn mounted_named_push_and_pop_report_actual_route_predecessors() {
    let navigator = Navigator::new();
    let registry = tap_routes();
    let history = Rc::new(RefCell::new(Vec::new()));
    let observer = observer_trace(history.clone());
    let _attached = attach_trace(&navigator, &observer);
    registry.initialize_named_routes(&navigator, "/").unwrap();

    let mut host = Host::mount(&navigator);
    host.visible("/");
    assert_eq!(history.take(), ["push / -"]);
    host.tap();
    host.settle(16);
    host.visible("/A");
    assert_eq!(history.take(), ["push /A /"]);
    host.tap();
    host.settle(566);
    host.visible("/");
    assert_eq!(history.take(), ["pop /A /"]);
}

/// navigator_test.dart:848
#[test]
fn observer_list_edits_take_effect_on_the_same_mounted_navigator() {
    let navigator = Navigator::new();
    let registry = tap_routes();
    registry.initialize_named_routes(&navigator, "/").unwrap();
    let first_history = Rc::new(RefCell::new(Vec::new()));
    let second_history = Rc::new(RefCell::new(Vec::new()));
    let first = observer_trace(first_history.clone());
    let second = observer_trace(second_history.clone());
    let observers = RouteOutletObservers::new([first.clone()]);
    let mut host = Host::with_observer_list(&navigator, Some(observers.clone()));
    let root_id = navigator.current().unwrap().id;
    let root_element = host
        .runtime
        .tree()
        .element_with_key(&Key::from("/"))
        .unwrap();
    host.visible("/");
    assert!(first.is_active() && !second.is_active());
    assert!(second_history.borrow().is_empty());

    observers.set([first.clone(), second.clone()]);
    host.frame(8);
    assert_eq!(
        host.runtime.tree().element_with_key(&Key::from("/")),
        Some(root_element)
    );
    assert!(
        second_history.borrow().is_empty(),
        "an added observer does not replay the root"
    );
    host.tap();
    host.settle(16);
    host.visible("/A");
    assert_eq!(second_history.take(), ["push /A /"]);

    observers.set([first]);
    host.frame(550);
    assert!(!second.is_active());
    host.tap();
    host.settle(566);
    host.visible("/");
    assert!(second_history.borrow().is_empty());
    assert_eq!(first_history.take(), ["push /A /", "pop /A /"]);
    assert_eq!(navigator.current().unwrap().id, root_id);
    assert_eq!(
        host.runtime.tree().element_with_key(&Key::from("/")),
        Some(root_element)
    );
}

/// navigator_test.dart:902
#[test]
fn startup_notifies_named_route_observers_in_order_with_each_predecessor() {
    let navigator = Navigator::new();
    let registry = animated_named_routes(Duration::from_millis(300));
    let history = Rc::new(RefCell::new(Vec::new()));
    let observer = observer_trace(history.clone());
    let _attached = attach_trace(&navigator, &observer);
    registry
        .initialize_named_routes(&navigator, "/A/B")
        .unwrap();

    let host = Host::mount(&navigator);
    host.visible("/A/B");
    assert_eq!(history.take(), ["push / -", "push /A /", "push /A/B /A"]);
}

/// navigator_test.dart:1295
#[test]
fn a_tap_pops_two_named_routes_before_replacing_root_with_the_new_route() {
    let navigator = Navigator::new();
    let registry = tap_routes();
    registry
        .initialize_named_routes(&navigator, "/A/B")
        .unwrap();
    let history = Rc::new(RefCell::new(Vec::new()));
    let observer = observer_trace(history.clone());
    let _attached = attach_trace(&navigator, &observer);
    let mut host = Host::mount(&navigator);
    host.visible("/A/B");

    host.tap();
    host.frame(16);
    host.frame(32);
    assert_eq!(history.take(), ["pop /A/B /A", "pop /A /", "replace /C /"]);
    host.settle(40);
    host.visible("/C");
    assert_eq!(navigator.routes().len(), 1);
}

#[test]
fn a_design_neutral_declarative_page_builds_under_the_navigator() {
    let navigator = Navigator::new();
    navigator.set_on_pop_page(|_, _| false);
    navigator
        .set_pages([Page::new(
            "/",
            Widget::from(Text::new("Page 1")).with_key("page-one"),
        )])
        .unwrap();
    let host = Host::mount(&navigator);
    let matches = host
        .runtime
        .tree()
        .semantics()
        .iter()
        .filter(|(_, node)| node.label.as_deref() == Some("Page 1"))
        .count();
    assert_eq!(matches, 1);
    assert_eq!(
        host.in_page("page-one", |context| ModalRoute::of(context).unwrap().id()),
        navigator.current().unwrap().id
    );
}

#[test]
fn a_declarative_page_carries_the_neutral_route_builder_options_into_its_mounted_scope() {
    let navigator = Navigator::new();
    navigator.set_on_pop_page(|_, _| false);
    let descriptor =
        PageRouteBuilder::new("/test", Widget::from(Text::new("Page")).with_key("page"))
            .maintain_state(false)
            .fullscreen_dialog(true)
            .allow_snapshotting(false)
            .build();
    navigator
        .set_pages([Page::new(descriptor.name, descriptor.child)
            .presentation(descriptor.presentation)
            .transition(descriptor.transition)])
        .unwrap();
    let host = Host::mount(&navigator);
    host.in_page("page", |context| {
        let mounted = ModalRoute::of(context).unwrap();
        assert_eq!(mounted.settings().name(), "/test");
        assert!(matches!(
            mounted.route().presentation,
            RoutePresentation::Page {
                maintain_state: false,
                fullscreen_dialog: true,
                ..
            }
        ));
        let animation = mounted.route().transition.route_animation().unwrap();
        assert!(!animation.allows_snapshotting());
    });
}

#[test]
fn a_host_back_swipe_cannot_interrupt_a_forward_route_transition() {
    use incular_platform::{BackGestureEvent, PredictiveBackEvent, SwipeEdge};

    let nav = Navigator::new();
    let registry = animated_named_routes(Duration::from_millis(300));
    registry.initialize_named_routes(&nav, "/").unwrap();
    let mut host = Host::mount(&nav);
    let pushed = registry.navigate(&nav, "/A").unwrap();
    let animation = nav.current().unwrap().transition.animation().unwrap();
    let event =
        |progress| PredictiveBackEvent::new(Some(Offset::new(5., 550.)), progress, SwipeEdge::Left);

    host.frame(16);
    host.frame(16);
    host.frame(116);
    let advancing = animation.value();
    assert!(
        advancing > 0. && advancing < 1.,
        "push is mid-transition: {advancing}"
    );
    assert!(
        !host
            .runtime
            .handle_back_gesture(BackGestureEvent::Start(event(0.)))
    );
    assert!(!nav.pop_gesture_enabled());
    assert!(
        !host
            .runtime
            .handle_back_gesture(BackGestureEvent::Update(event(0.625)))
    );
    assert!(!host.runtime.handle_back_gesture(BackGestureEvent::Commit));
    assert!(!nav.user_gesture_in_progress());
    assert_eq!(
        animation.value(),
        advancing,
        "rejected gesture did not disturb the animation"
    );
    assert_eq!(nav.current().unwrap().id, pushed);

    host.frame(500);
    assert!(animation.is_completed());
    assert!(nav.pop_gesture_enabled());
    assert!(
        host.runtime
            .handle_back_gesture(BackGestureEvent::Start(event(0.)))
    );
    assert!(
        host.runtime
            .handle_back_gesture(BackGestureEvent::Update(event(0.625)))
    );
    assert_eq!(animation.value(), 0.375);
    assert!(host.runtime.handle_back_gesture(BackGestureEvent::Commit));
    host.settle(600);
    assert_eq!(nav.current().unwrap().name, "/");
    host.visible("/");
}

#[test]
fn mixed_named_route_durations_each_use_their_own_forward_and_reverse_clock() {
    let nav = Navigator::new();
    let registry = RouteRegistry::new();
    registry.set_on_generate_route(|settings| {
        let name = settings.name_option()?;
        let (forward, reverse) = match name {
            "/" => (300, 300),
            "/A" => (456, 567),
            "/B" => (450, 450),
            _ => return None,
        };
        Some(
            named_route_with_duration(name, Duration::from_millis(forward))
                .reverse_transition_duration(Duration::from_millis(reverse))
                .settings(settings.clone())
                .build(),
        )
    });
    registry.initialize_named_routes(&nav, "/").unwrap();
    let mut host = Host::mount(&nav);
    host.visible("/");

    let push = |host: &mut Host, name: &str, start: u64, duration: u64| {
        registry.navigate(&nav, name).unwrap();
        let clock = nav.current().unwrap().transition.animation().unwrap();
        host.frame(start);
        host.frame(start);
        host.frame(start + duration / 2);
        assert!(
            (clock.value_f64() - 0.5).abs() < 1e-6,
            "{name} midpoint = {}",
            clock.value_f64()
        );
        host.frame(start + duration);
        host.frame(start + duration + 16);
        assert!(clock.is_completed());
        host.visible(name);
    };
    push(&mut host, "/A", 16, 456);
    push(&mut host, "/B", 500, 450);

    let pop = |host: &mut Host, retiring: &str, revealed: &str, start: u64, duration: u64| {
        let clock = nav.current().unwrap().transition.animation().unwrap();
        assert_eq!(nav.pop().unwrap().name, retiring);
        host.frame(start);
        host.frame(start);
        let elapsed = duration / 2;
        host.frame(start + elapsed);
        let expected = 1. - elapsed as f64 / duration as f64;
        assert!(
            (clock.value_f64() - expected).abs() < 1e-6,
            "{retiring} midpoint = {}",
            clock.value_f64()
        );
        assert!(
            mounted(host, retiring),
            "{retiring} still has its live exit"
        );
        host.frame(start + duration);
        host.frame(start + duration + 16);
        assert!(clock.is_dismissed());
        assert!(
            !mounted(host, retiring),
            "{retiring} detached after its own reverse duration"
        );
        host.visible(revealed);
    };
    pop(&mut host, "/B", "/A", 1000, 450);
    pop(&mut host, "/A", "/", 1500, 567);
    assert!(!nav.can_pop());
}
