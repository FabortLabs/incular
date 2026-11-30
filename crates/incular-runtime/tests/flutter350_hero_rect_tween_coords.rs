use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_config::{Constraints, EdgeInsets};
use incular_core::{Lerp, Offset, Rect, Size, time::Instant};
use incular_navigation::{HeroController, HeroControllerScope, Navigator, PageRouteBuilder, Route};
use incular_runtime::{RouteOutlet, Runtime};
use incular_widgets::{
    Curve, Hero, HeroRectTween, Padding, Positioned, SizedBox, Stack, Widget, internal::Key,
};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};

fn custom_path(from: Rect, to: Rect, progress: f32) -> Rect {
    Rect::from_origin_size(
        Offset::new(
            from.origin.x + (to.origin.x - from.origin.x) * progress * progress,
            from.origin.y
                + (to.origin.y - from.origin.y) * progress
                + 64. * progress * (1. - progress),
        ),
        from.size.lerp(&to.size, progress),
    )
}

fn verify_coordinates(custom: bool) {
    let left_padding = if custom { 0. } else { 10. };
    let home = Rect::from_origin_size(Offset::new(left_padding, 0.), Size::new(100., 100.));
    let detail = Rect::from_origin_size(
        Offset::new(350. + left_padding / 2., 200.),
        Size::new(100., 200.),
    );
    let endpoint = |world: Rect| {
        let hero = Hero::new(
            "rect",
            SizedBox::new()
                .width(world.size.width)
                .height(world.size.height),
        )
        .curve(Curve::Linear)
        .reverse_curve(Some(Curve::Linear))
        .create_rect_tween(move |from, to| {
            if custom {
                HeroRectTween::custom(from, to, custom_path)
            } else {
                HeroRectTween::linear(from, to)
            }
        })
        .flight_shuttle_builder(|_, _| Widget::from(SizedBox::expand()).with_key("rect shuttle"));
        Stack::new([Widget::from(
            Positioned::new(hero)
                .left(world.origin.x - left_padding)
                .top(world.origin.y),
        )])
    };

    let nav = Navigator::new();
    nav.push(Route::new("home", endpoint(home)));
    let controller = HeroController::new();
    let mut runtime = Runtime::new(Stack::new(Vec::<Widget>::new()).into()).unwrap();
    let outlet = Rc::new(RefCell::new(RouteOutlet::new(
        &nav,
        &runtime.spawner().scope(),
    )));
    let scene = Padding::new(
        EdgeInsets {
            left: left_padding,
            ..EdgeInsets::ZERO
        },
        HeroControllerScope::new(controller, outlet.borrow().widget()),
    );
    runtime
        .schedule_update(
            runtime.tree().root().unwrap(),
            Stack::new([Widget::from(scene)]).into(),
        )
        .unwrap();
    let clock = Instant::now();
    let constraints = Constraints::tight(VIEW);
    runtime.run_frame_at(constraints, clock).unwrap();
    RouteOutlet::attach(&outlet, &mut runtime).unwrap();
    let frame = |runtime: &mut Runtime, millis| {
        RouteOutlet::present_frame_at(
            &outlet,
            runtime,
            constraints,
            clock + Duration::from_millis(millis),
        )
        .unwrap();
        runtime.tree().verify_invariants().unwrap();
    };
    frame(&mut runtime, 0);
    nav.push(PageRouteBuilder::new("detail", endpoint(detail)).build());

    let key = Key::from("rect shuttle");
    let observed = |runtime: &Runtime| {
        let tree = runtime.tree();
        let element = tree
            .element_with_key(&key)
            .expect("shuttle is actively mounted");
        let (transform, size) = tree.element_geometry(element).unwrap();
        Rect::from_origin_size(transform.transform_point(Offset::ZERO), size)
    };
    for (pop, starts) in [(false, 10), (true, 350)] {
        let (from, to) = if pop {
            nav.pop().unwrap();
            (detail, home)
        } else {
            (home, detail)
        };
        frame(&mut runtime, starts);
        frame(&mut runtime, starts);
        assert_eq!(observed(&runtime), from);

        for (ms, progress) in [(75, 0.25), (150, 0.5), (225, 0.75)] {
            frame(&mut runtime, starts + ms);
            let actual = observed(&runtime);
            let expected = if custom {
                custom_path(from, to, progress)
            } else {
                from.lerp(&to, progress)
            };
            for (actual, expected) in [
                (actual.origin.x, expected.origin.x),
                (actual.origin.y, expected.origin.y),
                (actual.size.width, expected.size.width),
                (actual.size.height, expected.size.height),
            ] {
                assert!(
                    (actual - expected).abs() < 0.001,
                    "geometry {actual} did not match {expected}"
                );
            }
        }
        frame(&mut runtime, starts + 320);
        assert!(runtime.tree().element_with_key(&key).is_none());
    }
}

/// heroes_test.dart:1759 (with a design-system-free custom curve).
#[test]
fn the_hero_callback_drives_all_four_rectangle_coordinates_on_push_and_pop() {
    verify_coordinates(true);
}

/// heroes_test.dart:1881
#[test]
fn a_left_padded_navigator_offsets_the_rect_tween_once_on_push_and_pop() {
    verify_coordinates(false);
}
