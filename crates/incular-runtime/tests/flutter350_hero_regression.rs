//! Native regression for the matched shuttle in the Flutter 3.50 Hero
//! push/pop frame scenarios. The outgoing route must fly back while it fades.

use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_config::Constraints;
use incular_core::{Color, Size, time::Instant};
use incular_navigation::{HeroController, Navigator, PageRouteBuilder, Route, RouteTransition};
use incular_rendering::{Brush, DisplayList, PaintCommand};
use incular_runtime::{RouteOutlet, Runtime};
use incular_widgets::{
    ColoredBox, Hero, HeroRectTween, HeroTag, Positioned, SizedBox, Stack, Widget, internal::Key,
};

const BLUE: Color = Color::rgba(0x21, 0x96, 0xF3, 0xFF);
const ORANGE: Color = Color::rgba(0xFF, 0x57, 0x22, 0xFF);
const SHUTTLE: Color = Color::rgba(0, 0x80, 0, 0xFF);
const FRAME_MS: u64 = 16;

fn shuttle_key() -> Key {
    "flutter350-hero-shuttle".into()
}

fn hero_page(x: f32, y: f32, width: f32, height: f32, color: Color) -> Widget {
    let endpoint = SizedBox::new()
        .width(width)
        .height(height)
        .child(ColoredBox::new(color, SizedBox::shrink()));
    let hero = Hero::new("photo", endpoint).flight_shuttle_builder(|_, _| {
        Widget::from(ColoredBox::new(SHUTTLE, SizedBox::shrink())).with_key(shuttle_key())
    });
    Stack::new([Widget::from(Positioned::new(hero).left(x).top(y))]).into()
}

fn paints_shuttle(list: &DisplayList) -> bool {
    list.expanded()
        .commands()
        .iter()
        .any(|command| match command {
            PaintCommand::Rect { color, .. } => *color == SHUTTLE,
            PaintCommand::RRect {
                brush: Brush::Solid(color),
                ..
            } => *color == SHUTTLE,
            _ => false,
        })
}

#[test]
fn flutter_350_hero_paints_a_return_shuttle_during_route_pop() {
    let navigator = Navigator::new();
    let controller = HeroController::with_create_rect_tween(HeroRectTween::linear);
    controller.attach(&navigator);
    navigator.push(Route::new("/home", hero_page(10., 20., 40., 40., BLUE)));

    let mut runtime = Runtime::new(Stack::new(Vec::<Widget>::new()).into()).unwrap();
    let outlet = Rc::new(RefCell::new(RouteOutlet::new(
        &navigator,
        &runtime.spawner().scope(),
    )));
    let root = runtime.tree().root().unwrap();
    runtime
        .register_builder(root, {
            let outlet = Rc::clone(&outlet);
            move || Stack::new([outlet.borrow().widget(), controller.overlay()]).into()
        })
        .unwrap();
    let constraints = Constraints::tight(Size::new(800., 600.));
    let start = Instant::now();
    runtime.run_frame_at(constraints, start).unwrap();
    RouteOutlet::attach(&outlet, &mut runtime).unwrap();
    let present = |runtime: &mut Runtime, frame| {
        let time = start + Duration::from_millis(frame * FRAME_MS);
        RouteOutlet::present_frame_at(&outlet, runtime, constraints, time)
            .unwrap()
            .0
    };

    for frame in 0..3 {
        present(&mut runtime, frame);
    }
    let transition = RouteTransition::fade_in(
        Duration::from_millis(300),
        start + Duration::from_millis(3 * FRAME_MS),
    );
    let animation = transition.animation().unwrap();
    navigator.push(
        Route::new("/details", hero_page(100., 150., 80., 60., ORANGE)).transition(transition),
    );
    for frame in 3..10 {
        present(&mut runtime, frame);
    }
    let push = present(&mut runtime, 10);
    assert!(runtime.tree().element_with_key(&shuttle_key()).is_some());
    assert!(paints_shuttle(&push), "push must paint the same shuttle");
    for frame in 11..25 {
        present(&mut runtime, frame);
    }
    assert!(animation.is_completed());
    assert!(runtime.tree().element_with_key(&shuttle_key()).is_none());

    let popped = navigator.pop().expect("details pop succeeds");
    for frame in 25..32 {
        present(&mut runtime, frame);
    }
    let previous_value = animation.value();
    let pop = present(&mut runtime, 32);
    assert!(
        (0.0..previous_value).contains(&animation.value()) && animation.value() > 0.,
        "the outgoing route must still be reversing: {previous_value} to {}",
        animation.value()
    );
    let present = runtime.tree().element_with_key(&shuttle_key()).is_some();
    let painted = paints_shuttle(&pop);
    let tag = HeroTag::from("photo");
    assert!(
        present && painted,
        "return shuttle must be mounted and painted (mounted={present}, painted={painted}, from={:?}, to={:?})",
        popped.heroes().location(&tag),
        navigator.current().unwrap().heroes().location(&tag),
    );
}

