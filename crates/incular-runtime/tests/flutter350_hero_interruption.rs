//! Flutter 3.50 Hero pop interrupting an in-progress push.
use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_config::Constraints;
use incular_core::{Lerp, Offset, Rect, Size, time::Instant};
use incular_navigation::{HeroController, Navigator, Route, RouteTransition};
use incular_runtime::{RouteOutlet, Runtime};
use incular_widgets::{
    Curve, Hero, HeroRectTween, Positioned, SizedBox, Stack, Widget, internal::Key,
};

fn page(x: f32, shuttle: &'static str) -> Widget {
    let child = Hero::new(
        "photo",
        SizedBox::from_dimensions(Some(40.), Some(40.), None::<Widget>),
    )
    .curve(Curve::Linear)
    .create_rect_tween(|begin, end| {
        HeroRectTween::custom(begin, end, |begin, end, t| {
            let k = t * t * t;
            let mut rect: Rect = begin.lerp(&end, t);
            rect.origin.x = begin.origin.x + (end.origin.x - begin.origin.x) * k;
            rect
        })
    })
    .flight_shuttle_builder(move |_, _| {
        Widget::from(SizedBox::shrink()).with_key(Key::from(shuttle))
    });
    Stack::new([Widget::from(Positioned::new(child).left(x).top(20.))]).into()
}

#[test]
fn interrupted_push_retraces_its_original_tween_with_the_same_shuttle() {
    let navigator = Navigator::new();
    let controller = HeroController::new();
    controller.attach(&navigator);
    navigator.push(Route::new("/home", page(10., "home-shuttle")));

    let mut runtime = Runtime::new(Stack::new(Vec::<Widget>::new()).into()).unwrap();
    let outlet = Rc::new(RefCell::new(RouteOutlet::new(
        &navigator,
        &runtime.spawner().scope(),
    )));
    runtime
        .register_builder(runtime.tree().root().unwrap(), {
            let outlet = Rc::clone(&outlet);
            move || Stack::new([outlet.borrow().widget(), controller.overlay()]).into()
        })
        .unwrap();
    let constraints = Constraints::tight(Size::new(800., 600.));
    let start = Instant::now();
    let at = |ms| start + Duration::from_millis(ms);
    runtime.run_frame_at(constraints, at(0)).unwrap();
    RouteOutlet::attach(&outlet, &mut runtime).unwrap();
    let frame = |runtime: &mut Runtime, ms| {
        RouteOutlet::present_frame_at(&outlet, runtime, constraints, at(ms)).unwrap();
    };
    frame(&mut runtime, 0);
    navigator.push(
        Route::new("/details", page(110., "detail-shuttle"))
            .transition(RouteTransition::fade_in(Duration::from_millis(300), at(16))),
    );
    let shuttle_key = Key::from("detail-shuttle");
    let home_shuttle_key = Key::from("home-shuttle");
    let shuttle = |runtime: &Runtime| {
        let tree = runtime.tree();
        let element = tree
            .element_with_key(&shuttle_key)
            .expect("the original shuttle remains mounted");
        let (transform, _) = tree.element_geometry(element).unwrap();
        assert!(tree.element_with_key(&home_shuttle_key).is_none());
        (element, transform.transform_point(Offset::ZERO).x)
    };
    // Pump the route into view, then the newly inserted shuttle.
    frame(&mut runtime, 16);
    frame(&mut runtime, 16);
    let identity = shuttle(&runtime).0;
    let mut positions = [10.; 5];
    for (t, position) in positions.iter_mut().enumerate().skip(1) {
        frame(&mut runtime, 16 + t as u64 * 30);
        let progress = t as f32 / 10.;
        *position = shuttle(&runtime).1;
        assert!((*position - (10. + 100. * progress.powi(3))).abs() < 0.001);
    }
    assert!(navigator.pop().is_some());
    frame(&mut runtime, 136);
    for (i, expected) in positions.into_iter().rev().enumerate() {
        frame(&mut runtime, 136 + i as u64 * 30);
        let (id, x) = shuttle(&runtime);
        assert_eq!(id, identity);
        assert!(
            (x - expected).abs() < 0.001,
            "reverse sample {i}: {x} != {expected}"
        );
    }
    frame(&mut runtime, 257);
    assert!(runtime.tree().element_with_key(&shuttle_key).is_none());

    // After a settled push, pop starts a fresh tween with the endpoints
    // swapped. It must *not* reuse the asymmetric path sampled above.
    navigator.push(
        Route::new("/details", page(110., "detail-shuttle")).transition(RouteTransition::fade_in(
            Duration::from_millis(300),
            at(280),
        )),
    );
    frame(&mut runtime, 280);
    frame(&mut runtime, 300);
    frame(&mut runtime, 590);
    assert!(runtime.tree().element_with_key(&shuttle_key).is_none());
    assert!(navigator.pop().is_some());
    frame(&mut runtime, 600);
    frame(&mut runtime, 600);
    let home_x = |runtime: &Runtime| {
        let tree = runtime.tree();
        let element = tree
            .element_with_key(&home_shuttle_key)
            .expect("fresh return shuttle");
        tree.element_geometry(element)
            .unwrap()
            .0
            .transform_point(Offset::ZERO)
            .x
    };
    assert!((home_x(&runtime) - 110.).abs() < 0.001);
    for tenth in 7..=8 {
        frame(&mut runtime, 600 + tenth * 30);
        let progress = tenth as f32 / 10.;
        let x = home_x(&runtime);
        assert!((x - (110. - 100. * progress.powi(3))).abs() < 0.001);
        assert!((x - positions[10 - tenth as usize]).abs() > 0.001);
    }
    frame(&mut runtime, 901);
    assert!(runtime.tree().element_with_key(&home_shuttle_key).is_none());
}

