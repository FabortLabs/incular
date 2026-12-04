use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_config::{Alignment, Constraints};
use incular_core::{Matrix4, Offset, PointerDeviceKind, PointerPhase, Size, time::Instant};
use incular_runtime::Runtime;
use incular_widgets::{
    Align, MouseCursor, MouseRegion, MouseTrackerAnnotation, RawPointerEvent, SizedBox, Transform,
};

#[test]
fn projective_enter_hover_and_exit_use_the_retained_inverse_coordinates() {
    let received = Rc::new(RefCell::new(Vec::<RawPointerEvent>::new()));
    let record = || {
        let received = received.clone();
        move |event| received.borrow_mut().push(event)
    };
    let annotation = MouseTrackerAnnotation::new()
        .on_enter(record())
        .on_exit(record())
        .cursor(MouseCursor::Grab);
    let child = MouseRegion::new(SizedBox::square(100.))
        .on_hover(record())
        .with_annotation(&annotation);
    let mut columns = *Matrix4::IDENTITY.columns();
    columns[7] = 0.01;
    let transformed = Transform::from_matrix4(Matrix4::from_columns(columns), child).unwrap();
    let mut runtime = Runtime::new(Align::new(Alignment::TOP_LEFT, transformed).into()).unwrap();
    let now = Instant::now();
    runtime
        .run_frame_at(Constraints::tight(Size::new(800., 600.)), now)
        .unwrap();
    let points = [
        Offset::new(140., 20.),
        Offset::new(20., 20.),
        Offset::new(30., 30.),
        Offset::new(80., 60.),
    ];
    let mut previous = points[0];
    for (index, point) in points.into_iter().enumerate() {
        let stamp = now + Duration::from_millis((index + 1) as u64 * 16);
        let event = RawPointerEvent::new(
            0,
            1,
            PointerDeviceKind::Mouse,
            0,
            point,
            PointerPhase::Move,
            stamp,
        )
        .with_global_motion(stamp, point, point - previous);
        let _ = runtime.handle_raw_pointer_event(event);
        let expected = if index == 1 || index == 2 {
            MouseCursor::Grab
        } else {
            MouseCursor::Basic
        };
        assert_eq!(runtime.effective_mouse_cursor(), expected);
        previous = point;
    }
    let output = received.borrow();
    let [enter, first, second, exit] = &output[..] else {
        panic!("expected one enter, two hovers and one exit")
    };
    let near = |actual: Offset, expected: Offset| {
        assert!(
            (actual.x - expected.x).abs() < 0.00002 && (actual.y - expected.y).abs() < 0.00002,
            "{actual:?} != {expected:?}"
        );
    };
    assert_eq!(enter.phase, PointerPhase::Enter);
    assert_eq!(enter.position, points[1]);
    near(enter.local_position, Offset::new(25., 25.));
    near(first.local_position, Offset::new(25., 25.));
    let projected = Offset::new(300. / 7., 300. / 7.);
    near(second.local_position, projected);
    near(second.local_delta, projected - Offset::new(25., 25.));
    assert_eq!(second.delta, Offset::new(10., 10.));
    assert_eq!(exit.phase, PointerPhase::Exit);
    assert_eq!(exit.position, points[3]);
    near(exit.local_position, Offset::new(200., 150.));
}

#[test]
fn semantic_bounds_follow_perspective_even_with_pointer_transform_disabled() {
    use incular_core::{Color, Rect};
    use incular_semantics::SemanticAction;
    use incular_widgets::{Semantics, Widget};

    for transform_hit_tests in [false, true] {
        let child = Widget::from(
            Semantics::new(Widget::box_(Size::new(100., 100.), Color::WHITE))
                .container(true)
                .label("projected control")
                .on_tap(|| {}),
        )
        .with_key("projected control");
        let scene = |perspective| {
            let mut columns = *Matrix4::IDENTITY.columns();
            columns[7] = perspective;
            let transform = Transform::from_matrix4(Matrix4::from_columns(columns), child.clone())
                .unwrap()
                .transform_hit_tests(transform_hit_tests);
            Widget::from(Align::new(Alignment::TOP_LEFT, transform))
        };
        let mut runtime = Runtime::new(scene(0.01)).unwrap();
        let bounds = Constraints::tight(Size::new(800., 600.));
        runtime.run_frame(bounds).unwrap();
        let tree = runtime.tree();
        let cell = tree.element_with_key(&"projected control".into()).unwrap();
        let visual = Rect::from_origin_size(Offset::ZERO, Size::new(100., 50.));
        assert_eq!(tree.element_layout_size(cell), Some(Size::new(100., 100.)));
        assert_eq!(tree.element_bounds(cell), Some(visual));
        let (id, node) = tree
            .semantics()
            .iter()
            .find(|(_, node)| node.label.as_deref() == Some("projected control"))
            .unwrap();
        assert_eq!(node.bounds, visual);
        assert_eq!(
            tree.semantic_action_target_at(Offset::new(45., 30.), &SemanticAction::Activate),
            Some(id),
        );
        assert_eq!(
            tree.semantic_action_target_at(Offset::new(80., 40.), &SemanticAction::Activate),
            None,
        );

        let root = tree.root().unwrap();
        runtime.schedule_update(root, scene(0.02)).unwrap();
        runtime.run_frame(bounds).unwrap();
        let tree = runtime.tree();
        let geometry = tree.semantics().node(id).unwrap().bounds;
        assert_eq!(
            tree.element_with_key(&"projected control".into()),
            Some(cell)
        );
        assert_eq!(tree.element_bounds(cell), Some(geometry));
        assert!((geometry.size.height - 100. / 3.).abs() < 0.001);
        assert_eq!(
            tree.semantic_action_target_at(Offset::new(45., 30.), &SemanticAction::Activate),
            None,
        );
    }
}