/// Checks the quarter-step geometry of the actual painted shuttle. The
/// Flutter default curve tests use centered squares sized 100 and 200.
fn assert_curve_flight(
    pop: bool,
    outlet_starts_animation: bool,
    curve: incular_widgets::Curve,
    reverse_curve: Option<incular_widgets::Curve>,
    expected: impl Fn(f32) -> f32,
) {
    use incular_core::Offset;
    use incular_widgets::Center;

    let page = |size, curve, reverse_curve, endpoint: Key| {
        let child: Widget = SizedBox::new()
            .width(size)
            .height(size)
            .child(ColoredBox::new(BLUE, SizedBox::shrink()))
            .into();
        Center::new(
            Hero::new("curve", child.with_key(endpoint))
                .curve(curve)
                .reverse_curve(reverse_curve)
                .create_rect_tween(HeroRectTween::linear)
                .flight_shuttle_builder(|_, _| {
                    Widget::from(ColoredBox::new(SHUTTLE, SizedBox::shrink()))
                        .with_key(shuttle_key())
                }),
        )
    };

    let navigator = Navigator::new();
    let controller = HeroController::new();
    controller.attach(&navigator);
    let home_key: Key = "curve-home-endpoint".into();
    let details_key: Key = "curve-details-endpoint".into();
    let details_size = if pop { 200. } else { 150. };
    navigator.push(Route::new(
        "/home",
        page(100., incular_widgets::Curve::Linear, None, home_key.clone()),
    ));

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
    let at = |ms| now + Duration::from_millis(ms);
    runtime.run_frame_at(constraints, at(0)).unwrap();
    RouteOutlet::attach(&outlet, &mut runtime).unwrap();
    let present = |runtime: &mut Runtime, ms| {
        RouteOutlet::present_frame_at(&outlet, runtime, constraints, at(ms))
            .unwrap()
            .0
    };
    present(&mut runtime, 0);
    let geometry = |runtime: &Runtime, key: &Key| {
        let tree = runtime.tree();
        tree.element_geometry(tree.element_with_key(key).unwrap())
            .unwrap()
    };
    assert_eq!(geometry(&runtime, &home_key).1, Size::new(100., 100.));

    let details = page(details_size, curve, reverse_curve, details_key.clone());
    let details = if outlet_starts_animation {
        let route = PageRouteBuilder::new("/details", details).build();
        assert!(route.transition.animation().unwrap().is_dismissed());
        route
    } else {
        Route::new("/details", details)
            .transition(RouteTransition::fade_in(Duration::from_millis(300), at(16)))
    };
    navigator.push(details);
    present(&mut runtime, 16);
    assert_eq!(
        geometry(&runtime, &details_key).1,
        Size::new(details_size, details_size)
    );
    let flight_start = if pop {
        present(&mut runtime, 32);
        present(&mut runtime, 317);
        assert!(
            runtime.tree().element_with_key(&shuttle_key()).is_none(),
            "the settled push must not leave an overlay shuttle",
        );
        assert_eq!(
            geometry(&runtime, &details_key).1,
            Size::new(details_size, details_size)
        );
        assert!(navigator.pop().is_some());
        present(&mut runtime, 332);
        332
    } else {
        16
    };

    for (time, quarter) in [(75, 0.25), (150, 0.50), (225, 0.75)] {
        let list = present(&mut runtime, flight_start + time);
        assert!(paints_shuttle(&list), "missing shuttle at {quarter}");
        let (transform, size) = geometry(&runtime, &shuttle_key());
        let span = details_size - 100.;
        let target = if pop {
            details_size - span * expected(quarter)
        } else {
            100. + span * expected(quarter)
        };
        assert!(
            (size.width - target).abs() < 0.001,
            "{quarter}: {size:?} != {target}"
        );
        assert!(
            (size.height - target).abs() < 0.001,
            "{quarter}: {size:?} != {target}"
        );
        let origin = transform.transform_point(Offset::ZERO);
        assert!((origin.x - (800. - target) * 0.5).abs() < 0.001);
        assert!((origin.y - (600. - target) * 0.5).abs() < 0.001);
    }
    let (end, key) = if pop {
        (100., &home_key)
    } else {
        (details_size, &details_key)
    };
    // Flutter's interpolation simulation reaches the exact end value on
    // this frame; it becomes completed only after the duration.
    present(&mut runtime, flight_start + 300);
    let final_key = if runtime.tree().element_with_key(&shuttle_key()).is_some() {
        &shuttle_key()
    } else {
        key
    };
    assert_eq!(geometry(&runtime, final_key).1, Size::new(end, end));
    let list = present(&mut runtime, flight_start + 301);
    assert!(
        !paints_shuttle(&list),
        "completed flight still paints its shuttle"
    );
    assert!(runtime.tree().element_with_key(&shuttle_key()).is_none());
    assert_eq!(geometry(&runtime, key).1, Size::new(end, end));
}

