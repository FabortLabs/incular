use std::time::{Duration, Instant};

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Matrix4, Point64, Size};
use incular_rendering::{DisplayList, PaintCommand};
use incular_runtime::Runtime;
use incular_scroll::ScrollController;
use incular_widgets::{
    ColoredBox, Directionality, ListWheelScrollView, SizedBox, WheelChildDelegate, WheelProjection,
    Widget,
};

fn viewport() -> Constraints {
    Constraints::tight(Size::new(800., 600.))
}

fn scene(controller: &ScrollController, projection: WheelProjection, magnified: bool) -> Widget {
    let child = ColoredBox::new(Color::WHITE, SizedBox::new().width(200.));
    let mut wheel = ListWheelScrollView::new(
        controller.clone(),
        100.,
        WheelChildDelegate::children(vec![Widget::from(child)]),
    );
    wheel.viewport_mut().set_projection(projection);
    if magnified {
        wheel.viewport_mut().set_magnifier(true, 1.5);
    }
    Directionality::new(TextDirection::Ltr, wheel).into()
}

fn matrix(frame: &DisplayList) -> Matrix4 {
    frame
        .commands()
        .iter()
        .find_map(|command| match command {
            PaintCommand::PushProjectiveTransform { matrix, .. } => Some(**matrix),
            _ => None,
        })
        .expect("the single painted row emits a matrix")
}

fn assert_matrix(matrix: Matrix4, expected: [f64; 16]) {
    for (slot, (actual, expected)) in matrix.columns().iter().zip(expected).enumerate() {
        let tolerance = 0.00012_f64.max(expected.abs() * 0.000002);
        assert!(
            (actual - expected).abs() <= tolerance,
            "slot {slot}: {actual} != {expected}"
        );
    }
}

#[test]
fn ordinary_pixels_paint_until_the_startup_spring_has_time_to_settle() {
    let controller = ScrollController::new().with_initial_scroll_offset(200.);
    let mut runtime = Runtime::new(scene(&controller, WheelProjection::default(), false)).unwrap();
    let start = Instant::now();
    let first = runtime.run_frame_at(viewport(), start).unwrap().0;
    assert_eq!((controller.min_offset(), controller.max_offset()), (0., 0.));
    assert_eq!(controller.offset(), 200.);
    let center = |frame: &DisplayList| matrix(frame).transform_point(Point64::new(400., 300.)).y;
    assert!((center(&first) - 114.88297).abs() < 0.001);
    assert!(
        runtime.frame_requested(),
        "startup settlement must drive a follow-up frame"
    );
    runtime
        .run_frame_at(viewport(), start + Duration::from_millis(16))
        .unwrap();

    let settled = runtime
        .run_frame_at(viewport(), start + Duration::from_secs(1))
        .unwrap()
        .0;
    assert_eq!(controller.offset(), 0.);
    assert!((center(&settled) - 300.).abs() < 0.001);
    assert!(controller.jump_to(300.));
    let jumped = runtime
        .run_frame_at(viewport(), start + Duration::from_secs(1))
        .unwrap()
        .0;
    assert_eq!(controller.offset(), 300.);
    assert!((center(&jumped) - 58.28952).abs() < 0.001);
    runtime
        .run_frame_at(viewport(), start + Duration::from_secs(2))
        .unwrap();
    assert_eq!(controller.offset(), 0.);
}

#[test]
fn mounted_camera_matrix_changes_with_scroll_diameter_perspective_and_magnification() {
    use WheelProjection as Projection;
    let default = Projection::default();
    let controller = ScrollController::new().with_initial_scroll_offset(200.);
    let mut runtime = Runtime::new(scene(&controller, default, false)).unwrap();
    let root = runtime.tree().root().unwrap();
    let start = Instant::now();
    let mut last_offset = None;
    for (offset, projection, expected) in [
        (
            200.,
            default,
            [
                1.,
                0.,
                0.,
                0.,
                -0.41042417,
                0.6318745,
                0.34202015,
                -0.0010260605,
                -1.1276312,
                -1.1877435,
                0.9396926,
                -0.0028190778,
                166.54857,
                -62.20845,
                -138.79047,
                1.4163715,
            ],
        ),
        (
            200.,
            Projection {
                diameter_ratio: 3.,
                ..default
            },
            [
                1.,
                0.,
                0.,
                0.,
                -0.26954973,
                0.7722831,
                0.22462477,
                -0.0006738743,
                -1.1693344,
                -1.1016256,
                0.97444534,
                -0.002923336,
                108.46395,
                -113.14793,
                -90.38663,
                1.2711599,
            ],
        ),
        (
            200.,
            Projection {
                perspective: 0.0001,
                ..default
            },
            [
                1.,
                0.,
                0.,
                0.,
                -0.013680806,
                0.92943203,
                0.34202015,
                -0.000034202016,
                -0.037587706,
                -0.37021092,
                0.9396926,
                -0.00009396926,
                5.551619,
                -182.95616,
                -138.79047,
                1.0138791,
            ],
        ),
        (
            300.,
            default,
            [
                1.,
                0.,
                0.,
                0.,
                -0.6,
                0.4160254,
                0.5,
                -0.0015,
                -1.0392305,
                -1.2794229,
                0.8660254,
                -0.0025980761,
                276.4617,
                -52.46134,
                -230.38477,
                1.6911542,
            ],
        ),
        (
            200.,
            Projection {
                off_axis_fraction: 0.5,
                ..default
            },
            [
                1.,
                0.,
                0.,
                0.,
                0.,
                0.6318745,
                0.34202015,
                -0.0010260605,
                0.,
                -1.1877435,
                0.9396926,
                -0.0028190778,
                0.,
                -62.20845,
                -138.79047,
                1.4163715,
            ],
        ),
    ] {
        if let Some(last) = last_offset
            && last != offset
        {
            assert!(controller.jump_to(offset));
        }
        last_offset = Some(offset);
        runtime
            .schedule_update(root, scene(&controller, projection, false))
            .unwrap();
        let frame = runtime.run_frame_at(viewport(), start).unwrap().0;
        assert_eq!(controller.offset(), offset);
        assert_matrix(matrix(&frame), expected);
    }
    assert!(controller.jump_to(0.));
    let off_axis = Projection {
        off_axis_fraction: 0.5,
        ..default
    };
    runtime
        .schedule_update(root, scene(&controller, off_axis, true))
        .unwrap();
    let magnified = runtime.run_frame_at(viewport(), start).unwrap().0;
    assert_matrix(
        matrix(&magnified),
        [
            1.5, 0., 0., 0., 0., 1.5, 0., 0., 0., 0., 1.5, 0., 0., -150., 0., 1.,
        ],
    );
}
