use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use incular_animation::{Curve, CurvedAnimation, DoubleAnimation, LinearTween};
use incular_config::{Constraints, TextDirection};
use incular_core::{Color, InputEvent, Offset, PointerPhase, Size, time::Instant};
use incular_navigation::{Navigator, PageRouteBuilder, Route};
use incular_rendering::PaintCommand;
use incular_runtime::{RouteOutlet, Runtime};
use incular_widgets::{
    Center, ColoredBox, Directionality, GestureDetector, HitTestBehavior, Offstage, SizedBox,
    SlideTransition, Stack, Text, Widget,
};

const VIEW: Size = Size {
    width: 320.,
    height: 240.,
};

fn marker_color(label: &str) -> Color {
    Color::rgba(250, label.as_bytes()[0], 173, 255)
}

fn page(
    name: &'static str,
    label: &'static str,
    builds: Rc<Cell<u32>>,
    on_tap: impl Fn() + 'static,
) -> Route {
    let target = Widget::from(Center::new(
        GestureDetector::new(SizedBox::square(60.).child(ColoredBox::new(
            marker_color(label),
            Center::new(Text::new(label)),
        )))
        .behavior(HitTestBehavior::Opaque)
        .on_tap(on_tap),
    ));
    let stateful = Widget::stateful_builder(Rc::new(Cell::new(0)), move |_| {
        builds.set(builds.get() + 1);
        target.clone()
    })
    .with_key(label);
    PageRouteBuilder::new(name, Directionality::new(TextDirection::Ltr, stateful))
        .transitions_builder(|animation, _, child| {
            let curved =
                DoubleAnimation::from(CurvedAnimation::new(animation.clone(), Curve::EaseOut));
            let slide = SlideTransition::from_animation(
                curved.drive(LinearTween {
                    begin: Offset::new(1., 0.),
                    end: Offset::ZERO,
                }),
                child,
            );
            Offstage::new(slide)
                .offstage(animation.value() == 0.)
                .into()
        })
        .build()
}

fn tap(runtime: &mut Runtime) {
    for phase in [PointerPhase::Down, PointerPhase::Up] {
        let _ = runtime.handle_input(InputEvent::Pointer {
            phase,
            position: Offset::new(160., 120.),
        });
    }
}

fn visible(runtime: &mut Runtime) -> [bool; 2] {
    let painted = runtime.tree_mut().paint();
    ["X", "Y"].map(|label| {
        painted.expanded().commands().iter().any(|command| {
            matches!(command, PaintCommand::Rect { color, .. } if *color == marker_color(label))
        })
    })
}

/// navigator_test.dart:148
#[test]
fn stateful_pages_are_visible_and_retained_at_the_exact_push_and_pop_frames() {
    let navigator = Navigator::new();
    let x_builds = Rc::new(Cell::new(0));
    let y_builds = Rc::new(Cell::new(0));
    let home = page("/", "X", x_builds.clone(), {
        let navigator = navigator.clone();
        let y_builds = y_builds.clone();
        move || {
            let back = navigator.clone();
            navigator.push(page("/second", "Y", y_builds.clone(), move || {
                back.pop().unwrap();
            }));
        }
    });
    let home_route = navigator.push(home);
    let now = Instant::now();
    let constraints = Constraints::tight(VIEW);
    let mut runtime = Runtime::new(Stack::new(Vec::<Widget>::new()).into()).unwrap();
    let outlet = Rc::new(RefCell::new(RouteOutlet::new(
        &navigator,
        &runtime.spawner().scope(),
    )));
    runtime
        .register_builder(runtime.tree().root().unwrap(), {
            let outlet = outlet.clone();
            move || Stack::new([outlet.borrow().widget()]).into()
        })
        .unwrap();
    runtime.run_frame_at(constraints, now).unwrap();
    RouteOutlet::attach(&outlet, &mut runtime).unwrap();
    let draw = |runtime: &mut Runtime, elapsed| {
        RouteOutlet::present_frame_at(
            &outlet,
            runtime,
            constraints,
            now + Duration::from_millis(elapsed),
        )
        .unwrap();
    };
    let [x, y] = ["X", "Y"].map(Into::into);
    draw(&mut runtime, 1);
    let home_element = runtime.tree().element_with_key(&x).unwrap();
    assert_eq!(visible(&mut runtime), [true, false]);
    assert!(runtime.tree().element_with_key(&y).is_none());

    tap(&mut runtime);
    assert_eq!(navigator.current().unwrap().name, "/second");
    draw(&mut runtime, 2);
    let second_element = runtime
        .tree()
        .element_with_key(&y)
        .expect("first frame mounts Y offstage");
    assert_eq!(visible(&mut runtime), [true, false]);
    for elapsed in [12, 22, 32] {
        draw(&mut runtime, elapsed);
        assert_eq!(visible(&mut runtime), [true, true], "push at {elapsed} ms");
        assert_eq!(runtime.tree().element_with_key(&y), Some(second_element));
    }

    draw(&mut runtime, 1032);
    assert_eq!(visible(&mut runtime), [false, true]);
    assert_eq!(runtime.tree().element_with_key(&x), Some(home_element));

    tap(&mut runtime);
    assert_eq!(navigator.current().unwrap().id, home_route);
    assert_eq!(
        visible(&mut runtime),
        [false, true],
        "before the next build"
    );
    draw(&mut runtime, 1033);
    draw(&mut runtime, 1033);
    assert_eq!(visible(&mut runtime), [true, true]);
    draw(&mut runtime, 1043);
    assert_eq!(visible(&mut runtime), [true, true]);
    assert_eq!(runtime.tree().element_with_key(&y), Some(second_element));

    draw(&mut runtime, 2043);
    assert_eq!(visible(&mut runtime), [true, false]);
    assert_eq!(runtime.tree().element_with_key(&x), Some(home_element));
    assert!(runtime.tree().element_with_key(&y).is_none());
    assert_eq!([x_builds.get(), y_builds.get()], [1, 1]);
}
