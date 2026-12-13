use incular_config::{Constraints, TextDirection};
use incular_core::{
    Code, Color, InputEvent, KeyboardEvent, KeyboardKey, NamedKey, Offset, Rect, Size,
};
use incular_rendering::{DisplayList, PaintCommand};
use incular_runtime::Runtime;
use incular_text::{TextAffinity, TextAlign, TextEditingController, TextSelection, TextStyle};
use incular_widgets::{EditableText, Padding};

const CURSOR: Color = Color::rgba(255, 0, 0, 255);

fn painted_caret(list: &DisplayList) -> Rect {
    list.expanded()
        .commands()
        .iter()
        .find_map(|command| match command {
            PaintCommand::Rect {
                rect,
                color: CURSOR,
            } => Some(*rect),
            _ => None,
        })
        .expect("shown focused caret")
}

fn centered_multiline_editor(controller: &TextEditingController, font_size: f32) -> EditableText {
    EditableText::new(controller.clone())
        .autofocus(true)
        .text_direction(TextDirection::Ltr)
        .text_align(TextAlign::Center)
        .style(
            TextStyle::new()
                .font_size(font_size)
                .line_height_multiplier(1.),
        )
        .max_lines(None)
        .cursor_color(CURSOR)
}

#[test]
fn caret_rect_keeps_its_height_and_top_while_deleting_to_empty() {
    let controller = TextEditingController::with_text("12");
    controller.set_selection(TextSelection::collapsed(2));
    let field = centered_multiline_editor(&controller, 20.);
    let mut runtime = Runtime::new(Padding::all(8., field).into()).unwrap();
    runtime.set_debug_deterministic_cursor(true);
    let view = Constraints::tight(Size::new(800., 120.));
    runtime.run_frame(view).unwrap();
    let id = runtime.focused_element().unwrap();
    let local = |runtime: &Runtime, pos| {
        runtime
            .tree()
            .editable_local_caret_rect(id, pos, TextAffinity::Downstream)
            .unwrap()
    };
    let initial = local(&runtime, 2);
    assert_eq!(initial.origin.y, 0.);
    for len in [1, 0, 0] {
        let key = KeyboardKey::Named(NamedKey::Backspace);
        let _ = runtime.handle_input(InputEvent::Key(KeyboardEvent::key_down(
            key.clone(),
            Code::Backspace,
        )));
        let _ = runtime.handle_input(InputEvent::Key(KeyboardEvent::key_up(key, Code::Backspace)));
        let (frame, _) = runtime.run_frame(view).unwrap();
        assert_eq!(controller.text().len(), len);
        let current = local(&runtime, len);
        assert_eq!(current.size, initial.size);
        assert_eq!(current.origin.y, initial.origin.y);
        assert!(current.origin.x < initial.origin.x);
        assert_eq!(painted_caret(&frame), current);
        let global = runtime
            .tree()
            .text_field_offset_rect(id, len, TextAffinity::Downstream)
            .unwrap();
        assert_eq!(global.origin, current.origin + Offset::new(8., 8.));
    }
    assert!(controller.text().is_empty());
}

#[test]
fn centered_multiline_caret_at_many_trailing_spaces_stays_inside_the_editor() {
    let text = format!("test{}", " ".repeat(1000));
    let controller = TextEditingController::with_text(text.clone());
    controller
        .set_selection_with_affinity(TextSelection::collapsed(text.len()), TextAffinity::Upstream);
    let field = centered_multiline_editor(&controller, 17.)
        .cursor_width(13.)
        .cursor_height(Some(17.));
    let mut runtime = Runtime::new(field.into()).unwrap();
    runtime.set_debug_deterministic_cursor(true);
    let (frame, _) = runtime
        .run_frame(Constraints::tight(Size::new(800., 120.)))
        .unwrap();
    let expected = Rect::from_origin_size(Offset::new(786., 0.), Size::new(13., 17.));
    assert_eq!(painted_caret(&frame), expected);
    let id = runtime.focused_element().unwrap();
    let caret = runtime
        .tree()
        .editable_local_caret_rect(id, text.len(), TextAffinity::Upstream);
    assert_eq!(caret, Some(expected));
}

