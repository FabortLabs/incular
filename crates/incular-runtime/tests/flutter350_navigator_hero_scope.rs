//! Mounted ownership and transfer of inherited Navigator Hero controllers.

use incular_config::{Constraints, TextDirection};
use incular_core::{DiagnosticLevel, FlutterError, Size};
use incular_navigation::{
    HeroController, HeroControllerScope, NavigationEvent, Navigator, PageRouteBuilder, Route,
};
use incular_runtime::{RouteOutlet, Runtime};
use incular_widgets::{Directionality, Stack, Text, Widget, internal::Key};
use std::{cell::RefCell, rc::Rc};

const VIEW: Size = Size {
    width: 400.,
    height: 300.,
};

type PushLog = Rc<RefCell<Vec<(String, Option<String>)>>>;

fn spy() -> (HeroController, PushLog) {
    let controller = HeroController::new();
    let log = PushLog::default();
    controller.set_navigation_observer({
        let log = log.clone();
        move |event| {
            if let NavigationEvent::Pushed { route, previous } = event {
                log.borrow_mut().push((
                    route.name.clone(),
                    previous.as_ref().map(|route| route.name.clone()),
                ));
            }
        }
    });
    (controller, log)
}

fn logs(entries: &[(&str, Option<&str>)]) -> Vec<(String, Option<String>)> {
    entries
        .iter()
        .map(|(name, prev)| (name.to_string(), prev.map(str::to_string)))
        .collect()
}

#[derive(Clone)]
struct Outlet {
    nav: Navigator,
    view: Rc<RefCell<RouteOutlet>>,
}

impl Outlet {
    fn new(runtime: &Runtime) -> Self {
        let nav = Navigator::new();
        let view = Rc::new(RefCell::new(RouteOutlet::new(
            &nav,
            &runtime.spawner().scope(),
        )));
        Self { nav, view }
    }

    fn scoped(&self, controller: &HeroController, key: &'static str) -> Widget {
        Widget::from(HeroControllerScope::new(
            controller.clone(),
            self.view.borrow().widget(),
        ))
        .with_key(key)
    }

    fn push(&self, label: &'static str) {
        self.nav.push(Route::new(
            label,
            Widget::from(Text::new(label)).with_key(label),
        ));
    }
}

fn scene(children: impl IntoIterator<Item = Widget>) -> Widget {
    Directionality::new(TextDirection::Ltr, Stack::new(children)).into()
}

struct Host {
    runtime: Runtime,
}

impl Host {
    fn new() -> Self {
        Self {
            runtime: Runtime::new(scene([])).unwrap(),
        }
    }

    fn outlet(&self) -> Outlet {
        Outlet::new(&self.runtime)
    }

    fn draw(&mut self, children: impl IntoIterator<Item = Widget>) {
        let root = self.runtime.tree().root().unwrap();
        self.runtime.schedule_update(root, scene(children)).unwrap();
        self.runtime.run_frame(Constraints::tight(VIEW)).unwrap();
        self.runtime.tree().verify_invariants().unwrap();
    }

    fn seen(&self, label: &str) -> bool {
        self.runtime
            .tree()
            .semantics()
            .iter()
            .any(|(_, node)| node.label.as_deref() == Some(label))
    }
}

/// navigator_test.dart:3385
#[test]
fn inherited_controller_observes_the_nearest_navigator_and_not_its_nested_child() {
    let mut host = Host::new();
    let (controller, pushes) = spy();
    let top = host.outlet();
    let sub = host.outlet();
    host.draw([top.scoped(&controller, "top scope")]);
    RouteOutlet::attach(&top.view, &mut host.runtime).unwrap();
    RouteOutlet::attach_nested(&top.view, &sub.view).unwrap();
    let draw_top = |host: &mut Host| {
        RouteOutlet::present_frame(&top.view, &mut host.runtime, Constraints::tight(VIEW)).unwrap();
        host.runtime.tree().verify_invariants().unwrap();
    };
    top.nav
        .push(Route::new("top1", RouteOutlet::nested_widget(&sub.view)));
    sub.push("sub1");
    draw_top(&mut host);
    assert!(host.seen("sub1"));
    assert_eq!(pushes.take(), logs(&[("top1", None)]));

    sub.push("sub2");
    draw_top(&mut host);
    assert!(host.seen("sub2"));
    assert!(pushes.borrow().is_empty());

    top.push("top2");
    draw_top(&mut host);
    assert!(host.seen("top2") && !host.seen("sub2"));
    assert_eq!(pushes.take(), logs(&[("top2", Some("top1"))]));
}

/// navigator_test.dart:3461
#[test]
fn replacing_the_mounted_navigator_transfers_the_existing_controller_without_double_observing() {
    let mut host = Host::new();
    let (controller, pushes) = spy();
    let old = host.outlet();
    let new = host.outlet();
    host.draw([old.scoped(&controller, "scope")]);
    old.push("navigator1");
    host.draw([old.scoped(&controller, "scope")]);

    host.draw([new.scoped(&controller, "scope")]);
    new.push("navigator2");
    host.draw([new.scoped(&controller, "scope")]);
    pushes.take();
    old.push("old outlet");
    new.push("new route");
    host.draw([new.scoped(&controller, "scope")]);
    assert!(host.seen("new route") && !host.seen("old outlet"));
    assert_eq!(pushes.take(), logs(&[("new route", Some("navigator2"))]));
    assert_eq!(
        controller.navigator().unwrap().current().unwrap().name,
        "new route"
    );

    host.draw([]);
    assert!(controller.navigator().is_none());
    new.push("after removal");
    assert!(pushes.borrow().is_empty());
}

