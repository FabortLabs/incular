use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_config::Constraints;
use incular_core::{DiagnosticLevel, FlutterError, Size};
use incular_runtime::Runtime;
use incular_widgets::{Text, Widget, WidgetsApp};

fn draw(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
}

fn page(label: &'static str, builds: Rc<Cell<usize>>) -> Widget {
    Widget::stateful_builder(Rc::new(Cell::new(0)), move |_| {
        builds.set(builds.get() + 1);
        Text::new(label).into()
    })
    .with_key(label)
}

fn visible(runtime: &Runtime, label: &str) -> bool {
    runtime
        .tree()
        .semantics()
        .iter()
        .any(|(_, node)| node.label.as_deref() == Some(label))
}

/// navigator_test.dart:3007
#[test]
fn pushing_an_opaque_named_route_retains_the_covered_page_without_rebuilding_it() {
    let home_builds = Rc::new(Cell::new(0));
    let next_builds = Rc::new(Cell::new(0));
    let app = WidgetsApp::new(page("home", home_builds.clone())).route("/a", {
        let next_builds = next_builds.clone();
        move || page("next", next_builds.clone())
    });
    let controller = app.controller();
    let mut runtime = Runtime::new(app.into()).unwrap();
    draw(&mut runtime);
    let home_key = "home".into();
    let home = runtime.tree().element_with_key(&home_key).unwrap();
    assert_eq!([home_builds.get(), next_builds.get()], [1, 0]);
    assert!(visible(&runtime, "home"));

    controller.push_route("/a").unwrap();
    draw(&mut runtime);
    draw(&mut runtime);
    assert_eq!(runtime.tree().element_with_key(&home_key), Some(home));
    assert!(!visible(&runtime, "home"));
    assert!(visible(&runtime, "next"));
    assert_eq!([home_builds.get(), next_builds.get()], [1, 1]);

    assert!(controller.dispatch_back());
    draw(&mut runtime);
    assert_eq!(runtime.tree().element_with_key(&home_key), Some(home));
    assert!(visible(&runtime, "home"));
    assert!(!visible(&runtime, "next"));
    assert!(runtime.tree().element_with_key(&"next".into()).is_none());
    assert_eq!([home_builds.get(), next_builds.get()], [1, 1]);
}

/// navigator_test.dart:3037
#[test]
fn initial_route_prefixes_are_mounted_offstage_and_reveal_the_same_elements() {
    let builds = [
        Rc::new(Cell::new(0)),
        Rc::new(Cell::new(0)),
        Rc::new(Cell::new(0)),
    ];
    let app = WidgetsApp::new(page("+/+", builds[0].clone()))
        .initial_route("/a/b")
        .on_generate_route({
            let builds = builds.clone();
            move |route| match route.location() {
                "/a" => Some(page("+/a+", builds[1].clone())),
                "/a/b" => Some(page("+/a/b+", builds[2].clone())),
                _ => None,
            }
        });
    let controller = app.controller();
    let mut runtime = Runtime::new(app.into()).unwrap();
    draw(&mut runtime);
    let keys = ["+/+", "+/a+", "+/a/b+"].map(Into::into);
    let ids = keys
        .clone()
        .map(|key| runtime.tree().element_with_key(&key));
    assert!(
        ids.iter().all(Option::is_some),
        "all initial pages are mounted: {ids:?}"
    );

    for top in (0..3).rev() {
        assert_eq!(
            ["+/+", "+/a+", "+/a/b+"].map(|label| visible(&runtime, label)),
            std::array::from_fn(|index| index == top)
        );
        assert_eq!(
            keys.clone()
                .map(|key| runtime.tree().element_with_key(&key)),
            std::array::from_fn(|index| if index <= top { ids[index] } else { None })
        );
        assert_eq!(builds.each_ref().map(|count| count.get()), [1, 1, 1]);
        if top != 0 {
            assert!(controller.dispatch_back());
            draw(&mut runtime);
        }
    }
}

#[test]
fn two_pushes_of_the_same_name_own_independent_mounted_pages() {
    let factory_calls = Rc::new(Cell::new(0));
    let calls = factory_calls.clone();
    let app = WidgetsApp::empty().route("/a", move || {
        let ordinal = calls.get();
        calls.set(ordinal + 1);
        let label = ["first /a", "second /a"][ordinal];
        Widget::from(Text::new(label)).with_key(label)
    });
    let controller = app.controller();
    let mut runtime = Runtime::new(app.into()).unwrap();
    draw(&mut runtime);

    controller.push_route("/a").unwrap();
    draw(&mut runtime);
    let first_key = "first /a".into();
    let first = runtime.tree().element_with_key(&first_key).unwrap();
    controller.push_route("/a").unwrap();
    draw(&mut runtime);
    assert_eq!(runtime.tree().element_with_key(&first_key), Some(first));
    assert!(!visible(&runtime, "first /a"));
    assert!(visible(&runtime, "second /a"));
    assert_eq!(factory_calls.get(), 2);

    assert!(controller.dispatch_back());
    draw(&mut runtime);
    assert_eq!(runtime.tree().element_with_key(&first_key), Some(first));
    assert!(visible(&runtime, "first /a"));
    assert!(!visible(&runtime, "second /a"));
    assert_eq!(
        factory_calls.get(),
        2,
        "back does not call the page factory"
    );
}

