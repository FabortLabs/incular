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

#[test]
fn a_predictive_swipe_tracks_only_the_active_branch_in_the_mounted_tree() {
    use incular_core::{Offset, time::Instant};
    use incular_widgets::{BackGestureEvent, PredictiveBackEvent, SwipeEdge};
    use std::time::Duration;

    let outer = Navigator::new();
    let inner = Navigator::new();
    let mut runtime = Runtime::new(Stack::new(Vec::<Widget>::new()).into()).unwrap();
    let scope = runtime.spawner().scope();
    let outer_outlet = Rc::new(RefCell::new(RouteOutlet::new(&outer, &scope)));
    let inner_outlet = Rc::new(RefCell::new(RouteOutlet::new(&inner, &scope)));

    let animated = |name| {
        PageRouteBuilder::new(name, SizedBox::expand())
            .transition_duration(Duration::from_millis(100))
            .reverse_transition_duration(Duration::ZERO)
            .build()
    };
    let inner_home = inner.push(page("inner home"));
    let inner_detail_route = animated("inner detail");
    let nested_animation = inner_detail_route.transition.animation().unwrap();
    let inner_detail = inner.push(inner_detail_route);
    outer.push(page("outer base"));
    let outer_nested = outer.push(Route::new(
        "outer nested",
        RouteOutlet::nested_widget(&inner_outlet),
    ));
    runtime
        .register_builder(runtime.tree().root().unwrap(), {
            let outlet = outer_outlet.clone();
            move || Stack::new([outlet.borrow().widget()]).into()
        })
        .unwrap();

    let now = Instant::now();
    let constraints = Constraints::tight(VIEW);
    runtime.run_frame_at(constraints, now).unwrap();
    RouteOutlet::attach(&outer_outlet, &mut runtime).unwrap();
    RouteOutlet::attach_nested(&outer_outlet, &inner_outlet).unwrap();
    let draw = |runtime: &mut Runtime, ms| {
        RouteOutlet::present_frame_at(
            &outer_outlet,
            runtime,
            constraints,
            now + Duration::from_millis(ms),
        )
        .unwrap();
    };
    draw(&mut runtime, 1);
    assert!(nested_animation.is_completed());

    let cover = animated("cover");
    let cover_animation = cover.transition.animation().unwrap();
    let cover_id = outer.push(cover);
    draw(&mut runtime, 2);
    draw(&mut runtime, 150);
    assert!(cover_animation.is_completed());
    let swipe = |progress| {
        PredictiveBackEvent::new(Some(Offset::new(12., 100.)), progress, SwipeEdge::Left)
    };

    assert!(runtime.handle_back_gesture(BackGestureEvent::Start(swipe(0.))));
    assert!(outer.user_gesture_in_progress());
    assert!(
        !inner.user_gesture_in_progress(),
        "the hidden child cannot follow this swipe"
    );
    assert!(runtime.handle_back_gesture(BackGestureEvent::Update(swipe(0.25))));
    assert!((cover_animation.value() - 0.75).abs() < 1e-5);
    assert_eq!(nested_animation.value(), 1.);
    assert!(runtime.handle_back_gesture(BackGestureEvent::Commit));
    assert_eq!(outer.current().unwrap().id, outer_nested);
    assert_eq!(inner.current().unwrap().id, inner_detail);
    assert!(!outer.user_gesture_in_progress());

    draw(&mut runtime, 151);
    assert!(runtime.handle_back_gesture(BackGestureEvent::Start(swipe(0.))));
    assert!(!outer.user_gesture_in_progress());
    assert!(inner.user_gesture_in_progress());
    assert!(runtime.handle_back_gesture(BackGestureEvent::Update(swipe(0.50))));
    assert!((nested_animation.value() - 0.50).abs() < 1e-5);
    // Another navigation can cover the follower while the finger is
    // down. A late sample/commit must cancel that follower, not pop it.
    outer.push(page("interrupting cover"));
    draw(&mut runtime, 152);
    assert!(!runtime.handle_back_gesture(BackGestureEvent::Update(swipe(0.75))));
    assert!(!runtime.handle_back_gesture(BackGestureEvent::Commit));
    assert!(!inner.user_gesture_in_progress());
    assert_eq!(inner.current().unwrap().id, inner_detail);
    assert_eq!(outer.current().unwrap().name, "interrupting cover");
    assert!(runtime.handle_back_button());
    draw(&mut runtime, 153);
    draw(&mut runtime, 350);

    assert!(runtime.handle_back_gesture(BackGestureEvent::Start(swipe(0.))));
    assert!(inner.user_gesture_in_progress());
    assert!(runtime.handle_back_gesture(BackGestureEvent::Commit));
    assert_eq!(inner.current().unwrap().id, inner_home);
    assert_eq!(outer.current().unwrap().id, outer_nested);
    assert!(!inner.user_gesture_in_progress());
    assert_ne!(outer.current().unwrap().id, cover_id);
}
