use std::{cell::RefCell, rc::Rc};

use incular_config::Constraints;
use incular_core::Size;
use incular_navigation::{Navigator, PageRouteBuilder, Route};
use incular_runtime::{RouteOutlet, Runtime};
use incular_widgets::{SizedBox, Stack, Widget};

const VIEW: Size = Size {
    width: 320.,
    height: 240.,
};

fn page(name: &'static str) -> Route {
    Route::new(name, Widget::from(SizedBox::expand()).with_key(name))
}

fn verify_nested_back(inner_constructed_first: bool, cover_opaque: bool) {
    let (outer, inner) = if inner_constructed_first {
        let inner = Navigator::new();
        (Navigator::new(), inner)
    } else {
        (Navigator::new(), Navigator::new())
    };
    let inner_home = inner.push(page("inner home"));
    let inner_detail = inner.push(page("inner detail"));

    let mut runtime = Runtime::new(Stack::new(Vec::<Widget>::new()).into()).unwrap();
    let scope = runtime.spawner().scope();
    let outer_outlet = Rc::new(RefCell::new(RouteOutlet::new(&outer, &scope)));
    let inner_outlet = Rc::new(RefCell::new(RouteOutlet::new(&inner, &scope)));
    let outer_base = outer.push(page("outer base"));
    let outer_home = outer.push(Route::new(
        "outer home",
        RouteOutlet::nested_widget(&inner_outlet),
    ));
    runtime
        .register_builder(runtime.tree().root().unwrap(), {
            let outlet = outer_outlet.clone();
            move || Stack::new([outlet.borrow().widget()]).into()
        })
        .unwrap();
    let constraints = Constraints::tight(VIEW);
    runtime.run_frame(constraints).unwrap();
    RouteOutlet::attach(&outer_outlet, &mut runtime).unwrap();
    RouteOutlet::attach_nested(&outer_outlet, &inner_outlet).unwrap();
    let draw = |runtime: &mut Runtime| {
        RouteOutlet::present_frame(&outer_outlet, runtime, constraints).unwrap();
    };
    draw(&mut runtime);
    let inner_key = "inner detail".into();
    let mounted = runtime.tree().element_with_key(&inner_key).unwrap();

    outer.push(
        PageRouteBuilder::new("outer cover", SizedBox::expand())
            .opaque(cover_opaque)
            .transition_duration(std::time::Duration::ZERO)
            .reverse_transition_duration(std::time::Duration::ZERO)
            .build(),
    );
    draw(&mut runtime);
    assert_eq!(runtime.tree().element_with_key(&inner_key), Some(mounted));
    assert!(runtime.handle_back_button());
    assert_eq!(
        outer.current().unwrap().id,
        outer_home,
        "Back first dismisses the covering route, not the hidden inner stack",
    );
    assert_eq!(inner.current().unwrap().id, inner_detail);
    draw(&mut runtime);
    assert_eq!(runtime.tree().element_with_key(&inner_key), Some(mounted));

    assert!(runtime.handle_back_button());
    assert_eq!(outer.current().unwrap().id, outer_home);
    assert_eq!(inner.current().unwrap().id, inner_home);
    draw(&mut runtime);
    assert!(
        runtime.handle_back_button(),
        "Back falls through at the nested root"
    );
    assert_eq!(outer.current().unwrap().id, outer_base);
    draw(&mut runtime);
    assert!(
        !runtime.handle_back_button(),
        "the visible root has no route to pop"
    );
}

#[test]
fn a_covered_nested_route_does_not_consume_system_back() {
    verify_nested_back(false, true);
}

#[test]
fn system_back_depends_on_route_containment_not_navigator_creation_order() {
    verify_nested_back(true, true);
}

#[test]
fn a_visible_but_noncurrent_nested_route_cannot_consume_system_back() {
    verify_nested_back(false, false);
}

#[test]
fn system_back_never_pops_a_navigator_that_is_not_mounted_in_this_view() {
    let navigator = Navigator::new();
    navigator.push(page("other root"));
    let detail = navigator.push(page("other detail"));
    let mut runtime = Runtime::new(SizedBox::expand().into()).unwrap();
    runtime.run_frame(Constraints::tight(VIEW)).unwrap();

    assert!(!runtime.handle_back_button());
    assert_eq!(navigator.current().unwrap().id, detail);
}
