//! Raw pan callbacks use the hit map captured at press, not repaint geometry.
use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_config::{Alignment, Constraints};
use incular_core::{
    InputEvent, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase,
    PointerSampleMetadata, Size, time::Instant,
};
use incular_gestures::{
    GestureCallbacks, GestureRecognizerFactoryWithHandlers, PanGestureRecognizer,
};
use incular_runtime::Runtime;
use incular_widgets::{
    HitTestBehavior, Positioned, RawGestureDetector, SizedBox, Stack, Transform, Widget,
};

#[test]
fn raw_pan_local_positions_and_deltas_keep_the_origins_hit_map_after_rescale() {
    const KEY: &str = "retained raw pan";
    for transform_hit_tests in [true, false] {
        let starts = Rc::new(RefCell::new(Vec::new()));
        let moves = Rc::new(RefCell::new(Vec::new()));
        let capture_start = starts.clone();
        let capture_move = moves.clone();
        let callbacks = GestureCallbacks {
            on_pan_start: Some(Rc::new(move |details| {
                capture_start
                    .borrow_mut()
                    .push((details.global_position, details.local_position));
            })),
            on_pan_update: Some(Rc::new(move |details| {
                capture_move.borrow_mut().push((
                    details.global_position,
                    details.local_position,
                    details.delta,
                ));
            })),
            ..GestureCallbacks::default()
        };
        let detector = Widget::from(
            RawGestureDetector::new(SizedBox::square(100.))
                .behavior(HitTestBehavior::Opaque)
                .gesture(GestureRecognizerFactoryWithHandlers::new(
                    PanGestureRecognizer::default,
                    move |pan| pan.set_callbacks(callbacks.clone()),
                )),
        )
        .with_key(KEY);
        let view = |scale| -> Widget {
            Stack::new([Positioned::builder()
                .left(50.)
                .top(50.)
                .child(
                    Transform::scale(scale, detector.clone())
                        .alignment(Alignment::TOP_LEFT)
                        .transform_hit_tests(transform_hit_tests),
                )
                .build()])
            .into()
        };
        let mut runtime = Runtime::new(view(2.)).unwrap();
        let base = Instant::now();
        let frame = |runtime: &mut Runtime, ms| {
            runtime
                .run_frame_at(
                    Constraints::tight(Size::new(800., 600.)),
                    base + Duration::from_millis(ms),
                )
                .unwrap();
        };
        let send = |runtime: &mut Runtime, phase, position, ms| {
            runtime.handle_input_at(
                InputEvent::PointerWithMetadata {
                    pointer: 1,
                    device: 1,
                    kind: PointerDeviceKind::Touch,
                    phase,
                    position,
                    buttons: if phase == PointerPhase::Up {
                        0
                    } else {
                        PRIMARY_POINTER_BUTTON
                    },
                    button: matches!(phase, PointerPhase::Down | PointerPhase::Up)
                        .then_some(PRIMARY_POINTER_BUTTON),
                    sample: PointerSampleMetadata::default(),
                },
                base + Duration::from_millis(ms),
            );
        };
        frame(&mut runtime, 0);
        let raw = runtime.tree().element_with_key(&KEY.into()).unwrap();
        let root = runtime.tree().root().unwrap();
        let down = Offset::new(90., 100.);
        send(&mut runtime, PointerPhase::Down, down, 1);
        frame(&mut runtime, 2);
        assert_eq!(
            *starts.borrow(),
            [(
                down,
                if transform_hit_tests {
                    Offset::new(20., 25.)
                } else {
                    Offset::new(40., 50.)
                }
            )]
        );
        runtime.schedule_update(root, view(3.)).unwrap();
        frame(&mut runtime, 3);
        assert_eq!(runtime.tree().element_with_key(&KEY.into()), Some(raw));
        let position = Offset::new(98., 106.);
        send(&mut runtime, PointerPhase::Move, position, 4);
        let (local, delta) = if transform_hit_tests {
            (Offset::new(24., 28.), Offset::new(4., 3.))
        } else {
            (Offset::new(48., 56.), Offset::new(8., 6.))
        };
        assert_eq!(*moves.borrow(), [(position, local, delta)]);
        send(&mut runtime, PointerPhase::Up, position, 5);
    }
}
