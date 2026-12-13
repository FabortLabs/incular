use std::{cell::Cell, rc::Rc, time::Duration};

use incular_animation::{AnimationController, AnimationStatus};
use incular_config::Constraints;
use incular_core::{Offset, Rect, Size, time::Instant};
use incular_runtime::Runtime;
use incular_widgets::{
    Center, Directionality, PositionedTransition, RelativeRect, RelativeRectTween, SizedBox, Stack,
    TextDirection, Widget,
};

fn area(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::from_origin_size(Offset::new(x, y), Size::new(width, height))
}

/// Flutter positioned_test.dart:43.
#[test]
fn positioned_parent_data_tracks_the_full_clock_and_the_run_can_stop_successfully() {
    let controller = AnimationController::new(Duration::from_secs(10)).with_vsync();
    let container = area(0., 10., 100., 100.);
    let tween = RelativeRectTween::new(
        RelativeRect::from_rect(area(10., 20., 10., 10.), container),
        RelativeRect::from_rect(area(80., 90., 10., 10.), container),
    );
    let child = Widget::from(SizedBox::expand()).with_key("animated-placement");
    let root = Directionality::new(
        TextDirection::Ltr,
        Center::new(
            SizedBox::square(100.).child(Stack::new([PositionedTransition::new(
                tween.animate(controller.clone()),
                child,
            )])),
        ),
    );
    let mut runtime = Runtime::new(root.into()).unwrap();
    let base = Instant::now();
    let draw = |runtime: &mut Runtime, ms| {
        runtime
            .run_frame_at(
                Constraints::tight(Size::new(800., 600.)),
                base + Duration::from_millis(ms),
            )
            .unwrap();
    };
    draw(&mut runtime, 0);
    let id = runtime
        .tree()
        .element_with_key(&"animated-placement".into())
        .unwrap();
    let metrics = |runtime: &Runtime| {
        let tree = runtime.tree();
        assert_eq!(
            tree.element_with_key(&"animated-placement".into()),
            Some(id)
        );
        (
            tree.element_layout_size(id).unwrap(),
            tree.stack_parent_data(id).unwrap().offset,
        )
    };
    let mut actual = vec![metrics(&runtime)];

    let completion = Rc::new(Cell::new(0));
    let future = controller.forward_on_next_tick();
    future.when_complete({
        let completion = completion.clone();
        move || completion.set(completion.get() + 1)
    });
    assert!(future.is_pending());
    for ms in [16, 1016, 2016, 5016, 10016] {
        draw(&mut runtime, ms);
        assert!(future.is_pending(), "the exact end frame is still active");
        assert_eq!(completion.get(), 0);
        actual.push(metrics(&runtime));
    }
    assert_eq!(
        actual,
        [10., 10., 17., 24., 45., 80.]
            .map(|position| { (Size::new(10., 10.), Offset::new(position, position)) }),
    );
    assert_eq!(controller.status(), AnimationStatus::Forward);
    controller.stop_with_canceled(false);
    draw(&mut runtime, 10032);
    assert!(future.is_complete());
    assert_eq!(completion.get(), 1);
    assert!(!controller.is_active());
    assert_eq!(controller.status(), AnimationStatus::Forward);
    assert_eq!(metrics(&runtime).1, Offset::new(80., 80.));
}
