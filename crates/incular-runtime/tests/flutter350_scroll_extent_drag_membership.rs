//! A mounted contact's gesture membership across changing scroll extents.

use std::time::Duration;

use incular_config::Constraints;
use incular_core::{
    DragStartBehavior, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase, Size,
    time::Instant,
};
use incular_runtime::Runtime;
use incular_widgets::{
    ListView, RawPointerEvent, ScrollController, ScrollPhysics, SizedBox, Widget,
};

fn exercise(always: bool) {
    let controller = ScrollController::new();
    let physics = if always {
        ScrollPhysics::CLAMPING.always_scrollable()
    } else {
        ScrollPhysics::CLAMPING
    };
    let build = |count| {
        Widget::from(
            ListView::builder(count, |_| SizedBox::expand())
                .item_extent(40.)
                .controller(controller.clone())
                .physics(physics.clone())
                .drag_start_behavior(DragStartBehavior::Down),
        )
    };
    let clock = Instant::now();
    let frame = |runtime: &mut Runtime, ms| {
        runtime
            .run_frame_at(
                Constraints::tight(Size::new(200., 100.)),
                clock + Duration::from_millis(ms),
            )
            .unwrap();
    };
    let input = |runtime: &mut Runtime, id, phase, y, ms| {
        runtime.handle_raw_pointer_event(RawPointerEvent::new(
            id,
            0,
            PointerDeviceKind::Touch,
            if phase == PointerPhase::Up {
                0
            } else {
                PRIMARY_POINTER_BUTTON
            },
            Offset::new(100., y),
            phase,
            clock + Duration::from_millis(ms),
        ));
    };
    let mut runtime = Runtime::new(build(1)).unwrap();
    let list = runtime.tree().root().unwrap();
    let resize = |runtime: &mut Runtime, count, ms| {
        runtime.schedule_update(list, build(count)).unwrap();
        frame(runtime, ms);
        assert_eq!(runtime.tree().root(), Some(list));
        assert!(
            controller.has_clients(),
            "the original controller is still hosted"
        );
    };
    frame(&mut runtime, 0);
    assert_eq!(controller.max_offset(), 0.);

    input(&mut runtime, 1, PointerPhase::Down, 80., 10);
    resize(&mut runtime, 8, 20);
    assert_eq!(controller.max_offset(), 220.);
    input(&mut runtime, 1, PointerPhase::Move, 48., 40);
    frame(&mut runtime, 41);
    assert_eq!(
        controller.offset(),
        if always { 32. } else { 0. },
        "the tap-down eligibility must not change when the list grows"
    );
    input(&mut runtime, 1, PointerPhase::Up, 48., 300);
    let _ = controller.jump_to(0.);
    frame(&mut runtime, 310);

    input(&mut runtime, 2, PointerPhase::Down, 80., 320);
    input(&mut runtime, 2, PointerPhase::Move, 48., 340);
    frame(&mut runtime, 341);
    assert_eq!(
        controller.offset(),
        32.,
        "a fresh drag reaches the long list"
    );

    if !always {
        resize(&mut runtime, 1, 350);
        assert_eq!(controller.max_offset(), 0.);
        assert_eq!(controller.offset(), 0., "the extent clamps back to zero");
        resize(&mut runtime, 8, 360);
        input(&mut runtime, 2, PointerPhase::Move, 16., 380);
        frame(&mut runtime, 381);
        assert_eq!(controller.offset(), 0., "the retired drag cannot restart");
    }
    input(&mut runtime, 2, PointerPhase::Up, 16., 470);
}

#[test]
fn a_contact_cannot_enter_or_reenter_when_content_becomes_scrollable() {
    exercise(false);
}

#[test]
fn an_explicit_always_scrollable_list_retains_its_contact_when_content_grows() {
    exercise(true);
}

