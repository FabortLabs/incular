use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase, Size};
use incular_runtime::Runtime;
use incular_scroll::ScrollController;
use incular_widgets::{
    Align, Alignment, ColoredBox, Directionality, GestureDetector, HitTestBehavior,
    ListWheelScrollView, Listener, RawPointerEvent, SizedBox, WheelChildDelegate, Widget,
};

fn close(actual: Offset, expected: Offset) {
    assert!(
        (actual.x - expected.x).abs() < 0.001 && (actual.y - expected.y).abs() < 0.001,
        "got {actual:?}, expected {expected:?}",
    );
}

#[test]
fn held_contact_keeps_its_projected_local_coordinates_across_wheel_scroll() {
    let controller = ScrollController::new().with_initial_scroll_offset(106.);
    let down = Rc::new(RefCell::new(Vec::new()));
    let moved = Rc::new(RefCell::new(Vec::new()));
    let children = (0..6)
        .map(|row| {
            let down = down.clone();
            let moved = moved.clone();
            Listener::new(ColoredBox::new(Color::WHITE, SizedBox::new().width(100.)))
                .behavior(HitTestBehavior::Opaque)
                .on_pointer_down(move |event| {
                    down.borrow_mut().push((row, event.local_position));
                })
                .on_pointer_move(move |event| {
                    moved
                        .borrow_mut()
                        .push((row, event.local_position, event.local_delta));
                })
                .into()
        })
        .collect();
    let mut runtime = wheel_runtime(&controller, children);
    let viewport = Constraints::tight(Size::new(800., 600.));
    let start = Instant::now();
    runtime.run_frame_at(viewport, start).unwrap();

    let event = |phase, position: Offset, delta, millis| {
        let time = start + Duration::from_millis(millis);
        let position = position + Offset::new(200., 100.);
        RawPointerEvent::new(
            1,
            0,
            PointerDeviceKind::Touch,
            if phase == PointerPhase::Up {
                0
            } else {
                PRIMARY_POINTER_BUTTON
            },
            position,
            phase,
            time,
        )
        .with_global_motion(time, position, delta)
    };
    let _ = runtime.handle_raw_pointer_event(event(
        PointerPhase::Down,
        Offset::new(200., 158.),
        Offset::ZERO,
        1,
    ));
    assert!(controller.jump_to(112.));
    runtime
        .run_frame_at(viewport, start + Duration::from_millis(16))
        .unwrap();
    let _ = runtime.handle_raw_pointer_event(event(
        PointerPhase::Move,
        Offset::new(205., 160.),
        Offset::new(5., 2.),
        20,
    ));
    let _ = runtime.handle_raw_pointer_event(event(
        PointerPhase::Up,
        Offset::new(205., 160.),
        Offset::ZERO,
        21,
    ));
    let down = down.borrow();
    let moved = moved.borrow();
    assert_eq!(down.len(), 1);
    assert_eq!(moved.len(), 1);
    assert_eq!(down[0].0, 1);
    assert_eq!(moved[0].0, 1);
    close(down[0].1, Offset::new(50., 35.81996));
    close(moved[0].1, Offset::new(55.02926, 37.87771));
    close(moved[0].2, Offset::new(5.02926, 2.05776));
}

fn wheel_runtime(controller: &ScrollController, children: Vec<Widget>) -> Runtime {
    let mut wheel = ListWheelScrollView::new(
        controller.clone(),
        60.,
        WheelChildDelegate::children(children),
    );
    wheel.viewport_mut().set_magnifier(true, 1.5);
    wheel.viewport_mut().set_over_under_center_opacity(0.5);
    let wheel = Align::new(Alignment::CENTER, SizedBox::square(400.).child(wheel));
    let scene = Widget::from(Directionality::new(TextDirection::Ltr, wheel));
    Runtime::new(scene).unwrap()
}