#[test]
fn flutter_350_hero_push_uses_the_destination_curve() {
    use incular_widgets::Curve;
    assert_curve_flight(false, false, Curve::FastOutSlowIn, None, |t| {
        Curve::FastOutSlowIn.apply(t)
    });
    assert_curve_flight(false, false, Curve::Linear, None, |t| t);
}

#[test]
fn flutter_350_hero_pop_uses_flipped_default_or_explicit_reverse_curve() {
    use incular_widgets::Curve;
    assert_curve_flight(true, false, Curve::FastOutSlowIn, None, |t| {
        Curve::FastOutSlowIn.apply(t)
    });
    assert_curve_flight(true, false, Curve::EaseIn, None, |t| Curve::EaseIn.apply(t));
    assert_curve_flight(true, false, Curve::EaseIn, Some(Curve::EaseOut), |t| {
        1. - Curve::EaseOut.apply(1. - t)
    });
}

#[test]
fn a_page_route_builder_starts_and_reverses_a_hero_flight() {
    use incular_widgets::Curve;
    for pop in [false, true] {
        assert_curve_flight(pop, true, Curve::Linear, None, |t| t);
    }
}

#[test]
fn an_inherited_controller_automatically_paints_its_shuttle_in_the_navigator_overlay() {
    use incular_navigation::HeroControllerScope;

    let navigator = Navigator::new();
    let controller = HeroController::with_create_rect_tween(HeroRectTween::linear);
    navigator.push(Route::new("/home", hero_page(10., 20., 40., 40., BLUE)));
    let mut runtime = Runtime::new(Stack::new(Vec::<Widget>::new()).into()).unwrap();
    let outlet = Rc::new(RefCell::new(RouteOutlet::new(
        &navigator,
        &runtime.spawner().scope(),
    )));
    runtime
        .register_builder(runtime.tree().root().unwrap(), {
            let outlet = outlet.clone();
            let controller = controller.clone();
            move || {
                Stack::new([Widget::from(HeroControllerScope::new(
                    controller.clone(),
                    outlet.borrow().widget(),
                ))])
                .into()
            }
        })
        .unwrap();
    let constraints = Constraints::tight(Size::new(800., 600.));
    let start = Instant::now();
    runtime.run_frame_at(constraints, start).unwrap();
    RouteOutlet::attach(&outlet, &mut runtime).unwrap();
    let present = |runtime: &mut Runtime, frame| {
        RouteOutlet::present_frame_at(
            &outlet,
            runtime,
            constraints,
            start + Duration::from_millis(frame * FRAME_MS),
        )
        .unwrap()
        .0
    };
    for frame in 0..3 {
        present(&mut runtime, frame);
    }
    assert_eq!(
        controller.navigator().unwrap().current().unwrap().name,
        "/home"
    );

    navigator
        .push(PageRouteBuilder::new("/details", hero_page(100., 150., 80., 60., ORANGE)).build());
    for frame in 3..10 {
        present(&mut runtime, frame);
    }
    let push = present(&mut runtime, 10);
    assert!(
        paints_shuttle(&push),
        "no extra user-supplied flight overlay is required"
    );
    assert!(runtime.tree().element_with_key(&shuttle_key()).is_some());
    for frame in 11..25 {
        present(&mut runtime, frame);
    }
    assert!(runtime.tree().element_with_key(&shuttle_key()).is_none());
    assert!(!paints_shuttle(&present(&mut runtime, 25)));
}

