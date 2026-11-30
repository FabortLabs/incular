use std::{cell::RefCell, rc::Rc};

use incular_config::Constraints;
use incular_core::Size;
use incular_navigation::{Navigator, Route, RouteAnnouncement};
use incular_runtime::{RouteOutlet, Runtime};
use incular_widgets::{SizedBox, Stack, Widget};

#[derive(Default)]
struct Observed {
    previous: Option<Option<String>>,
    next: Option<Option<String>>,
    popped: Vec<String>,
}

fn watched(name: &str, state: &Rc<RefCell<Observed>>) -> Route {
    let state = state.clone();
    Route::new(name, Widget::from(SizedBox::expand()).with_key(name)).on_announcement(
        move |event| match event {
            RouteAnnouncement::PreviousChanged(route) => {
                state.borrow_mut().previous = Some(route.map(|route| route.name));
            }
            RouteAnnouncement::NextChanged(route) => {
                state.borrow_mut().next = Some(route.map(|route| route.name));
            }
            RouteAnnouncement::PoppedNext(route) => state.borrow_mut().popped.push(route.name),
        },
    )
}

/// navigator_test.dart:3332
#[test]
fn the_first_and_last_mounted_routes_are_announced_with_exact_neighbors() {
    let nav = Navigator::new();
    let first = Rc::new(RefCell::new(Observed::default()));
    let second = Rc::new(RefCell::new(Observed::default()));
    let root = nav.push(watched("/", &first));
    nav.push(watched("/second", &second));

    let mut runtime = Runtime::new(Stack::new(Vec::<Widget>::new()).into()).unwrap();
    let outlet = Rc::new(RefCell::new(RouteOutlet::new(
        &nav,
        &runtime.spawner().scope(),
    )));
    runtime
        .register_builder(runtime.tree().root().unwrap(), {
            let outlet = outlet.clone();
            move || Stack::new([outlet.borrow().widget()]).into()
        })
        .unwrap();
    let bounds = Constraints::tight(Size::new(320., 240.));
    runtime.run_frame(bounds).unwrap();
    RouteOutlet::attach(&outlet, &mut runtime).unwrap();
    RouteOutlet::present_frame(&outlet, &mut runtime, bounds).unwrap();
    assert!(runtime.tree().element_with_key(&"/second".into()).is_some());

    assert_eq!(first.borrow().previous, Some(None));
    assert_eq!(
        first.borrow().next.as_ref().unwrap().as_deref(),
        Some("/second")
    );
    assert_eq!(
        second.borrow().previous.as_ref().unwrap().as_deref(),
        Some("/")
    );
    assert_eq!(second.borrow().next, Some(None));
    assert!(first.borrow().popped.is_empty());
    assert!(second.borrow().popped.is_empty());

    nav.pop().unwrap();
    assert_eq!(first.borrow().popped, ["/second"]);
    assert_eq!(
        first.borrow().next.as_ref().unwrap().as_deref(),
        Some("/second"),
        "no redundant next-null event after didPopNext"
    );
    assert_eq!(nav.current().unwrap().id, root);
}

#[test]
fn replacing_or_removing_a_covered_neighbor_does_not_report_it_as_popped() {
    let nav = Navigator::new();
    let first = Rc::new(RefCell::new(Observed::default()));
    let last = Rc::new(RefCell::new(Observed::default()));
    nav.push(watched("/", &first));
    let between = nav.push(Route::new("B", SizedBox::expand()));
    nav.push(watched("C", &last));
    assert_eq!(
        last.borrow().previous.as_ref().unwrap().as_deref(),
        Some("B")
    );
    nav.replace_route(between, Route::new("D", SizedBox::expand()))
        .unwrap();
    assert_eq!(first.borrow().next.as_ref().unwrap().as_deref(), Some("D"));
    assert_eq!(
        last.borrow().previous.as_ref().unwrap().as_deref(),
        Some("D")
    );
    assert!(first.borrow().popped.is_empty());
    assert!(last.borrow().popped.is_empty());

    let middle = nav.routes()[1].id;
    nav.remove_route(middle).unwrap();
    assert_eq!(first.borrow().next.as_ref().unwrap().as_deref(), Some("C"));
    assert_eq!(
        last.borrow().previous.as_ref().unwrap().as_deref(),
        Some("/")
    );
    assert!(first.borrow().popped.is_empty());
}
