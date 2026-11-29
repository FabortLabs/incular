//! Scrollable projects physical touch movement into its transformed local axis.
use std::{f32::consts::FRAC_PI_2, time::Duration};

use incular_config::Constraints;
use incular_core::{
    Color, Matrix4, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase, Size,
    time::Instant,
};
use incular_runtime::Runtime;
use incular_widgets::{
    Center, ColoredBox, Directionality, ListView, RawPointerEvent, ScrollController, SizedBox,
    Text, TextDirection, Transform, Widget,
};

fn list(controller: &ScrollController) -> Widget {
    Center::new(
        SizedBox::new().width(200.).child(
            ListView::builder(50, |i| {
                SizedBox::new().height(100.).child(ColoredBox::new(
                    if i % 2 == 0 {
                        Color::from_argb32(0xff0000ff)
                    } else {
                        Color::from_argb32(0xffff0000)
                    },
                    Text::new(format!("Tile {i}")),
                ))
            })
            .controller(controller.clone())
            .cache_extent(0.),
        ),
    )
    .into()
}

fn frame(runtime: &mut Runtime, now: Instant) {
    runtime
        .run_frame_at(Constraints::tight(Size::new(800., 600.)), now)
        .unwrap();
}

fn drag(runtime: &mut Runtime, id: u64, now: Instant, delta: Offset) {
    let start = Offset::new(400., 300.);
    let mut send = |phase, position| {
        let _ = runtime.handle_raw_pointer_event(RawPointerEvent::new(
            id,
            0,
            PointerDeviceKind::Touch,
            if phase == PointerPhase::Up {
                0
            } else {
                PRIMARY_POINTER_BUTTON
            },
            position,
            phase,
            now,
        ));
    };
    send(PointerPhase::Down, start);
    // Flutter's WidgetTester.drag advances through the 20-pixel physical
    // touch-slop edges and then the full delta, at the same tester clock.
    let mut t: Vec<f32> = [delta.x.abs(), delta.y.abs()]
        .into_iter()
        .filter(|magnitude| *magnitude > 20.)
        .map(|magnitude| 20. / magnitude)
        .collect();
    t.sort_by(f32::total_cmp);
    t.dedup();
    for fraction in t.into_iter().chain([1.]) {
        send(
            PointerPhase::Move,
            start + Offset::new(delta.x * fraction, delta.y * fraction),
        );
    }
    send(PointerPhase::Up, start + delta);
    frame(runtime, now);
}

fn check(transform: impl FnOnce(Widget) -> Transform, transitions: &[(Offset, f32)]) {
    let controller = ScrollController::new();
    let start = Instant::now();
    let mut runtime =
        Runtime::new(Directionality::new(TextDirection::Ltr, transform(list(&controller))).into())
            .unwrap();
    frame(&mut runtime, start);
    assert_eq!(controller.offset(), 0.);
    for (index, &(delta, expected)) in transitions.iter().enumerate() {
        let id = (index + 1) as u64;
        drag(
            &mut runtime,
            id,
            start + Duration::from_millis(id * 16),
            delta,
        );
        assert!(
            (controller.offset() - expected).abs() < 0.001,
            "delta {delta:?}: expected {expected}, got {}",
            controller.offset(),
        );
    }
}

#[test]
fn scaled_up_list_scrolls_by_half_the_physical_vertical_movement() {
    check(
        |list| Transform::scale(2., list),
        &[
            (Offset::new(0., -100.), 50.),
            (Offset::new(80., -70.), 85.),
            (Offset::new(100., 0.), 85.),
            (Offset::new(0., 85.), 42.5),
        ],
    );
}

#[test]
fn scaled_down_list_scrolls_by_double_the_physical_vertical_movement() {
    check(
        |list| Transform::scale(0.5, list),
        &[
            (Offset::new(0., -100.), 200.),
            (Offset::new(80., -70.), 340.),
            (Offset::new(100., 0.), 340.),
            (Offset::new(0., 170.), 0.),
        ],
    );
}

#[test]
fn a_quarter_turn_maps_physical_horizontal_touches_to_local_vertical_scrolling() {
    check(
        |list| Transform::rotation(FRAC_PI_2, list),
        &[
            (Offset::new(100., 0.), 100.),
            (Offset::new(0., -100.), 100.),
            (Offset::new(-70., -50.), 30.),
        ],
    );
}

#[test]
fn perspective_scroll_fixture_is_rejected_rather_than_flattened() {
    let mut columns = *Matrix4::IDENTITY.columns();
    columns[11] = 0.001;
    let matrix =
        Matrix4::from_columns(columns).multiply(Matrix4::rotation_x(std::f64::consts::FRAC_PI_4));
    assert!(Transform::from_matrix4(matrix, list(&ScrollController::new())).is_none());
}

#[test]
fn a_paint_only_scale_does_not_rescale_the_touch_delta() {
    check(
        |list| Transform::scale(2., list).transform_hit_tests(false),
        &[(Offset::new(0., -100.), 100.)],
    );
}