#[test]
fn popping_a_page_on_its_first_frame_removes_it_without_a_hero_shuttle() {
    use incular_navigation::PageRouteBuilder;

    let navigator = Navigator::new();
    let controller = HeroController::new();
    controller.attach(&navigator);
    let hero_page = |name: &'static str| {
        let child = Widget::from(SizedBox::from_dimensions(
            Some(24.),
            Some(24.),
            None::<Widget>,
        ))
        .with_key(Key::from(name));
        Hero::new("same-hero", child).flight_shuttle_builder(|_, _| {
            Widget::from(SizedBox::shrink()).with_key(Key::from("first-frame-shuttle"))
        })
    };
    navigator.push(PageRouteBuilder::new("/home", hero_page("home-endpoint")).build());

    let mut runtime = Runtime::new(Stack::new(Vec::<Widget>::new()).into()).unwrap();
    let outlet = Rc::new(RefCell::new(RouteOutlet::new(
        &navigator,
        &runtime.spawner().scope(),
    )));
    runtime
        .register_builder(runtime.tree().root().unwrap(), {
            let outlet = Rc::clone(&outlet);
            move || Stack::new([outlet.borrow().widget(), controller.overlay()]).into()
        })
        .unwrap();
    let constraints = Constraints::tight(Size::new(800., 600.));
    let now = Instant::now();
    runtime.run_frame_at(constraints, now).unwrap();
    RouteOutlet::attach(&outlet, &mut runtime).unwrap();
    let frame = |runtime: &mut Runtime, ms| {
        RouteOutlet::present_frame_at(
            &outlet,
            runtime,
            constraints,
            now + Duration::from_millis(ms),
        )
        .unwrap();
    };
    let mounted =
        |runtime: &Runtime, name: &str| runtime.tree().element_with_key(&Key::from(name)).is_some();
    frame(&mut runtime, 0);
    assert!(mounted(&runtime, "home-endpoint"));
    assert!(!mounted(&runtime, "soon-popped"));
    let pushed = PageRouteBuilder::new("/details", hero_page("soon-popped")).build();
    let animation = pushed.transition.animation().unwrap();
    navigator.push(pushed);
    frame(&mut runtime, 16);
    assert_eq!(animation.value(), 0.);
    assert!(mounted(&runtime, "soon-popped"));
    navigator.pop().unwrap();
    frame(&mut runtime, 16);
    assert!(animation.is_dismissed());
    assert!(!mounted(&runtime, "first-frame-shuttle"));
    assert!(!mounted(&runtime, "soon-popped"));
    assert!(mounted(&runtime, "home-endpoint"));
}