#[test]
fn shrinking_the_list_does_not_cancel_a_retained_rows_pending_tap() {
    use incular_widgets::{GestureDetector, HitTestBehavior};
    use std::{cell::Cell, rc::Rc};
    let taps = Rc::new(Cell::new(0));
    let controller = ScrollController::new();
    let build = |count| {
        let taps = taps.clone();
        Widget::from(
            ListView::builder(count, move |index| {
                let taps = taps.clone();
                Widget::from(
                    GestureDetector::new(SizedBox::expand())
                        .behavior(HitTestBehavior::Opaque)
                        .on_tap(move || taps.set(taps.get() + 1)),
                )
                .with_key(index as u64)
            })
            .item_extent(40.)
            .controller(controller.clone())
            .physics(ScrollPhysics::CLAMPING),
        )
    };
    let mut runtime = Runtime::new(build(8)).unwrap();
    let root = runtime.tree().root().unwrap();
    let start = Instant::now();
    let size = Constraints::tight(Size::new(200., 100.));
    runtime.run_frame_at(size, start).unwrap();
    let row = runtime.tree().element_with_key(&0_u64.into()).unwrap();
    let press = |runtime: &mut Runtime, phase, ms, buttons| {
        runtime.handle_raw_pointer_event(RawPointerEvent::new(
            1,
            0,
            PointerDeviceKind::Touch,
            buttons,
            Offset::new(100., 20.),
            phase,
            start + Duration::from_millis(ms),
        ));
    };
    press(&mut runtime, PointerPhase::Down, 10, PRIMARY_POINTER_BUTTON);
    for (count, ms) in [(1, 20), (8, 30)] {
        runtime.schedule_update(root, build(count)).unwrap();
        runtime
            .run_frame_at(size, start + Duration::from_millis(ms))
            .unwrap();
        assert_eq!(runtime.tree().element_with_key(&0_u64.into()), Some(row));
    }
    press(&mut runtime, PointerPhase::Up, 40, 0);
    assert_eq!(taps.get(), 1);
    assert_eq!(controller.offset(), 0.);
}

fn exercise_nested_ancestor(axis: incular_config::Axis) {
    use incular_config::{Alignment, Axis, TextDirection};
    use incular_widgets::{Align, Directionality, SingleChildScrollView};

    let horizontal = axis == Axis::Horizontal;
    let outer = ScrollController::new();
    let inner = ScrollController::new();
    let build = |count| {
        let list = ListView::builder(count, |_| SizedBox::expand())
            .item_extent(40.)
            .controller(inner.clone())
            .physics(ScrollPhysics::CLAMPING)
            .drag_start_behavior(DragStartBehavior::Down);
        let wide = SizedBox::new()
            .width(if horizontal { 400. } else { 200. })
            .height(if horizontal { 120. } else { 240. })
            .child(Align::new(
                Alignment::TOP_LEFT,
                SizedBox::new().width(200.).height(120.).child(list),
            ));
        Widget::from(Directionality::new(
            TextDirection::Ltr,
            SingleChildScrollView::new(wide)
                .controller(outer.clone())
                .scroll_direction(axis)
                .physics(ScrollPhysics::CLAMPING)
                .drag_start_behavior(DragStartBehavior::Down),
        ))
    };
    let mut runtime = Runtime::new(build(8)).unwrap();
    let root = runtime.tree().root().unwrap();
    let start = Instant::now();
    let frame = |runtime: &mut Runtime, ms| {
        runtime
            .run_frame_at(
                Constraints::tight(Size::new(200., 120.)),
                start + Duration::from_millis(ms),
            )
            .unwrap();
    };
    let contact = |runtime: &mut Runtime, phase, point, ms| {
        runtime.handle_raw_pointer_event(RawPointerEvent::new(
            1,
            0,
            PointerDeviceKind::Touch,
            if phase == PointerPhase::Up {
                0
            } else {
                PRIMARY_POINTER_BUTTON
            },
            point,
            phase,
            start + Duration::from_millis(ms),
        ));
    };
    frame(&mut runtime, 0);
    assert_eq!(
        (inner.max_offset(), outer.max_offset()),
        (200., if horizontal { 200. } else { 120. })
    );
    contact(&mut runtime, PointerPhase::Down, Offset::new(100., 60.), 10);
    runtime.schedule_update(root, build(1)).unwrap();
    frame(&mut runtime, 20);
    assert_eq!(inner.max_offset(), 0.);
    let moved = if horizontal {
        contact(&mut runtime, PointerPhase::Move, Offset::new(100., 30.), 30);
        frame(&mut runtime, 31);
        assert_eq!((inner.offset(), outer.offset()), (0., 0.));
        Offset::new(68., 30.)
    } else {
        Offset::new(100., 28.)
    };
    contact(&mut runtime, PointerPhase::Move, moved, 50);
    frame(&mut runtime, 51);
    assert_eq!((inner.offset(), outer.offset()), (0., 32.));
    contact(&mut runtime, PointerPhase::Up, moved, 300);
}

#[test]
fn a_pending_perpendicular_ancestor_keeps_its_route_when_the_inner_range_disappears() {
    exercise_nested_ancestor(incular_config::Axis::Horizontal);
}

#[test]
fn a_pending_same_axis_ancestor_keeps_its_route_when_the_inner_range_disappears() {
    exercise_nested_ancestor(incular_config::Axis::Vertical);
}