#[test]
fn painted_and_ime_carets_follow_the_writing_run_on_each_side_of_a_bidi_boundary() {
    use incular_config::{Alignment, TargetPlatform};
    use incular_text::{TextRange, register_application_font_as};
    use incular_widgets::Align;

    let Some(font) = std::env::var_os("INCULAR_FLUTTER_BIDI_HIT_FONT_PATH") else {
        return;
    };
    const FONT: &str = "FlutterTest painted bidi editor";
    register_application_font_as(FONT, std::fs::read(font).unwrap());
    const TEXT: &str = "ABCאבגDEF";
    let indices: Vec<_> = TEXT.char_indices().map(|(index, _)| index).collect();
    for direction in [TextDirection::Ltr, TextDirection::Rtl] {
        for width in [1., 2., 5.] {
            let controller = TextEditingController::with_text(TEXT);
            controller.set_selection(TextSelection::collapsed(1));
            let field = EditableText::new(controller.clone())
                .autofocus(true)
                .text_direction(direction)
                .style(TextStyle::new().font_family(FONT).font_size(14.))
                .cursor_color(CURSOR)
                .cursor_width(width);
            let mut runtime = Runtime::new(Align::new(Alignment::TOP_LEFT, field).into()).unwrap();
            runtime.set_text_target_platform(TargetPlatform::Ios);
            runtime.set_debug_deterministic_cursor(true);
            let view = Constraints::tight(Size::new(800., 120.));
            runtime.run_frame(view).unwrap();
            let editor = runtime.focused_element().unwrap();
            for (index, affinity, glyph, leading, rtl) in [
                (1, TextAffinity::Downstream, 1, true, false),
                (3, TextAffinity::Upstream, 2, false, false),
                (3, TextAffinity::Downstream, 3, true, true),
                (4, TextAffinity::Upstream, 3, false, true),
                (4, TextAffinity::Downstream, 4, true, true),
            ] {
                let byte = indices[index];
                controller.set_selection_with_affinity(TextSelection::collapsed(byte), affinity);
                let (frame, _) = runtime.run_frame(view).unwrap();
                let tree = runtime.tree();
                let bounds = tree
                    .editable_composing_rect(
                        editor,
                        TextRange::new(indices[glyph], indices[glyph + 1]),
                    )
                    .unwrap();
                let edge = bounds.origin.x
                    + if leading == rtl {
                        bounds.size.width
                    } else {
                        0.
                    };
                let x = edge - if rtl { width } else { 0. };
                let expected = Rect::from_origin_size(Offset::new(x, -1.), Size::new(width, 16.));
                assert_eq!(
                    tree.editable_local_caret_rect(editor, byte, affinity),
                    Some(expected)
                );
                assert_eq!(
                    painted_caret(&frame),
                    expected,
                    "{direction:?} {width} {index} {affinity:?}"
                );
                if affinity == TextAffinity::Downstream {
                    assert_eq!(
                        tree.text_field_ime_snapshot(editor, false)
                            .unwrap()
                            .caret_rect,
                        expected
                    );
                }
                let marker = tree.text_field_offset_rect(editor, byte, affinity).unwrap();
                assert_eq!(
                    marker.origin.x, edge,
                    "position/selection geometry keeps the logical edge"
                );
            }
        }
    }
}

#[test]
fn downstream_terminal_caret_uses_paragraph_end_but_upstream_uses_the_last_run() {
    use incular_config::{Alignment, TargetPlatform};
    use incular_text::register_application_font_as;
    use incular_widgets::Align;

    let Some(font) = std::env::var_os("INCULAR_FLUTTER_BIDI_HIT_FONT_PATH") else {
        return;
    };
    const FONT: &str = "FlutterTest terminal bidi editor";
    register_application_font_as(FONT, std::fs::read(font).unwrap());
    for (direction, text, downstream, upstream) in [
        (TextDirection::Ltr, "ABCאבג", 84., 40.),
        (TextDirection::Rtl, "אבגABC", 711., 755.),
        (TextDirection::Rtl, "אבגABC ", 697., 697.),
        (TextDirection::Rtl, "אבגדה ", 711., 711.),
    ] {
        let controller = TextEditingController::with_text(text);
        controller.set_selection(TextSelection::collapsed(text.len()));
        let field = EditableText::new(controller.clone())
            .autofocus(true)
            .text_direction(direction)
            .style(TextStyle::new().font_family(FONT).font_size(14.))
            .cursor_color(CURSOR);
        let mut runtime = Runtime::new(Align::new(Alignment::TOP_LEFT, field).into()).unwrap();
        runtime.set_text_target_platform(TargetPlatform::Ios);
        runtime.set_debug_deterministic_cursor(true);
        let view = Constraints::tight(Size::new(800., 120.));
        for (affinity, x) in [
            (TextAffinity::Downstream, downstream),
            (TextAffinity::Upstream, upstream),
        ] {
            controller.set_selection_with_affinity(TextSelection::collapsed(text.len()), affinity);
            let (frame, _) = runtime.run_frame(view).unwrap();
            let id = runtime.focused_element().unwrap();
            let tree = runtime.tree();
            let expected = Rect::from_origin_size(Offset::new(x, -1.), Size::new(2., 16.));
            assert_eq!(
                tree.editable_local_caret_rect(id, text.len(), affinity),
                Some(expected),
                "{direction:?} {text:?} {affinity:?}"
            );
            assert_eq!(painted_caret(&frame), expected);
        }
    }
}

