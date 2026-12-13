//! Flutter Transform can change where a child paints without moving hits.
use incular_config::{Alignment, Constraints};
use incular_core::{
    Color, InputEvent, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase,
    PointerSampleMetadata, Rect, Size, Transform as Affine, time::Instant,
};
use incular_runtime::Runtime;
use incular_widgets::{GestureDetector, Positioned, Stack, Transform, Widget, internal::Key};
use std::{cell::RefCell, rc::Rc, time::Duration};

#[test]
fn a_retained_hit_flag_changes_pivoted_gesture_coordinates_not_visual_geometry() {
    let points = Rc::new(RefCell::new(Vec::new()));
    let scene = |enabled| {
        let gesture = Widget::from(
            GestureDetector::new(Widget::box_(Size::new(40., 30.), Color::WHITE))
                .on_tap(|| {})
                .on_tap_down({
                    let points = points.clone();
                    move |details| points.borrow_mut().push(details.local_position)
                }),
        )
        .with_key(Key::Value(17));
        let transform = Transform::new(
            Affine::translation(Offset::new(50., 0.)).then(Affine::scale(2.)),
            gesture,
        )
        .origin(Offset::new(3., 4.))
        .alignment(Alignment::CENTER);
        let transform = if enabled {
            transform
        } else {
            transform.transform_hit_tests(false)
        };
        Stack::new([Positioned::new(transform).left(60.).top(70.)]).into()
    };
    let mut r = Runtime::new(scene(true)).unwrap();
    let viewport = Constraints::tight(Size::new(200., 200.));
    let now = Instant::now();
    r.run_frame_at(viewport, now).unwrap();
    let root = r.tree().root().unwrap();
    let key = Key::Value(17);
    let child = r.tree().element_with_key(&key).unwrap();
    let visual = Rect::from_origin_size(Offset::new(87., 51.), Size::new(80., 60.));
    let mut sequence = 0;
    for enabled in [true, false] {
        if !enabled {
            r.schedule_update(root, scene(false)).unwrap();
        }
        r.run_frame_at(viewport, now + Duration::from_millis(sequence))
            .unwrap();
        assert_eq!(r.tree().element_with_key(&key), Some(child));
        assert_eq!(r.tree().element_bounds(child), Some(visual));
        for position in [Offset::new(65., 74.), Offset::new(120., 78.)] {
            sequence += 1;
            for (phase, buttons) in [
                (PointerPhase::Down, PRIMARY_POINTER_BUTTON),
                (PointerPhase::Up, 0),
            ] {
                let _ = r.handle_input_at(
                    InputEvent::PointerWithMetadata {
                        pointer: sequence,
                        device: 1,
                        kind: PointerDeviceKind::Touch,
                        buttons,
                        button: Some(PRIMARY_POINTER_BUTTON),
                        position,
                        phase,
                        sample: PointerSampleMetadata::EMPTY,
                    },
                    now + Duration::from_millis(sequence),
                );
            }
        }
        let expected = if enabled {
            Offset::new(16.5, 13.5)
        } else {
            Offset::new(5., 4.)
        };
        assert_eq!(*points.borrow(), [expected]);
        points.borrow_mut().clear();
    }
}

#[test]
fn scale_options_reject_missing_and_conflicting_arguments() {
    use incular_widgets::{SizedBox, TransformScaleError};

    let child = || SizedBox::square(100.);
    assert!(matches!(
        Transform::try_scale(None, None, None, child()),
        Err(TransformScaleError::MissingScale)
    ));
    for (x, y) in [(Some(1.), None), (None, Some(1.)), (Some(1.), Some(1.))] {
        assert!(matches!(
            Transform::try_scale(Some(1.), x, y, child()),
            Err(TransformScaleError::ConflictingScales)
        ));
    }
}

#[test]
fn optional_scales_keep_layout_and_use_one_for_the_unset_axis() {
    use incular_widgets::{Center, SizedBox};

    let key = Key::from("scaled child");
    let cases = [
        (Some(1.5), None, None, 1.5, 1.5),
        (None, Some(1.5), Some(1.25), 1.5, 1.25),
        (None, Some(1.5), None, 1.5, 1.),
        (None, None, Some(1.25), 1., 1.25),
    ];
    for (scale, x, y, sx, sy) in cases {
        let transform = Transform::try_scale(
            scale,
            x,
            y,
            Widget::from(SizedBox::new().width(150.).height(100.)).with_key(key.clone()),
        )
        .unwrap();
        let mut runtime = Runtime::new(Center::new(transform).into()).unwrap();
        runtime
            .run_frame_at(Constraints::tight(Size::new(400., 400.)), Instant::now())
            .unwrap();
        let tree = runtime.tree();
        let target = tree.element_with_key(&key).unwrap();
        let (affine, local) = tree.element_geometry(target).unwrap();
        assert_eq!(local, Size::new(150., 100.));
        assert_eq!(
            affine.transform_point(Offset::new(75., 50.)),
            Offset::new(200., 200.)
        );
        assert_eq!(
            affine.transform_vector(Offset::new(1., 1.)),
            Offset::new(sx, sy)
        );
        let expected = Size::new(150. * sx, 100. * sy);
        assert_eq!(
            tree.element_bounds(target),
            Some(Rect::from_origin_size(
                Offset::new(200. - expected.width * 0.5, 200. - expected.height * 0.5),
                expected,
            ))
        );
    }
}
