//! Numerical prerequisites for the retained wheel's paint transform.

use incular_core::{Offset, Size};
use incular_scroll::ScrollController;
use incular_widgets::{ListWheelViewport, WheelChildDelegate, WheelProjection};

const VIEWPORT: Size = Size {
    width: 800.,
    height: 600.,
};

fn assert_matrix(actual: [f32; 16], expected: [f32; 16]) {
    for (index, (actual, expected)) in actual.into_iter().zip(expected).enumerate() {
        let tolerance = 0.0001_f32.max(expected.abs() * 0.000002);
        assert!(
            (actual - expected).abs() <= tolerance,
            "matrix[{index}]: {actual} != {expected} (tolerance {tolerance})",
        );
    }
}

#[test]
fn default_middle_cylinder_centers_the_reference_projection() {
    let projection = WheelProjection::default();
    let matrix = projection.transform_for(VIEWPORT, 0., false, 1., false);
    assert_matrix(
        matrix.values,
        [
            1., 0., 0., 0., 0., 1., 0., 0., -1.2, -0.9, 1., -0.003, 0., 0., 0., 1.,
        ],
    );
}

#[test]
fn diameter_perspective_scroll_and_off_axis_change_the_reference_matrix() {
    use WheelProjection as Projection;
    let default = Projection::default();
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
        let center_y = VIEWPORT.height * 0.5 - offset;
        let angle = projection.angle_for(center_y, VIEWPORT.height);
        let matrix = projection.transform_for(VIEWPORT, angle, false, 1., false);
        assert_matrix(matrix.values, expected);
    }
}

#[test]
fn headless_magnified_row_uses_a_flat_zoom_about_the_off_axis_center() {
    let mut viewport = ListWheelViewport::new(
        ScrollController::new(),
        100.,
        WheelChildDelegate::children(vec![()]),
    );
    viewport.set_projection(WheelProjection {
        off_axis_fraction: 0.5,
        ..WheelProjection::default()
    });
    viewport.set_magnifier(true, 1.5);
    let layout = viewport
        .layout_with_measure(VIEWPORT, |_, _| Size::new(200., 100.))
        .unwrap();
    let row = &layout.children[0];
    assert_matrix(
        row.transform.values,
        [
            1.5, 0., 0., 0., 0., 1.5, 0., 0., 0., 0., 1.5, 0., 0., -150., 0., 1.,
        ],
    );
    let center_plane = row
        .transform
        .project_point(Offset::new(400., 300.))
        .unwrap();
    assert_eq!(center_plane.point, Offset::new(600., 300.));
    assert_eq!(center_plane.w, 1.);
}