#[test]
fn tap_callbacks_use_the_captured_wheel_projection() {
    let controller = ScrollController::new().with_initial_scroll_offset(106.);
    let trace = Rc::new(RefCell::new(Vec::new()));
    let taps = Rc::new(RefCell::new(Vec::new()));
    let children = (0..6)
        .map(|row| {
            let down = trace.clone();
            let up = trace.clone();
            let taps = taps.clone();
            GestureDetector::new(ColoredBox::new(Color::WHITE, SizedBox::new().width(100.)))
                .behavior(HitTestBehavior::Opaque)
                .on_tap_down(move |event| {
                    down.borrow_mut()
                        .push((row, event.global_position, event.local_position));
                })
                .on_tap_up(move |event| {
                    up.borrow_mut()
                        .push((row, event.global_position, event.local_position));
                })
                .on_tap(move || taps.borrow_mut().push(row))
                .into()
        })
        .collect();
    let mut runtime = wheel_runtime(&controller, children);
    let viewport = Constraints::tight(Size::new(800., 600.));
    let start = Instant::now();
    let at = |milliseconds| start + Duration::from_millis(milliseconds);
    runtime.run_frame_at(viewport, start).unwrap();

    let press = Offset::new(400., 258.);
    let release = Offset::new(405., 260.);
    let event = |phase, point, delta, millis| {
        RawPointerEvent::new(
            1,
            0,
            PointerDeviceKind::Touch,
            if phase == PointerPhase::Up {
                0
            } else {
                PRIMARY_POINTER_BUTTON
            },
            point,
            phase,
            at(millis),
        )
        .with_global_motion(at(millis), point, delta)
    };
    let _ = runtime.handle_raw_pointer_event(event(PointerPhase::Down, press, Offset::ZERO, 1));
    runtime.run_frame_at(viewport, at(101)).unwrap();
    assert_eq!(trace.borrow().len(), 1);
    assert!(controller.jump_to(112.));
    runtime.run_frame_at(viewport, at(117)).unwrap();
    let _ =
        runtime.handle_raw_pointer_event(event(PointerPhase::Move, release, release - press, 120));
    let _ = runtime.handle_raw_pointer_event(event(PointerPhase::Up, release, Offset::ZERO, 121));

    assert_eq!(*taps.borrow(), [1]);
    let trace = trace.borrow();
    assert_eq!(trace.len(), 2);
    assert_eq!((trace[0].0, trace[0].1), (1, press));
    assert_eq!((trace[1].0, trace[1].1), (1, release));
    close(trace[0].2, Offset::new(50., 35.81996));
    close(trace[1].2, Offset::new(55.02926, 37.87771));
}

#[test]
fn accessibility_bounds_follow_the_painted_wheel_row() {
    use incular_semantics::SemanticAction;
    use incular_widgets::{Semantics, WheelProjection};

    let controller = ScrollController::new().with_initial_scroll_offset(106.);
    let children: Vec<_> = (0..6)
        .map(|index| {
            Widget::from(
                Semantics::new(ColoredBox::new(Color::WHITE, SizedBox::new().width(100.)))
                    .container(true)
                    .label(format!("row {index}"))
                    .on_tap(|| {}),
            )
            .with_key(index as u64)
        })
        .collect();
    let scene = |camera| {
        let mut wheel = ListWheelScrollView::new(
            controller.clone(),
            60.,
            WheelChildDelegate::children(children.clone()),
        );
        wheel
            .viewport_mut()
            .set_projection(WheelProjection::new(2., 0.003, camera, 1.));
        Widget::from(Directionality::new(
            TextDirection::Ltr,
            Align::new(Alignment::CENTER, SizedBox::square(400.).child(wheel)),
        ))
    };
    let mut runtime = Runtime::new(scene(0.15)).unwrap();
    let root = runtime.tree().root().unwrap();
    let bounds = Constraints::tight(Size::new(800., 600.));
    let start = Instant::now();
    let mut retained = None;
    for (index, pixels) in [106., 112., 106., 106.].into_iter().enumerate() {
        if index == 3 {
            runtime.tree_mut().update(root, scene(-0.15)).unwrap();
        } else if index != 0 {
            assert!(controller.jump_to(pixels));
        }
        runtime
            .run_frame_at(bounds, start + Duration::from_millis(16 * index as u64))
            .unwrap();
        let tree = runtime.tree();
        let (id, node) = tree
            .semantics()
            .iter()
            .find(|(_, node)| node.label.as_deref() == Some("row 1"))
            .expect("painted wheel row should be exposed to accessibility");
        assert_eq!(id, *retained.get_or_insert(id));
        let (top_left, bottom_right) = match index {
            1 => (
                Offset::new(349.772_16, 217.905_53),
                Offset::new(450.122_44, 275.408_87),
            ),
            3 => (
                Offset::new(349.766_17, 223.651_61),
                Offset::new(450.191_3, 281.689_15),
            ),
            _ => (
                Offset::new(349.808_7, 223.651_61),
                Offset::new(450.233_83, 281.689_15),
            ),
        };
        close(node.bounds.origin, top_left);
        close(
            node.bounds.origin + Offset::new(node.bounds.size.width, node.bounds.size.height),
            bottom_right,
        );
        assert_eq!(controller.offset(), pixels);
        if index == 0 {
            let inside = Offset::new(349.95, 224.2);
            let outside = Offset::new(349.95, 281.2);
            assert!(node.bounds.contains(inside) && node.bounds.contains(outside));
            assert_eq!(
                tree.semantic_action_target_at(inside, &SemanticAction::Activate),
                Some(id)
            );
            assert_ne!(
                tree.semantic_action_target_at(outside, &SemanticAction::Activate),
                Some(id)
            );
        }
    }
}

