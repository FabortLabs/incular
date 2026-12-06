//! A stationary mouse tracks the moving affine fallback, not the shader warp.

use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_config::{Axis, Clip, Constraints, TargetPlatform};
use incular_core::{
    InputEvent, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase,
    PointerSampleMetadata, Size, time::Instant,
};
use incular_runtime::Runtime;
use incular_widgets::{
    AndroidOverscrollIndicator, Center, Directionality, MouseRegion, Positioned, ScrollBehavior,
    ScrollConfiguration, ScrollPhysics, SingleChildScrollView, SizedBox, Stack, TextDirection,
};

#[test]
fn only_the_matrix_fallback_moves_a_stationary_mouse_into_and_out_of_a_target() {
    const POINT: Offset = Offset::new(506.5, 262.5);
    for shader in [false, true] {
        let changes = Rc::new(RefCell::new(Vec::new()));
        let target = MouseRegion::new(SizedBox::new().width(2.).height(25.))
            .on_enter({
                let changes = changes.clone();
                move |event| {
                    changes
                        .borrow_mut()
                        .push((true, event.position, event.local_position))
                }
            })
            .on_exit({
                let changes = changes.clone();
                move |event| {
                    changes
                        .borrow_mut()
                        .push((false, event.position, event.local_position))
                }
            });
        let content = SizedBox::new()
            .width(800.)
            .height(200.)
            .child(Stack::new([Positioned::new(target).left(260.).top(50.)]));
        let scroll = SingleChildScrollView::new(content)
            .scroll_direction(Axis::Horizontal)
            .physics(ScrollPhysics::clamping())
            .clip_behavior(Clip::None);
        let root = Directionality::new(
            TextDirection::Ltr,
            ScrollConfiguration::new(Center::new(
                SizedBox::new().width(320.).height(200.).child(scroll),
            ))
            .behavior(
                ScrollBehavior::new()
                    .platform(TargetPlatform::Android)
                    .overscroll_indicator_style(AndroidOverscrollIndicator::Stretch)
                    .stretch_shader_filter(shader),
            ),
        );
        let mut runtime = Runtime::new(root.into()).unwrap();
        let base = Instant::now();
        let frame = |runtime: &mut Runtime, ms| {
            runtime
                .run_frame_at(
                    Constraints::tight(Size::new(800., 600.)),
                    base + Duration::from_millis(ms),
                )
                .unwrap();
        };
        frame(&mut runtime, 0);
        let pointer = |runtime: &mut Runtime, kind, phase, position, ms| {
            let touch = kind == PointerDeviceKind::Touch;
            let id = if touch { 2 } else { 1 };
            runtime.handle_input_at(
                InputEvent::PointerWithMetadata {
                    pointer: id,
                    device: id,
                    kind,
                    buttons: if touch && phase != PointerPhase::Up {
                        PRIMARY_POINTER_BUTTON
                    } else {
                        0
                    },
                    button: None,
                    sample: PointerSampleMetadata::default(),
                    phase,
                    position,
                },
                base + Duration::from_millis(ms),
            );
        };
        use PointerDeviceKind::{Mouse, Touch};
        use PointerPhase::{Down, Move, Up};
        pointer(&mut runtime, Mouse, Move, POINT, 0);
        assert!(changes.borrow().is_empty());

        let origin = Offset::new(400., 300.);
        let first = origin + Offset::new(60., 0.);
        let second = origin + Offset::new(120., 0.);
        pointer(&mut runtime, Touch, Down, origin, 1);
        pointer(&mut runtime, Touch, Move, first, 2);
        frame(&mut runtime, 20);
        pointer(&mut runtime, Touch, Move, second, 21);
        frame(&mut runtime, 40);
        frame(&mut runtime, 340);
        pointer(&mut runtime, Touch, Up, second, 341);
        frame(&mut runtime, 342);
        if !shader {
            assert_eq!(
                changes
                    .borrow()
                    .iter()
                    .map(|event| event.0)
                    .collect::<Vec<_>>(),
                [true]
            );
        }
        for ms in (360..=1160).step_by(20) {
            frame(&mut runtime, ms);
        }
        let changes = changes.borrow();
        if shader {
            assert!(changes.is_empty(), "a shader warp is paint-only");
        } else {
            assert_eq!(
                changes.iter().map(|event| event.0).collect::<Vec<_>>(),
                [true, false]
            );
            for &(entering, global, local) in changes.iter() {
                assert_eq!(global, POINT);
                assert!((0. ..=2.).contains(&local.x), "{entering}: {local:?}");
                assert!((local.y - 12.5).abs() < 0.001);
            }
        }
    }
}