#[test]
fn narrow_rtl_editor_reveals_the_same_focused_caret_at_each_end() {
    verify_narrow_rtl_reveal(true);
}

#[test]
fn narrow_rtl_editor_without_an_explicit_controller_reveals_at_both_ends() {
    verify_narrow_rtl_reveal(false);
}

fn verify_narrow_rtl_reveal(use_controller: bool) {
    use incular_config::{Alignment, TargetPlatform};
    use incular_text::register_application_font_as;
    use incular_widgets::{Align, Widget};
    use serde_json::json;

    let Some(font) = std::env::var_os("INCULAR_FLUTTER_BIDI_HIT_FONT_PATH") else {
        return;
    };
    const FONT: &str = "FlutterTest narrow RTL editor";
    register_application_font_as(FONT, std::fs::read(font).unwrap());
    const TEXT: &str = "אבגדהואבגדהו";
    let controller = TextEditingController::with_text(TEXT);
    controller.set_selection(TextSelection::collapsed(0));
    let scroll = incular_scroll::ScrollController::new();
    let editor = |attachment: Option<incular_scroll::ScrollController>| {
        let field = EditableText::new(controller.clone())
            .autofocus(true)
            .text_direction(TextDirection::Rtl)
            .style(TextStyle::new().font_family(FONT).font_size(14.))
            .cursor_color(CURSOR);
        let field = if let Some(attachment) = attachment {
            field.scroll_controller(attachment)
        } else {
            field
        };
        Widget::from(Align::new(Alignment::TOP_LEFT, field))
    };
    let mut runtime = Runtime::new(editor(use_controller.then(|| scroll.clone()))).unwrap();
    runtime.set_text_target_platform(TargetPlatform::Ios);
    runtime.set_debug_deterministic_cursor(true);
    let view = |width| Constraints::tight(Size::new(width, 120.));
    runtime.run_frame(view(60.)).unwrap();
    let id = runtime.focused_element().unwrap();
    let client = runtime.flutter_text_input_configuration().unwrap().0;
    let utf16_end = TEXT.encode_utf16().count();
    for (width, sent, byte, x, pixels) in [
        (60., 0, 0, 58., 108.),
        (60., utf16_end, TEXT.len(), 0., 0.),
        (41., utf16_end, TEXT.len(), 0., 0.),
        (41., 0, 0, 39., 127.),
    ] {
        runtime.run_frame(view(width)).unwrap();
        let packet = serde_json::to_vec(&json!({
            "method": "TextInputClient.updateEditingState",
            "args": [client.get(), {"text": TEXT, "selectionBase": sent, "selectionExtent": sent}],
        }))
        .unwrap();
        assert_eq!(
            runtime
                .handle_flutter_text_input_editing_call(&packet)
                .unwrap(),
            Some(true)
        );
        runtime.run_frame(view(width)).unwrap();
        runtime
            .tree_mut()
            .text_field_bring_position_into_view(id, byte, TextAffinity::Downstream);
        let (frame, _) = runtime.run_frame(view(width)).unwrap();
        assert_eq!(runtime.focused_element(), Some(id));
        assert_eq!(
            runtime.flutter_text_input_configuration().unwrap().0,
            client
        );
        assert_eq!(controller.selection(), TextSelection::collapsed(byte));
        let caret = runtime
            .tree()
            .editable_local_caret_rect(id, byte, TextAffinity::Downstream)
            .unwrap();
        assert_eq!(
            caret,
            Rect::from_origin_size(Offset::new(x, -1.), Size::new(2., 16.)),
            "width {width} at UTF-8 byte {byte}"
        );
        if use_controller {
            assert_eq!(scroll.offset(), pixels);
        }
        assert_eq!(painted_caret(&frame), caret);
    }
    if use_controller {
        let position = |runtime: &Runtime| {
            runtime
                .tree()
                .editable_local_caret_rect(id, 0, TextAffinity::Downstream)
                .unwrap()
                .origin
                .x
        };
        assert!(scroll.jump_to(100.));
        runtime.run_frame(view(41.)).unwrap();
        assert_eq!(scroll.offset(), 100.);
        assert_eq!(position(&runtime), 66.);
        let replacement = incular_scroll::ScrollController::new().with_initial_scroll_offset(17.);
        let root = runtime.tree().root().unwrap();
        for attachment in [Some(replacement.clone()), None, Some(scroll.clone())] {
            runtime
                .schedule_update(root, editor(attachment.clone()))
                .unwrap();
            runtime.run_frame(view(41.)).unwrap();
            assert_eq!(position(&runtime), 66.);
            assert_eq!(runtime.focused_element(), Some(id));
            assert_eq!(
                runtime.flutter_text_input_configuration().unwrap().0,
                client
            );
            assert_eq!(scroll.has_clients(), attachment.as_ref() == Some(&scroll));
            assert_eq!(
                replacement.has_clients(),
                attachment.as_ref() == Some(&replacement)
            );
            if let Some(attached) = attachment {
                assert_eq!(
                    attached.offset(),
                    100.,
                    "handoff must retain the live pixels"
                );
            }
        }
        assert!(runtime.tree_mut().text_field_bring_position_into_view(
            id,
            0,
            TextAffinity::Downstream
        ));
        runtime.run_frame(view(41.)).unwrap();
        assert_eq!(scroll.offset(), 127.);
        assert_eq!(position(&runtime), 39.);
        assert_eq!(runtime.focused_element(), Some(id));
        assert_eq!(
            runtime.flutter_text_input_configuration().unwrap().0,
            client
        );
    }
}