/// navigator_test.dart:3536
#[test]
fn swapping_scopes_transfers_both_controllers_without_remounting_the_routes() {
    let mut host = Host::new();
    let (first, first_pushes) = spy();
    let (second, second_pushes) = spy();
    let a = host.outlet();
    let b = host.outlet();
    host.draw([a.scoped(&first, "slot a"), b.scoped(&second, "slot b")]);
    a.push("navigator1");
    b.push("navigator2");
    host.draw([a.scoped(&first, "slot a"), b.scoped(&second, "slot b")]);
    assert_eq!(first_pushes.take(), logs(&[("navigator1", None)]));
    assert_eq!(second_pushes.take(), logs(&[("navigator2", None)]));
    let root_a = host
        .runtime
        .tree()
        .element_with_key(&Key::from("navigator1"))
        .unwrap();
    let root_b = host
        .runtime
        .tree()
        .element_with_key(&Key::from("navigator2"))
        .unwrap();

    let errors = Rc::new(RefCell::new(Vec::new()));
    FlutterError::with_error_handler(
        {
            let errors = errors.clone();
            move |details| {
                errors
                    .borrow_mut()
                    .push(details.summary().as_str().to_owned())
            }
        },
        || host.draw([a.scoped(&second, "slot a"), b.scoped(&first, "slot b")]),
    );
    assert!(
        errors.borrow().is_empty(),
        "scope handoff must not be a conflict"
    );
    assert_eq!(
        host.runtime
            .tree()
            .element_with_key(&Key::from("navigator1")),
        Some(root_a)
    );
    assert_eq!(
        host.runtime
            .tree()
            .element_with_key(&Key::from("navigator2")),
        Some(root_b)
    );
    assert!(first_pushes.borrow().is_empty() && second_pushes.borrow().is_empty());

    b.push("new route2");
    host.draw([a.scoped(&second, "slot a"), b.scoped(&first, "slot b")]);
    assert!(host.seen("new route2"));
    assert_eq!(
        first_pushes.take(),
        logs(&[("new route2", Some("navigator2"))])
    );
    assert!(second_pushes.borrow().is_empty());
    a.push("new route1");
    host.draw([a.scoped(&second, "slot a"), b.scoped(&first, "slot b")]);
    assert!(host.seen("new route1"));
    assert_eq!(
        second_pushes.take(),
        logs(&[("new route1", Some("navigator1"))])
    );
    assert!(first_pushes.borrow().is_empty());
}

#[cfg(debug_assertions)]
fn capture_scope_conflict() -> String {
    let mut host = Host::new();
    let controller = HeroController::new();
    let a = host.outlet();
    let b = host.outlet();
    for (outlet, name) in [(&a, "navigator1"), (&b, "navigator2")] {
        outlet
            .nav
            .push(PageRouteBuilder::new(name, Text::new(name)).build());
    }
    let reports = Rc::new(RefCell::new(Vec::new()));
    FlutterError::with_error_handler(
        {
            let reports = reports.clone();
            move |details| {
                reports.borrow_mut().push(
                    details
                        .to_diagnostics_node()
                        .to_string_deep(DiagnosticLevel::Info),
                )
            }
        },
        || {
            host.draw([
                a.scoped(&controller, "slot a"),
                b.scoped(&controller, "slot b"),
            ]);
            host.draw([
                a.scoped(&controller, "slot a"),
                b.scoped(&controller, "slot b"),
            ]);
        },
    );
    let observed = reports.take();
    assert_eq!(
        observed.len(),
        1,
        "exactly one conflict for two still-mounted owners"
    );
    observed.into_iter().next().unwrap()
}

/// navigator_test.dart:3685
#[cfg(debug_assertions)]
#[test]
fn simultaneous_sibling_navigators_report_exclusive_controller_ownership() {
    let report = capture_scope_conflict();
    assert!(report.contains("A HeroController can not be shared by multiple Navigators."));
}

/// navigator_test.dart:3727
#[cfg(debug_assertions)]
#[test]
fn exclusive_ownership_diagnostic_names_both_navigators_and_the_scope_fix() {
    let report = capture_scope_conflict();
    let normalized = report.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(normalized.contains("A HeroController can not be shared by multiple Navigators. The Navigators that share the same HeroController are:"));
    let identifiers: Vec<_> = report
        .split("NavigatorState#")
        .skip(1)
        .map(|tail| {
            let (id, state) = tail.split_at(5);
            assert!(id.chars().all(|c| c.is_ascii_hexdigit()));
            assert!(state.starts_with("(tickers: tracking 1 ticker)"));
            id
        })
        .collect();
    assert_eq!(identifiers.len(), 2);
    assert_ne!(identifiers[0], identifiers[1]);
    assert!(normalized.contains("Please create a HeroControllerScope for each Navigator or use a HeroControllerScope.none to prevent subtree from receiving a HeroController."));
}
