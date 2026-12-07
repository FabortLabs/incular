use std::time::Duration;

use incular_config::{Alignment, Constraints, TextDirection};
use incular_core::{
    InputEvent, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase,
    PointerSampleMetadata, Size, time::Instant,
};
use incular_runtime::{Runtime, TextShortcutPlatform};
use incular_text::{TextAlign, TextEditingController, TextSelection, TextStyle};
use incular_widgets::{Align, EditableText, FocusNode, SelectionHandleType, SizedBox};

#[test]
fn right_aligned_overflowing_editor_selects_the_visible_first_word_and_places_both_handles() {
    let controller = TextEditingController::with_text("XXXXX          XXXXX");
    let focus = FocusNode::new();
    let mut style = TextStyle::new().font_size(14.);
    let pinned_font = std::env::var_os("INCULAR_FLUTTER_AHEM_PATH");
    if let Some(path) = &pinned_font {
        let family = "Right aligned selection probe Ahem";
        incular_text::register_application_font_as(family, std::fs::read(path).unwrap());
        style = style.font_family(family);
    }
    let editor = EditableText::new(controller.clone())
        .focus_node(focus.clone())
        .text_direction(TextDirection::Ltr)
        .text_align(TextAlign::Right)
        .style(style)
        .selection_handles_builder(|_, _| SizedBox::square(10.).into());
    let mut runtime = Runtime::new(
        Align::new(
            Alignment::TOP_LEFT,
            SizedBox::new().width(100.).child(editor),
        )
        .into(),
    )
    .unwrap();
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Android);
    let constraints = Constraints::tight(Size::new(800., 600.));
    let at = Instant::now();
    let scene = |runtime: &mut Runtime, ms| {
        runtime
            .run_frame_at(constraints, at + Duration::from_millis(ms))
            .unwrap();
    };
    let event = |runtime: &mut Runtime, phase, ms| {
        let _ = runtime.handle_input_at(
            InputEvent::PointerWithMetadata {
                pointer: 1,
                device: 2,
                kind: PointerDeviceKind::Touch,
                buttons: if phase == PointerPhase::Down {
                    PRIMARY_POINTER_BUTTON
                } else {
                    0
                },
                button: Some(PRIMARY_POINTER_BUTTON),
                sample: PointerSampleMetadata::default(),
                phase,
                position: Offset::new(20., 10.),
            },
            at + Duration::from_millis(ms),
        );
    };
    scene(&mut runtime, 0);
    event(&mut runtime, PointerPhase::Down, 10);
    event(&mut runtime, PointerPhase::Up, 50);
    scene(&mut runtime, 50);
    assert!(focus.has_primary_focus());

    event(&mut runtime, PointerPhase::Down, 600);
    scene(&mut runtime, 1150);
    event(&mut runtime, PointerPhase::Up, 1151);
    scene(&mut runtime, 1151);
    assert_eq!(controller.selection(), TextSelection::new(0, 5));
    assert!(focus.has_primary_focus());
    let field = runtime.focused_element().unwrap();
    let handles = runtime
        .tree()
        .text_field_selection_handles(field)
        .unwrap()
        .handles()
        .unwrap();
    let end = handles
        .end
        .expect("a visible noncollapsed selection has two handles");
    assert_eq!(handles.start.handle_type, SelectionHandleType::Left);
    assert_eq!(end.handle_type, SelectionHandleType::Right);
    if pinned_font.is_some() {
        assert!((handles.start.anchor.x - 0.).abs() <= 0.01, "{handles:?}");
        assert!((end.anchor.x - 70.).abs() <= 0.01, "{handles:?}");
    } else {
        assert!(handles.start.anchor.x >= -0.5);
        assert!(end.anchor.x > handles.start.anchor.x && end.anchor.x < 100.);
    }
}

#[test]
fn editable_selection_handles_follow_projected_glyph_anchors() {
    assert_projected_editable_handles(0.01, TextSelection::new(2, 8));
}

#[test]
fn a_collapsed_handle_uses_the_projected_line_endpoint_not_the_caret_bounds_corner() {
    assert_projected_editable_handles(-0.01, TextSelection::collapsed(5));
}

