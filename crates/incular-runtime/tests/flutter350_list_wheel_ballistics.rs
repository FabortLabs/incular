use incular_config::Constraints;
use incular_core::{
    InputEvent, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase,
    PointerSampleMetadata, Size,
};
use incular_runtime::Runtime;
use incular_scroll::{ScrollDecelerationRate, ScrollNotificationType, ScrollPhysics};
use incular_widgets::{
    FixedExtentScrollController, ListWheelScrollView, NotificationListener, SizedBox,
    WheelChildDelegate, Widget,
};
use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

#[expect(
    clippy::too_many_arguments,
    reason = "each argument is one column of the upstream fling table"
)]
fn fling(
    item_extent: f32,
    distance: f64,
    speed: f64,
    physics: ScrollPhysics,
    expected_during: (usize, f32),
    expected_end: (usize, f32),
    settle_steps: impl IntoIterator<Item = u64>,
    end_tolerance: f32,
) {
    let fixed = FixedExtentScrollController::with_item_extent(40, item_extent);
    let controller = fixed.controller();
    let rows =
        WheelChildDelegate::children((0..100).map(|_| Widget::from(SizedBox::expand())).collect());
    let mut wheel = ListWheelScrollView::new(controller.clone(), item_extent, rows);
    wheel
        .viewport_mut()
        .set_physics(physics.fixed_extent_snapping(item_extent));
    let updates = Rc::new(RefCell::new(Vec::new()));
    let observed = updates.clone();
    let mut runtime = Runtime::new(
        NotificationListener::new(wheel)
            .on_notification(move |event| {
                if event.kind == ScrollNotificationType::Update {
                    observed.borrow_mut().push(event.metrics.pixels);
                }
                false
            })
            .into(),
    )
    .unwrap();
    let start = Instant::now();
    let time = |microseconds| start + Duration::from_micros(microseconds);
    let frame = |runtime: &mut Runtime, microseconds| {
        runtime
            .run_frame_at(
                Constraints::tight(Size::new(800., 600.)),
                time(microseconds),
            )
            .unwrap();
    };
    let finger = |runtime: &mut Runtime, phase, y, microseconds| {
        let _ = runtime.handle_input_at(
            InputEvent::PointerWithMetadata {
                pointer: 1,
                device: 1,
                kind: PointerDeviceKind::Touch,
                buttons: if phase == PointerPhase::Up {
                    0
                } else {
                    PRIMARY_POINTER_BUTTON
                },
                button: (phase != PointerPhase::Move).then_some(PRIMARY_POINTER_BUTTON),
                sample: PointerSampleMetadata::default(),
                phase,
                position: Offset::new(400., y),
            },
            time(microseconds),
        );
    };
    frame(&mut runtime, 0);
    assert_eq!(controller.offset(), 40. * item_extent);
    assert!(updates.borrow().is_empty());

    // Reproduce WidgetTester.flingFrom's 50 equal deltas and event timestamps.
    let time_delta = 1_000_000. * distance / (50. * speed);
    finger(&mut runtime, PointerPhase::Down, 300., 1000);
    let mut last_frame = 0;
    for index in 0..=50 {
        let next_sample = 1000 + (f64::from(index) * time_delta).round() as u64;
        let next_frame = 1000 + (f64::from(index + 1) * time_delta).round() as u64;
        finger(
            &mut runtime,
            PointerPhase::Move,
            300. - (f64::from(index) * distance / 50.) as f32,
            next_sample,
        );
        if next_frame - last_frame > 16_000 {
            last_frame = next_frame;
            frame(&mut runtime, last_frame);
        }
    }
    let end = 1000 + (51. * time_delta).round() as u64;
    finger(&mut runtime, PointerPhase::Up, 300. - distance as f32, end);
    assert_eq!(fixed.selected_item(item_extent), expected_during.0);
    assert!(
        (controller.offset() - expected_during.1).abs() < 0.2,
        "drag offset: {}",
        controller.offset()
    );
    assert_eq!(updates.borrow().len(), 50);
    assert!((updates.borrow().last().unwrap() - expected_during.1).abs() < 0.2);

    for until in settle_steps {
        frame(&mut runtime, end + until);
    }
    assert!(updates.borrow().len() > 50);
    assert_eq!(fixed.selected_item(item_extent), expected_end.0);
    assert!(
        (controller.offset() - expected_end.1).abs() < end_tolerance,
        "settled offset: {}",
        controller.offset()
    );
    assert!((updates.borrow().last().unwrap() - expected_end.1).abs() < end_tolerance);
}

#[test]
fn low_fling_returns_to_the_same_item_and_notifies_the_spring_movement() {
    fling(
        1000.,
        50.,
        800.,
        ScrollPhysics::clamping(),
        (40, 40050.),
        (40, 40000.),
        [0, 1_000_000],
        0.2,
    );
}

#[test]
fn ios_and_macos_fling_land_exactly_on_item_49() {
    for (rate, speed) in [
        (ScrollDecelerationRate::Normal, 678.),
        (ScrollDecelerationRate::Fast, 1678.),
    ] {
        fling(
            100.,
            567.,
            speed,
            ScrollPhysics::clamping().bouncing_with(rate),
            (46, 4556.8267),
            (49, 4900.),
            (0..=150).map(|step| step * 16_000),
            0.3,
        );
    }
}
