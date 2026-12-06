use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_config::{Alignment, Constraints};
use incular_core::{Matrix4, Offset, PointerDeviceKind, PointerPhase, Size, time::Instant};
use incular_runtime::{Runtime, TextShortcutPlatform};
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

#[test]
fn changing_the_perspective_does_not_detach_the_primary_focus() {
    use incular_widgets::{Focus, FocusNode, Widget};

    let focus = FocusNode::new();
    let target = Widget::from(Focus::new(SizedBox::square(100.)).node(focus.clone()))
        .with_key("focus perspective");
    let scene = |coefficient| {
        let mut matrix = *Matrix4::IDENTITY.columns();
        matrix[7] = coefficient;
        let transform =
            Transform::from_matrix4(Matrix4::from_columns(matrix), target.clone()).unwrap();
        Widget::from(Align::new(Alignment::TOP_LEFT, transform))
    };
    let mut runtime = Runtime::new(scene(0.01)).unwrap();
    let view = Constraints::tight(Size::new(800., 600.));
    runtime.run_frame(view).unwrap();
    focus.request_focus();
    runtime.run_frame(view).unwrap();
    assert!(focus.has_primary_focus());
    let root = runtime.tree().root().unwrap();
    let owner = runtime.focused_element();
    assert!(owner.is_some());
    assert_eq!(focus.rect().size.width, 50.);

    runtime.schedule_update(root, scene(0.02)).unwrap();
    runtime.run_frame(view).unwrap();
    assert!(focus.has_primary_focus());
    assert_eq!(runtime.focused_element(), owner);
    assert!((focus.rect().size.width - 100. / 3.).abs() < 0.001);
}

fn drag_over_read_only_text(
    coefficient: f64,
    nested: bool,
) -> Option<incular_widgets::SelectionAreaController> {
    use incular_config::{Alignment, TextDirection};
    use incular_core::{
        Matrix4, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase, time::Instant,
    };
    use incular_text::{TextStyle, register_application_font_as};
    use incular_widgets::{
        Align, RawPointerEvent, SelectableRegion, SelectionAreaController, SelectionContainer,
        Text, Transform, Widget,
    };

    const FAMILY: &str = "Pinned projected selection Ahem";
    let ahem = std::env::var_os("INCULAR_FLUTTER_AHEM_PATH")?;
    register_application_font_as(FAMILY, std::fs::read(ahem).expect("read pinned Ahem"));
    let selection = SelectionAreaController::new();
    let leaf = Text::new("abcdefghij")
        .text_direction(TextDirection::Ltr)
        .style(TextStyle::new().font_family(FAMILY).font_size(14.));
    let mut matrix = *Matrix4::IDENTITY.columns();
    matrix[7] = coefficient;
    let projected = Transform::from_matrix4(Matrix4::from_columns(matrix), leaf).unwrap();
    let inner = SelectionAreaController::new();
    let child = if nested {
        Widget::from(SelectionContainer::with_controller(
            inner.clone(),
            projected,
        ))
    } else {
        projected.into()
    };
    let region = SelectableRegion::new(child).controller(selection.clone());
    let mut runtime = Runtime::new(Align::new(Alignment::TOP_LEFT, region).into()).unwrap();
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Linux);
    let start = Instant::now();
    let view = Constraints::tight(Size::new(800., 600.));
    runtime.run_frame_at(view, start).unwrap();

    let divisor = 1. + 12. * coefficient as f32;
    for (index, (phase, x)) in [
        (PointerPhase::Down, 28.),
        (PointerPhase::Move, 56.),
        (PointerPhase::Move, 84.),
        (PointerPhase::Up, 84.),
    ]
    .into_iter()
    .enumerate()
    {
        let now = start + std::time::Duration::from_millis(16 * (index as u64 + 1));
        let _ = runtime.handle_raw_pointer_event(
            RawPointerEvent::new(
                1,
                0,
                PointerDeviceKind::Mouse,
                if phase == PointerPhase::Up {
                    0
                } else {
                    PRIMARY_POINTER_BUTTON
                },
                Offset::new(x / divisor, 12. / divisor),
                phase,
                now,
            )
            .with_button((phase != PointerPhase::Move).then_some(PRIMARY_POINTER_BUTTON)),
        );
        runtime.run_frame_at(view, now).unwrap();
    }
    assert_eq!(selection.selected_text(), "cdef");
    Some(if nested { inner } else { selection })
}

#[test]
fn a_projective_mouse_drag_selects_the_painted_read_only_text() {
    let _ = drag_over_read_only_text(0.01, false);
}

#[test]
fn a_nested_selection_controller_exposes_geometry_in_the_painted_plane() {
    for coefficient in [0.0, 0.01] {
        let Some(selection) = drag_over_read_only_text(coefficient, true) else {
            return;
        };
        assert_eq!(selection.selected_text(), "cdef");
        let geometry = selection.selection_geometry();
        let start = geometry.start_selection_point.unwrap();
        let end = geometry.end_selection_point.unwrap();
        let [rect] = geometry.selection_rects.as_slice() else {
            panic!("expected one selected rectangle, got {geometry:?}");
        };
        let divisor = 1. + 14. * coefficient as f32;
        for (actual, expected) in [
            (rect.origin.x, 28. / divisor),
            (rect.origin.y, 0.),
            (rect.origin.x + rect.size.width, 84.),
            (rect.origin.y + rect.size.height, 14. / divisor),
            (start.local_position.x, 28. / divisor),
            (start.local_position.y, 14. / divisor),
            (end.local_position.x, 84. / divisor),
            (end.local_position.y, 14. / divisor),
            (start.line_height, 14.),
            (end.line_height, 14.),
        ] {
            assert!(
                (actual - expected).abs() < 0.001,
                "{coefficient}: {actual} != {expected}"
            );
        }
    }
}
