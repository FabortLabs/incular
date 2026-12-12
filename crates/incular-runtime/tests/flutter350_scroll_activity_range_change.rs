//! Mounted changing-list counterparts to Flutter 3.50.0 scroll_activity_test.dart.
use std::time::Duration;

use incular_config::{Constraints, RuntimeEnvironment, TargetPlatform, TextDirection};
use incular_core::{Size, time::Instant};
use incular_runtime::Runtime;
use incular_widgets::{
    Directionality, ListView, ScrollBehavior, ScrollConfiguration, ScrollController, SizedBox,
    Text, Widget,
};

fn changing_list(controller: &ScrollController, count: usize) -> Widget {
    let list = ListView::new((0..count).map(|index| {
        SizedBox::new()
            .height(100.)
            .child(Text::new(index.to_string()))
    }))
    .controller(controller.clone());
    Directionality::new(
        TextDirection::Ltr,
        ScrollConfiguration::new(list)
            .behavior(ScrollBehavior::new().platform(TargetPlatform::Android)),
    )
    .into()
}

fn verify_range_change(overflow: f32, expected_offsets: &[f32]) {
    let viewport = Size::new(800., 600.);
    let controller = ScrollController::new();
    let start = Instant::now();
    let mut runtime = Runtime::new(changing_list(&controller, 30)).unwrap();
    runtime.set_environment(RuntimeEnvironment {
        viewport,
        scale_factor: 3.,
        ..Default::default()
    });
    let frame = |runtime: &mut Runtime, index: u64| {
        runtime
            .run_frame_at(
                Constraints::tight(viewport),
                start + Duration::from_millis(100 * index),
            )
            .unwrap()
            .1
            .requested_another_frame
    };

    frame(&mut runtime, 0);
    let end = controller.max_offset();
    assert_eq!(end, 2400.);
    assert!(controller.jump_to(end));
    frame(&mut runtime, 0);
    assert!(controller.jump_to(end + overflow));
    frame(&mut runtime, 0);
    assert_eq!(controller.offset(), end + overflow);
    assert!(controller.metrics().out_of_range());

    runtime
        .schedule_update(
            runtime.tree().root().unwrap(),
            changing_list(&controller, 31),
        )
        .unwrap();
    frame(&mut runtime, 0);
    assert_eq!(controller.max_offset(), end + 100.);
    assert_eq!(controller.offset(), end + overflow);
    assert_eq!(controller.metrics().out_of_range(), overflow > 100.);

    let mut offsets = Vec::new();
    for tick in 1..=20 {
        let pending = frame(&mut runtime, tick);
        offsets.push(controller.offset());
        assert_eq!(
            controller.is_scrolling(),
            tick < expected_offsets.len() as u64
        );
        if !pending {
            break;
        }
    }
    assert_eq!(
        offsets.len(),
        expected_offsets.len(),
        "offsets: {offsets:?}"
    );
    for (&got, &expected) in offsets.iter().zip(expected_offsets) {
        assert!(
            (got - expected).abs() < 0.001,
            "got {got}, expected {expected}"
        );
    }
    assert_eq!(controller.offset(), 2500.);
    assert!(!controller.metrics().out_of_range());

    // Flutter schedules another frame at the same final position. Pump it
    // explicitly here to make sure there is no pending motion in Incular.
    assert!(!frame(&mut runtime, expected_offsets.len() as u64 + 1));
    assert_eq!(controller.offset(), 2500.);
    assert!(!controller.is_scrolling());
}

#[test]
fn list_growth_ends_ballistics_when_the_position_is_back_in_range() {
    verify_range_change(100., &[2500.]);
}

#[test]
fn list_growth_restarts_ballistics_against_the_new_still_overscrolled_end() {
    verify_range_change(
        200.,
        &[
            2560.8745, 2526.829, 2511.0758, 2504.4968, 2501.8175, 2500.7337, 2500.,
        ],
    );
}