/// heroes_test.dart:505
#[test]
fn moving_to_a_new_controller_does_not_remove_the_already_flying_shuttle() {
    use incular_navigation::HeroControllerScope;

    let nav = Navigator::new();
    let original = HeroController::new();
    let replacement = HeroController::new();
    nav.push(Route::new("/home", hero_page(10., 20., 40., 40., BLUE)));
    let mut runtime = Runtime::new(Stack::new(Vec::<Widget>::new()).into()).unwrap();
    let outlet = Rc::new(RefCell::new(RouteOutlet::new(
        &nav,
        &runtime.spawner().scope(),
    )));
    let root = runtime.tree().root().unwrap();
    let scoped = |controller: &HeroController| {
        Stack::new([Widget::from(HeroControllerScope::new(
            controller.clone(),
            outlet.borrow().widget(),
        ))])
        .into()
    };
    let constraints = Constraints::tight(Size::new(800., 600.));
    let clock = Instant::now();
    let at = |ms| clock + Duration::from_millis(ms);
    runtime.schedule_update(root, scoped(&original)).unwrap();
    runtime.run_frame_at(constraints, at(0)).unwrap();
    RouteOutlet::attach(&outlet, &mut runtime).unwrap();
    let draw = |runtime: &mut Runtime, ms| {
        let list = RouteOutlet::present_frame_at(&outlet, runtime, constraints, at(ms))
            .unwrap()
            .0;
        runtime.tree().verify_invariants().unwrap();
        list
    };
    draw(&mut runtime, 0);

    nav.push(PageRouteBuilder::new("/details", hero_page(100., 150., 80., 60., ORANGE)).build());
    assert!(runtime.tree().element_with_key(&shuttle_key()).is_none());
    draw(&mut runtime, 1);
    assert!(paints_shuttle(&draw(&mut runtime, 31)));
    let flying = runtime.tree().element_with_key(&shuttle_key()).unwrap();

    runtime.schedule_update(root, scoped(&replacement)).unwrap();
    let swapped = draw(&mut runtime, 32);
    assert!(original.navigator().is_none());
    assert!(replacement.navigator().is_some());
    assert_eq!(
        runtime.tree().element_with_key(&shuttle_key()),
        Some(flying),
        "replacing a controller must not recreate an existing flight"
    );
    assert!(paints_shuttle(&swapped));
    assert!(paints_shuttle(&draw(&mut runtime, 110)));
    assert!(!paints_shuttle(&draw(&mut runtime, 330)));
    assert!(runtime.tree().element_with_key(&shuttle_key()).is_none());

    assert!(nav.pop().is_some());
    draw(&mut runtime, 350);
    assert!(paints_shuttle(&draw(&mut runtime, 380)));
    assert!(!paints_shuttle(&draw(&mut runtime, 680)));
}

/// heroes_test.dart:2641, :2738, :2753 and :2772
#[cfg(debug_assertions)]
#[test]
fn a_hero_is_not_allowed_below_another_hero_even_across_deferred_builders() {
    use incular_runtime::Runtime;
    use incular_widgets::{Builder, LayoutBuilder, internal::TreeError};

    let inner = || Widget::from(Hero::new("inner", SizedBox::square(40.)));
    // The third and fourth variants are built after their parent receives a
    // context and constraints respectively, rather than being static children.
    let descendants = [
        inner(),
        Widget::from(Stack::new([inner()])),
        Widget::from(Builder::new(move |_| inner())),
        Widget::from(LayoutBuilder::new(move |_, _| inner())),
    ];
    let constraints = Constraints::tight(Size::new(400., 300.));
    for child in descendants {
        let result = Runtime::new(Hero::new("outer", child).into())
            .and_then(|mut runtime| runtime.run_frame(constraints).map(|_| ()));
        match result.map_err(TreeError::into_cause) {
            Err(TreeError::InvalidWidgetConfiguration { widget, reason }) => {
                assert_eq!(widget, "Hero");
                assert_eq!(
                    reason,
                    "A Hero widget cannot be the descendant of another Hero widget."
                );
            }
            other => panic!("nested Hero must fail at mounted layout: {other:?}"),
        }
    }

    let root = Stack::new([
        Widget::from(Hero::new("first", SizedBox::square(20.))),
        Widget::from(Hero::new("second", SizedBox::square(30.))),
    ]);
    let mut runtime = Runtime::new(root.into()).unwrap();
    runtime.run_frame(constraints).unwrap();
    runtime.tree().verify_invariants().unwrap();
}