#[test]
fn a_host_edit_reveals_a_hidden_rtl_caret_without_painting_it() {
    use incular_config::{Alignment, TargetPlatform};
    use incular_text::register_application_font_as;
    use incular_widgets::Align;
    use serde_json::json;

    let Some(font) = std::env::var_os("INCULAR_FLUTTER_BIDI_HIT_FONT_PATH") else {
        return;
    };
    const FONT: &str = "FlutterTest hidden RTL caret";
    const INITIAL: &str = "אבגדהואבגדהו";
    const EDITED: &str = "אבגדהואבגדהוא";
    register_application_font_as(FONT, std::fs::read(font).unwrap());
    for show in [false, true] {
        let controller = TextEditingController::with_text(INITIAL);
        controller.set_selection(TextSelection::collapsed(INITIAL.len()));
        let scroll = incular_scroll::ScrollController::new();
        let field = EditableText::new(controller.clone())
            .autofocus(true)
            .text_direction(TextDirection::Rtl)
            .style(TextStyle::new().font_family(FONT).font_size(14.))
            .cursor_color(CURSOR)
            .show_cursor(show)
            .scroll_controller(scroll.clone());
        let mut runtime = Runtime::new(Align::new(Alignment::TOP_LEFT, field).into()).unwrap();
        runtime.set_text_target_platform(TargetPlatform::Ios);
        runtime.set_debug_deterministic_cursor(true);
        let view = Constraints::tight(Size::new(60., 120.));
        runtime.run_frame(view).unwrap();
        let id = runtime.focused_element().unwrap();
        let client = runtime.flutter_text_input_configuration().unwrap().0;
        runtime.tree_mut().text_field_bring_position_into_view(
            id,
            INITIAL.len(),
            TextAffinity::Downstream,
        );
        runtime.run_frame(view).unwrap();
        assert_eq!(scroll.offset(), 0.);
        let packet = serde_json::to_vec(&json!({
            "method": "TextInputClient.updateEditingState",
            "args": [client.get(), {"text": EDITED, "selectionBase": 0, "selectionExtent": 0}],
        }))
        .unwrap();
        assert_eq!(
            runtime
                .handle_flutter_text_input_editing_call(&packet)
                .unwrap(),
            Some(true)
        );
        let (frame, _) = runtime.run_frame(view).unwrap();
        assert_eq!(controller.text(), EDITED);
        assert_eq!(controller.selection(), TextSelection::collapsed(0));
        assert_eq!(runtime.focused_element(), Some(id));
        assert_eq!(
            runtime.flutter_text_input_configuration().unwrap().0,
            client
        );
        assert_eq!(
            scroll.offset(),
            122.,
            "a cursor's visibility must not change its reveal"
        );
        let caret = runtime
            .tree()
            .editable_local_caret_rect(id, 0, TextAffinity::Downstream)
            .unwrap();
        assert_eq!(
            caret,
            Rect::from_origin_size(Offset::new(58., -1.), Size::new(2., 16.))
        );
        if show {
            assert_eq!(painted_caret(&frame), caret);
        } else {
            assert!(
                !frame
                    .commands()
                    .iter()
                    .any(|command| matches!(command, PaintCommand::Rect { color: CURSOR, .. }))
            );
        }
    }
}