fn assert_projected_editable_handles(perspective: f64, selection: TextSelection) {
    use incular_core::{Color, Matrix4};
    use incular_rendering::PaintCommand;
    use incular_widgets::{ColoredBox, Positioned, Transform, Widget};

    const START: Color = Color::rgba(255, 80, 45, 255);
    const END: Color = Color::rgba(44, 78, 230, 255);

    let Some(path) = std::env::var_os("INCULAR_FLUTTER_AHEM_PATH") else {
        return;
    };
    const FAMILY: &str = "Pinned editable projected handles";
    incular_text::register_application_font_as(FAMILY, std::fs::read(path).unwrap());
    let controller = TextEditingController::with_text("abcdefghij");
    controller.set_selection(selection);
    let focus = FocusNode::new();
    let editor = EditableText::new(controller.clone())
        .focus_node(focus.clone())
        .autofocus(true)
        .text_direction(TextDirection::Ltr)
        .style(TextStyle::new().font_family(FAMILY).font_size(14.))
        .show_selection_handles(true)
        .selection_handles_builder(|_, handles| {
            let part = |key, color, handle: incular_widgets::TextSelectionHandle| {
                Widget::from(
                    Positioned::new(ColoredBox::new(color, SizedBox::square(20.)))
                        .left(handle.anchor.x)
                        .top(handle.anchor.y),
                )
                .with_key(key)
            };
            let mut children = vec![part("editable start", START, handles.start)];
            if let Some(end) = handles.end {
                children.push(part("editable end", END, end));
            }
            incular_widgets::Stack::new(children)
                .alignment(Alignment::TOP_LEFT)
                .into()
        });
    let mut matrix = *Matrix4::IDENTITY.columns();
    matrix[7] = perspective;
    let transform = Transform::from_matrix4(
        Matrix4::from_columns(matrix),
        SizedBox::new().width(400.).child(editor),
    )
    .unwrap();
    let mut runtime = Runtime::new(Align::new(Alignment::TOP_LEFT, transform).into()).unwrap();
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Android);
    let view = Constraints::tight(Size::new(800., 600.));
    let start = Instant::now();
    for milliseconds in [0, 160] {
        runtime
            .run_frame_at(view, start + Duration::from_millis(milliseconds))
            .unwrap();
    }
    let (paint, _) = runtime
        .run_frame_at(view, start + Duration::from_millis(320))
        .unwrap();
    // Retained leaves record nested pictures; flatten them to read draw order.
    let paint = paint.expanded();
    assert!(focus.has_primary_focus());
    let field = runtime.focused_element().unwrap();
    let state = runtime.tree().text_field_selection_handles(field).unwrap();
    let handles = state.handles().expect("the editable handles are mounted");
    let editor_projection = paint
        .commands()
        .iter()
        .position(|command| matches!(command, PaintCommand::PushProjectiveTransform { .. }))
        .expect("the editor still paints through a projective layer");
    let projection_end = editor_projection
        + paint.commands()[editor_projection..]
            .iter()
            .position(|command| matches!(command, PaintCommand::PopEffect))
            .expect("the editor projection closes");
    let divisor = 1. + 14. * perspective as f32;
    let mut endpoints = vec![("editable start", START, handles.start, selection.start())];
    if selection.is_collapsed() {
        assert_eq!(handles.start.handle_type, SelectionHandleType::Collapsed);
        assert!(handles.end.is_none());
    } else {
        endpoints.push(("editable end", END, handles.end.unwrap(), selection.end()));
    }
    for (key, color, handle, offset) in endpoints {
        let x = 14. * offset as f32 / divisor;
        assert!((handle.anchor.x - x).abs() < 0.001, "{handle:?}");
        assert!(
            (handle.anchor.y - 14. / divisor).abs() < 0.001,
            "{handle:?}"
        );
        let tree = runtime.tree();
        let element = tree.element_with_key(&key.into()).unwrap();
        let painted = tree.element_bounds(element).unwrap().origin;
        assert!((painted.x - x).abs() < 0.001, "{key}: {painted:?}");
        assert!(
            (painted.y - 14. / divisor).abs() < 0.001,
            "{key}: {painted:?}"
        );

        let mut transforms = Vec::new();
        let mut draws = Vec::new();
        for (index, command) in paint.commands().iter().enumerate() {
            match command {
                PaintCommand::PushTransform { transform } => transforms.push(*transform),
                PaintCommand::PopTransform => {
                    transforms.pop().unwrap();
                }
                PaintCommand::Rect {
                    rect,
                    color: actual,
                } if *actual == color => {
                    assert!(
                        index > projection_end,
                        "{key} must paint above the projected editor"
                    );
                    let frame_rect = transforms
                        .iter()
                        .rev()
                        .fold(*rect, |rect, transform| transform.transform_rect_bbox(rect));
                    draws.push(frame_rect);
                }
                _ => {}
            }
        }
        assert_eq!(draws.len(), 1, "{key}: {draws:?}");
        assert!((draws[0].origin.x - x).abs() < 0.001, "{key}: {draws:?}");
        assert!(
            (draws[0].origin.y - 14. / divisor).abs() < 0.001,
            "{key}: {draws:?}"
        );
        assert_eq!(draws[0].size, Size::new(20., 20.));
    }
    assert_eq!(controller.selection(), selection);
}
