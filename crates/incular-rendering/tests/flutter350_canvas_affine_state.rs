use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{Canvas, ClipOp, PaintCommand};

fn rect(width: f32, height: f32) -> Rect {
    Rect::from_origin_size(Offset::ZERO, Size::new(width, height))
}

fn expect_affine(canvas: &Canvas, expected: [f64; 6]) {
    let actual = canvas.current_transform().coefficients();
    for (axis, (actual, expected)) in actual.into_iter().zip(expected).enumerate() {
        assert!(
            (actual - expected).abs() < 0.000_01,
            "coefficient {axis}: {actual} != {expected}"
        );
    }
}

#[test]
fn affine_commands_compose_in_local_order_without_saving_or_recording_a_query() {
    let mut canvas = Canvas::default();
    assert_eq!(canvas.current_transform(), Transform::IDENTITY);
    canvas.translate(10., 20.);
    canvas.scale_non_uniform(2., 3.);
    canvas.rotate(std::f32::consts::FRAC_PI_2);
    canvas.skew(0.25, -0.5);
    expect_affine(&canvas, [1., 3., -2., 0.75, 10., 20.]);
    assert_eq!(canvas.save_count(), 1);

    let list = canvas.finish();
    assert_eq!(list.len(), 8);
    assert!(
        list.commands()[..4]
            .iter()
            .all(|command| matches!(command, PaintCommand::PushTransform { .. }))
    );
    assert!(
        list.commands()[4..]
            .iter()
            .all(|command| matches!(command, PaintCommand::PopTransform))
    );
}

#[test]
fn affine_query_ignores_restored_operations_and_replayed_picture_state() {
    let mut child = Canvas::default();
    child.translate(700., 800.);
    child.rect(rect(1., 1.), Color::WHITE);
    let picture = child.finish();

    let mut canvas = Canvas::default();
    canvas.scale(-2.);
    canvas.save();
    canvas.translate(30., 40.);
    canvas.clip_rect(rect(100., 100.), ClipOp::Intersect, true);
    canvas.save_opacity_layer(Some(rect(20., 20.)), 1.);
    canvas.scale_non_uniform(0., 3.);
    expect_affine(&canvas, [0., 0., 0., -6., -60., -80.]);
    canvas.draw_picture(&picture);
    expect_affine(&canvas, [0., 0., 0., -6., -60., -80.]);
    canvas.restore();
    expect_affine(&canvas, [-2., 0., 0., -2., -60., -80.]);
    canvas.restore_to_count(1);
    expect_affine(&canvas, [-2., 0., 0., -2., 0., 0.]);

    canvas.save_transform(Transform::translation(Offset::new(-6., -5.)));
    expect_affine(&canvas, [-2., 0., 0., -2., 12., 10.]);
    canvas.restore();
    expect_affine(&canvas, [-2., 0., 0., -2., 0., 0.]);
}
