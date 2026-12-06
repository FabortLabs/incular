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

#[test]
fn restore_at_the_initial_frame_preserves_its_changes_but_the_checked_call_reports_it() {
    use incular_rendering::UnbalancedCanvas;
    let mut canvas = Canvas::default();
    canvas.translate(3., 5.);
    canvas.restore();
    canvas.restore();
    assert_eq!(canvas.save_count(), 1);
    assert_eq!(
        canvas.try_restore(),
        Err(UnbalancedCanvas::RestoreWithoutSave)
    );
    expect_affine(&canvas, [1., 0., 0., 1., 3., 5.]);
    assert_eq!(canvas.finish().len(), 2);
}

#[test]
fn finish_balances_open_layers_in_order_and_keeps_the_checked_finish_strict() {
    use incular_rendering::{BlendMode, UnbalancedCanvas};

    let draw = || {
        let mut canvas = Canvas::default();
        canvas.translate(2., 0.);
        canvas.save_opacity_layer(Some(rect(8., 8.)), 128. / 255.);
        canvas.save();
        canvas.translate(1., 1.);
        canvas.clip_rect(
            Rect::from_origin_size(Offset::new(1., 1.), Size::new(2., 2.)),
            ClipOp::Intersect,
            false,
        );
        canvas.draw_color(Color::WHITE, BlendMode::Src);
        canvas
    };

    assert!(matches!(
        draw().try_finish(),
        Err(UnbalancedCanvas::UnclosedSaves { count: 2 })
    ));
    let mut explicit = draw();
    explicit.restore_to_count(1);
    let expected = explicit.try_finish().unwrap();
    assert_eq!(draw().finish().commands(), expected.commands());
    assert_eq!(
        &expected.commands()[expected.len() - 4..],
        [
            PaintCommand::PopClip,
            PaintCommand::PopTransform,
            PaintCommand::PopEffect,
            PaintCommand::PopTransform,
        ],
    );
}

#[test]
fn recording_diagnostics_survive_completion_but_not_balanced_picture_replay() {
    use incular_rendering::UnbalancedCanvas;
    let mut source = Canvas::default();
    source.save();
    source.save_opacity_layer(None, 0.5);
    source.rect(rect(10., 10.), Color::WHITE);
    let nested = source.finish();
    assert_eq!(nested.recording_scope_imbalance(), 2);
    assert_eq!(
        nested
            .translated(Offset::new(3., 4.))
            .recording_scope_imbalance(),
        2
    );
    let mut outer = Canvas::default();
    outer.draw_picture(&nested);
    assert_eq!(outer.finish().recording_scope_imbalance(), 0);

    let mut source = Canvas::default();
    assert_eq!(
        source.try_restore(),
        Err(UnbalancedCanvas::RestoreWithoutSave)
    );
    source.restore();
    source.save();
    source.restore();
    source.restore();
    let mut finished = source.finish();
    assert_eq!(finished.recording_scope_imbalance(), -2);
    finished.clear();
    assert_eq!(finished.recording_scope_imbalance(), 0);
}