/// navigator_test.dart:2734
#[test]
fn startup_keeps_known_prefixes_when_an_intermediate_named_route_is_missing() {
    let app = WidgetsApp::new(Widget::from(Text::new("Root")).with_key("Root"))
        .initial_route("/A/B/C")
        .route_widget("/A", Widget::from(Text::new("A")).with_key("A"))
        .route_widget("/A/B/C", Widget::from(Text::new("ABC")).with_key("ABC"));
    let controller = app.controller();
    let mut runtime = Runtime::new(app.into()).unwrap();
    draw(&mut runtime);

    let keys = ["Root", "A", "ABC"].map(Into::into);
    let mounted = keys
        .clone()
        .map(|key| runtime.tree().element_with_key(&key));
    assert!(mounted.iter().all(Option::is_some));
    assert_eq!(
        controller
            .route_stack()
            .iter()
            .map(|entry| entry.location())
            .collect::<Vec<_>>(),
        ["/", "/A", "/A/B/C"]
    );
    assert!(visible(&runtime, "ABC") && !visible(&runtime, "Root") && !visible(&runtime, "A"));

    assert!(controller.dispatch_back());
    draw(&mut runtime);
    assert_eq!(
        keys.map(|key| runtime.tree().element_with_key(&key)),
        [mounted[0], mounted[1], None]
    );
    assert!(visible(&runtime, "A") && !visible(&runtime, "Root") && !visible(&runtime, "ABC"));
}

/// navigator_test.dart:3079
#[test]
fn a_custom_initial_generator_receives_the_verbatim_path_and_owns_the_startup_stack() {
    use incular_widgets::RouteInformation;

    let paths = Rc::new(RefCell::new(Vec::new()));
    let app = WidgetsApp::empty()
        .initial_route("Hello World")
        .on_generate_initial_routes({
            let paths = paths.clone();
            move |path| {
                paths.borrow_mut().push(path.to_owned());
                path.split(' ')
                    .map(|name| (RouteInformation::new(name), Text::new(name).into()))
                    .collect()
            }
        });
    let controller = app.controller();
    let mut runtime = Runtime::new(app.into()).unwrap();
    draw(&mut runtime);
    assert_eq!(*paths.borrow(), ["Hello World"]);
    assert!(visible(&runtime, "World") && !visible(&runtime, "Hello"));

    assert!(controller.dispatch_back());
    draw(&mut runtime);
    assert_eq!(*paths.borrow(), ["Hello World"]);
    assert!(visible(&runtime, "Hello") && !visible(&runtime, "World"));
}

/// navigator_test.dart:2765
#[test]
fn a_missing_startup_leaf_discards_the_partial_stack_and_shows_only_root() {
    let app = WidgetsApp::new(Widget::from(Text::new("Root")).with_key("Root"))
        .initial_route("/A/B/C")
        .route_widget("/A", Widget::from(Text::new("A")).with_key("A"))
        .route_widget("/A/B", Widget::from(Text::new("AB")).with_key("AB"));
    let controller = app.controller();
    let reports = Rc::new(RefCell::new(Vec::new()));
    let mut runtime = FlutterError::with_error_handler(
        {
            let reports = reports.clone();
            let controller = controller.clone();
            move |details| {
                // The report is post-admission: a handler can inspect the
                // settled root without recursively starting the app.
                assert_eq!(controller.current_route().location(), "/");
                reports.borrow_mut().push((
                    details.summary().as_str().to_owned(),
                    details
                        .to_diagnostics_node()
                        .to_string_deep(DiagnosticLevel::Info),
                ));
            }
        },
        || {
            let mut runtime = Runtime::new(app.into()).unwrap();
            draw(&mut runtime);
            draw(&mut runtime);
            runtime
        },
    );
    if cfg!(debug_assertions) {
        let reports = reports.borrow();
        assert_eq!(reports.len(), 1);
        let (summary, full) = &reports[0];
        assert_eq!(summary, "Could not navigate to initial route.");
        assert!(full.contains("The requested route name was: \"/A/B/C\""));
        let normalized = full.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(normalized.contains(
            "the initial route specified will be ignored and \"/\" will be used instead."
        ));
    } else {
        assert!(reports.borrow().is_empty());
    }
    draw(&mut runtime);

    assert_eq!(controller.current_route().location(), "/");
    assert_eq!(controller.route_stack().len(), 1);
    assert!(visible(&runtime, "Root"));
    for key in ["A", "AB"] {
        assert!(!visible(&runtime, key));
        assert!(runtime.tree().element_with_key(&key.into()).is_none());
    }
    assert!(!controller.dispatch_back());
}

#[test]
fn relative_startup_names_fall_back_without_an_absolute_deep_link_report() {
    let app = WidgetsApp::new(Text::new("Root")).initial_route("Unregistered route");
    let reports = Rc::new(Cell::new(0));
    let runtime = FlutterError::with_error_handler(
        {
            let reports = reports.clone();
            move |_| reports.set(reports.get() + 1)
        },
        || {
            let mut runtime = Runtime::new(app.into()).unwrap();
            draw(&mut runtime);
            runtime
        },
    );
    assert!(visible(&runtime, "Root"));
    assert_eq!(reports.get(), 0);
}