#[test]
fn mounted_wheel_exposes_projected_coordinates_to_public_geometry_queries() {
    use incular_core::{Matrix4, Point64};
    use incular_widgets::{FixedExtentScrollController, WheelProjection, internal::TreeError};

    let fixed = FixedExtentScrollController::with_item_extent(10, 100.);
    let rows = (0..20_u64)
        .map(|index| {
            Widget::from(ColoredBox::new(Color::WHITE, SizedBox::square(100.))).with_key(index)
        })
        .collect();
    let mut wheel =
        ListWheelScrollView::new(fixed.controller(), 100., WheelChildDelegate::children(rows));
    wheel
        .viewport_mut()
        .set_projection(WheelProjection::new(2., 0.003, 0.15, 1.));
    let scene = Directionality::new(
        TextDirection::Ltr,
        Widget::from(wheel).with_key("wheel viewport"),
    );
    let mut runtime = Runtime::new(scene.into()).unwrap();
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    let tree = runtime.tree();
    let viewport = tree.element_with_key(&"wheel viewport".into()).unwrap();
    let viewport_render = tree.render_id(viewport).unwrap();
    let viewport_address = tree.element_address(viewport);
    let samples: [[f32; 6]; 7] = [
        [
            333.185_24, 39.163_35, 376.684_2, 58.289_52, 425.778_32, 79.875_84,
        ],
        [
            340.352_3, 82.562_1, 388.249_18, 114.882_97, 440.794_46, 150.340_59,
        ],
        [
            346.451_9, 154.347_56, 396.805_82, 198.584_41, 449.779_48, 245.122_76,
        ],
        [350., 250., 400., 300., 450., 350.],
        [
            349.909_2, 354.877_23, 396.805_82, 401.415_6, 441.383_2, 445.652_44,
        ],
        [
            346.209_5, 449.659_42, 388.249_18, 485.117_03, 426.569_9, 517.437_9,
        ],
        [
            340.026_37, 520.124_15, 376.684_2, 541.710_5, 409.164_18, 560.836_7,
        ],
    ];
    for (index, [x1, y1, cx, cy, x2, y2]) in samples.into_iter().enumerate() {
        let row = tree.element_with_key(&((7 + index) as u64).into()).unwrap();
        let render = tree.render_id(row).unwrap();
        let viewport_matrix = tree.element_paint_matrix_to(row, viewport_address).unwrap();
        let (view_matrix, size) = tree.element_paint_geometry(row).unwrap();
        assert_eq!(size, Size::new(100., 100.));
        let mut hop = Matrix4::IDENTITY;
        assert!(tree.apply_child_paint_transform(viewport_render, render, &mut hop));
        for (local, expected) in [
            (Offset::ZERO, Offset::new(x1, y1)),
            (Offset::new(50., 50.), Offset::new(cx, cy)),
            (Offset::new(100., 100.), Offset::new(x2, y2)),
        ] {
            for matrix in [hop, viewport_matrix, view_matrix] {
                let point =
                    matrix.transform_point(Point64::new(f64::from(local.x), f64::from(local.y)));
                close(Offset::new(point.x as f32, point.y as f32), expected);
            }
            close(
                tree.element_local_to_global(row, local, None).unwrap(),
                expected,
            );
            close(
                tree.element_global_to_local(row, expected, viewport_address)
                    .unwrap(),
                local,
            );
        }
        if index != 3 {
            assert!(matches!(
                tree.element_transform_to(row, viewport_address),
                Err(TreeError::NonAffineElementTransform)
            ));
        }
    }
}