/// heroes_test.dart:1005
#[cfg(debug_assertions)]
#[test]
fn duplicate_enabled_tags_are_reported_during_flight_collection() {
    use incular_core::{DiagnosticLevel, FlutterError};
    use incular_widgets::HeroMode;

    let source = |disable_second: bool| {
        let first = Hero::new("a", SizedBox::square(40.));
        let second = Hero::new("a", SizedBox::square(50.));
        let second = if disable_second {
            HeroMode::new(false, second).into()
        } else {
            second.into()
        };
        Stack::new([Widget::from(first), second])
    };
    for (duplicate_in_target, disabled) in [(false, false), (true, false), (false, true)] {
        let nav = Navigator::new();
        let controller = HeroController::new();
        controller.attach(&nav);
        let initial = if duplicate_in_target {
            Widget::from(Hero::new("a", SizedBox::expand()))
        } else {
            source(disabled).into()
        };
        nav.push(Route::new("initial", initial));
        let mut runtime = Runtime::new(Stack::new(Vec::<Widget>::new()).into()).unwrap();
        let outlet = Rc::new(RefCell::new(RouteOutlet::new(
            &nav,
            &runtime.spawner().scope(),
        )));
        let constraints = Constraints::tight(Size::new(400., 300.));
        let clock = Instant::now();
        runtime
            .schedule_update(
                runtime.tree().root().unwrap(),
                Stack::new([outlet.borrow().widget(), controller.overlay()]).into(),
            )
            .unwrap();
        let errors = Rc::new(RefCell::new(Vec::new()));
        FlutterError::with_error_handler(
            {
                let errors = errors.clone();
                move |details| {
                    errors
                        .borrow_mut()
                        .push(details.flutter_error().unwrap().clone())
                }
            },
            || {
                runtime.run_frame_at(constraints, clock).unwrap();
                RouteOutlet::attach(&outlet, &mut runtime).unwrap();
                RouteOutlet::present_frame_at(&outlet, &mut runtime, constraints, clock).unwrap();
                assert!(
                    errors.borrow().is_empty(),
                    "having two tags does not by itself start a flight"
                );
                let destination = if duplicate_in_target {
                    Widget::from(source(false))
                } else {
                    Widget::from(SizedBox::expand())
                };
                nav.push(PageRouteBuilder::new("destination", destination).build());
                RouteOutlet::present_frame_at(
                    &outlet,
                    &mut runtime,
                    constraints,
                    clock + Duration::from_millis(1),
                )
                .unwrap();
                RouteOutlet::present_frame_at(
                    &outlet,
                    &mut runtime,
                    constraints,
                    clock + Duration::from_millis(17),
                )
                .unwrap();
                runtime.tree().verify_invariants().unwrap();
            },
        );
        if disabled {
            assert!(errors.borrow().is_empty(), "HeroMode excludes its subtree");
            continue;
        }
        let [error]: [FlutterError; 1] = errors.take().try_into().unwrap();
        let [summary, detail, offending] = error.diagnostics() else {
            panic!("expected three pieces in {error:?}");
        };
        assert_eq!(summary.level(), DiagnosticLevel::Summary);
        assert_eq!(
            summary.as_str(),
            "There are multiple heroes that share the same tag within a subtree."
        );
        assert!(
            detail
                .as_str()
                .ends_with("In this case, multiple heroes had the following tag: a")
        );
        let offending = offending.to_diagnostics_node();
        assert_eq!(
            offending.node_type(),
            "DiagnosticsProperty<StatefulElement>"
        );
        assert_eq!(
            offending.to_string_deep(DiagnosticLevel::Info),
            "# Here is the subtree for one of the offending heroes: Hero\n"
        );
        assert!(
            error
                .to_string_deep()
                .contains("├# Here is the subtree for one of the offending heroes: Hero")
        );
    }
}

/// heroes_test.dart:782, :3483, and :3497 exercise these five mounted
/// configurations at each quarter. These numbers come from the pinned
/// Flutter curve implementation, not Incular's Curve::apply.
#[test]
fn all_five_pinned_curves_drive_exact_push_explicit_pop_and_default_pop_sizes() {
    use incular_widgets::Curve;

    let cases: [(Curve, [f32; 3]); 5] = [
        (Curve::Linear, [0.25, 0.5, 0.75]),
        (Curve::Ease, [0.409_494_73, 0.801_992_24, 0.960_549_5]),
        (
            Curve::LinearToEaseOut,
            [0.623_721_84, 0.919_804_2, 0.982_636_45],
        ),
        (
            Curve::EaseInOutCubicEmphasized,
            [0.771_492_7, 0.950_837_3, 0.991_445_3],
        ),
        (
            Curve::FastOutSlowIn,
            [0.236_986_04, 0.775_580_47, 0.959_560_3],
        ),
    ];

    for (curve, samples) in cases {
        let pinned = |time: f32| samples[(time * 4.) as usize - 1];
        assert_curve_flight(false, true, curve.clone(), None, pinned);
        assert_curve_flight(
            true,
            true,
            Curve::Linear,
            Some(curve.clone().flipped()),
            pinned,
        );
        assert_curve_flight(true, true, curve, None, pinned);
    }
}
