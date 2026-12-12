use incular_config::{Alignment, Constraints, TextDirection};
use incular_core::Size;
use incular_platform::{FlutterTextInputControls, TextInputClientId};
use incular_runtime::{Runtime, TextShortcutPlatform};
use incular_text::{TextAlign, TextEditingController, TextStyle};
use incular_widgets::{Align, ConstrainedBox, EditableText, FocusNode, Widget};
use serde_json::{Value, json};

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
}

fn show(runtime: &Runtime, controls: &mut FlutterTextInputControls) -> TextInputClientId {
    let (client, config) = runtime.flutter_text_input_configuration().unwrap();
    assert!(controls.attach_existing(client, config, |_| {}));
    assert!(runtime.show_flutter_text_input(client, controls).unwrap());
    client
}

fn selection_rects(controls: &mut FlutterTextInputControls) -> Vec<Value> {
    controls
        .take_platform_calls()
        .into_iter()
        .filter(|call| call.method == "TextInput.setSelectionRects")
        .map(|call| call.arguments)
        .collect()
}

#[test]
fn selection_rects_are_sent_once_per_ios_focus_connection() {
    let Some(font) = std::env::var_os("INCULAR_FLUTTER_TEST_FONT_PATH") else {
        return;
    };
    incular_text::register_application_font_as("ScribbleFlutterTest", std::fs::read(font).unwrap());
    let controller = TextEditingController::with_text("Text1");
    let focus = FocusNode::new();
    let editor = Widget::from(
        EditableText::new(controller)
            .focus_node(focus.clone())
            .text_direction(TextDirection::Ltr)
            .max_lines(None)
            .style(
                TextStyle::new()
                    .font_size(14.)
                    .font_family("ScribbleFlutterTest"),
            )
            .cursor_width(0.),
    );
    let mut runtime = Runtime::new(editor).unwrap();
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Ios);
    let mut controls = FlutterTextInputControls::new(false);
    frame(&mut runtime);
    assert!(runtime.flutter_text_input_configuration().is_none());
    assert!(
        !runtime
            .publish_flutter_text_input_rects(&mut controls)
            .unwrap()
    );
    assert!(selection_rects(&mut controls).is_empty());

    let expected = vec![json!([
        [0., 0., 14., 14., 0, 1],
        [14., 0., 14., 14., 1, 1],
        [28., 0., 14., 14., 2, 1],
        [42., 0., 14., 14., 3, 1],
        [56., 0., 14., 14., 4, 1]
    ])];
    focus.request_focus();
    frame(&mut runtime);
    let first_client = show(&runtime, &mut controls);
    assert_eq!(selection_rects(&mut controls), expected);
    frame(&mut runtime);
    assert!(
        !runtime
            .publish_flutter_text_input_rects(&mut controls)
            .unwrap()
    );
    assert!(selection_rects(&mut controls).is_empty());

    focus.unfocus();
    frame(&mut runtime);
    assert!(
        !runtime
            .publish_flutter_text_input_rects(&mut controls)
            .unwrap()
    );
    assert!(selection_rects(&mut controls).is_empty());
    assert!(controls.close(first_client));

    focus.request_focus();
    frame(&mut runtime);
    let second_client = show(&runtime, &mut controls);
    assert_ne!(first_client, second_client);
    assert_eq!(selection_rects(&mut controls), expected);
}

fn configured_editor(
    controller: &TextEditingController,
    focus: &FocusNode,
    size: (Option<f32>, Option<f32>),
    align: TextAlign,
    scroll: Option<f32>,
    enabled: bool,
) -> Widget {
    let field = EditableText::new(controller.clone())
        .focus_node(focus.clone())
        .text_direction(TextDirection::Ltr)
        .max_lines(None)
        .text_align(align)
        .style(
            TextStyle::new()
                .font_size(14.)
                .font_family("ScribbleFlutterTest"),
        )
        .cursor_width(0.)
        .stylus_handwriting_enabled(enabled)
        .fixed_scroll_offset(scroll)
        .allow_implicit_caret_scrolling(false);
    let constraints = Constraints::new(
        size.0.unwrap_or(0.),
        size.0.unwrap_or(f32::INFINITY),
        size.1.unwrap_or(0.),
        size.1.unwrap_or(f32::INFINITY),
    );
    Align::new(Alignment::CENTER, ConstrainedBox::new(constraints, field)).into()
}

fn register_test_font() -> bool {
    let Some(font) = std::env::var_os("INCULAR_FLUTTER_TEST_FONT_PATH") else {
        return false;
    };
    incular_text::register_application_font_as("ScribbleFlutterTest", std::fs::read(font).unwrap());
    true
}

fn horizontal(y: f32) -> Vec<Value> {
    vec![Value::Array(
        (0..5)
            .map(|i| json!([14. * i as f32, y, 14., 14., i, 1]))
            .collect(),
    )]
}

fn vertical(x: f32, y: f32, count: usize) -> Vec<Value> {
    vec![Value::Array(
        (0..count)
            .map(|i| json!([x, y + 14. * i as f32, 14., 14., i, 1]))
            .collect(),
    )]
}

#[test]
fn disabled_desktop_and_browser_editors_do_not_send_native_handwriting_rectangles() {
    for (platform, web_protocol, enabled) in [
        (TextShortcutPlatform::Ios, false, false),
        (TextShortcutPlatform::Ios, true, true),
        (TextShortcutPlatform::Android, false, true),
        (TextShortcutPlatform::MacOs, false, true),
    ] {
        let controller = TextEditingController::with_text("Text1");
        let focus = FocusNode::new();
        let editor = configured_editor(
            &controller,
            &focus,
            (None, None),
            TextAlign::Start,
            None,
            enabled,
        );
        let mut runtime = Runtime::new(editor).unwrap();
        runtime.set_text_shortcut_platform(platform);
        focus.request_focus();
        frame(&mut runtime);
        let mut controls = FlutterTextInputControls::new(web_protocol);
        show(&runtime, &mut controls);
        let calls = controls.take_platform_calls();
        assert!(calls.iter().any(|call| call.method == "TextInput.show"));
        assert!(
            !calls
                .iter()
                .any(|call| call.method == "TextInput.setSelectionRects")
        );
        frame(&mut runtime);
        assert!(
            !runtime
                .publish_flutter_text_input_rects(&mut controls)
                .unwrap()
        );
        assert!(selection_rects(&mut controls).is_empty());
    }
}

#[test]
fn rectangle_intersection_keeps_shapes_that_span_both_vertical_edges() {
    if !register_test_font() {
        return;
    }
    let controller = TextEditingController::with_text("Text1");
    let focus = FocusNode::new();
    let editor = configured_editor(
        &controller,
        &focus,
        (None, Some(13.)),
        TextAlign::Start,
        Some(0.5),
        true,
    );
    let mut runtime = Runtime::new(editor).unwrap();
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Ios);
    focus.request_focus();
    frame(&mut runtime);
    let mut controls = FlutterTextInputControls::new(false);
    show(&runtime, &mut controls);
    assert_eq!(selection_rects(&mut controls), horizontal(-0.5));
}

#[test]
fn resized_rewrapped_clipped_and_scrolled_editor_updates_the_same_client() {
    if register_test_font() {
        verify_resized_scribble_editor("ScribbleFlutterTest", false);
    }
}

#[test]
fn selection_rects_match_the_original_with_pinned_emoji_fallback_advances() {
    let Some(font) = std::env::var_os("INCULAR_FLUTTER_EMOJI_CARET_FONT_PATH") else {
        return;
    };
    const NAME: &str = "ScribbleFlutterTest pinned emoji fallback";
    incular_text::register_application_font_as(NAME, std::fs::read(font).unwrap());
    verify_resized_scribble_editor(NAME, true);
}

fn verify_resized_scribble_editor(font: &str, exact_fallback: bool) {
    let controller = TextEditingController::with_text("Text1");
    let focus = FocusNode::new();
    let scroller = incular_scroll::ScrollController::new();
    let editor = |width: Option<f32>, height: Option<f32>, align| {
        let field = EditableText::new(controller.clone())
            .focus_node(focus.clone())
            .text_direction(TextDirection::Ltr)
            .max_lines(None)
            .text_align(align)
            .style(TextStyle::new().font_size(14.).font_family(font))
            .cursor_width(0.)
            .scroll_controller(scroller.clone())
            .allow_implicit_caret_scrolling(false);
        let constraints = Constraints::new(
            width.unwrap_or(0.),
            width.unwrap_or(f32::INFINITY),
            height.unwrap_or(0.),
            height.unwrap_or(f32::INFINITY),
        );
        Align::new(Alignment::CENTER, ConstrainedBox::new(constraints, field)).into()
    };
    let mut runtime = Runtime::new(editor(None, None, TextAlign::Start)).unwrap();
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Ios);
    focus.request_focus();
    frame(&mut runtime);
    let mut controls = FlutterTextInputControls::new(false);
    let client = show(&runtime, &mut controls);
    assert_eq!(selection_rects(&mut controls), horizontal(0.));

    let publish = |runtime: &mut Runtime, controls: &mut FlutterTextInputControls, widget| {
        let root = runtime.tree().root().unwrap();
        runtime.schedule_update(root, widget).unwrap();
        frame(runtime);
        assert_eq!(
            runtime.flutter_text_input_configuration().unwrap().0,
            client
        );
        runtime.publish_flutter_text_input_rects(controls).unwrap();
        selection_rects(controls)
    };
    assert!(
        publish(
            &mut runtime,
            &mut controls,
            editor(None, None, TextAlign::Start)
        )
        .is_empty()
    );

    assert_eq!(
        publish(
            &mut runtime,
            &mut controls,
            editor(Some(20.), None, TextAlign::Start)
        ),
        vertical(0., 0., 5),
    );

    let text = "Text1👨‍👩‍👦";
    let end = text.encode_utf16().count();
    let packet = serde_json::to_vec(&json!({
        "method": "TextInputClient.updateEditingState",
        "args": [client.get(), {"text": text, "selectionBase": end, "selectionExtent": end}],
    }))
    .unwrap();
    assert_eq!(
        runtime
            .handle_flutter_text_input_editing_call(&packet)
            .unwrap(),
        Some(true)
    );
    assert_eq!(controller.text(), text);
    frame(&mut runtime);
    assert!(
        runtime
            .publish_flutter_text_input_rects(&mut controls)
            .unwrap()
    );
    let edited = selection_rects(&mut controls);
    assert_eq!(edited.len(), 1);
    let edited = edited[0].as_array().unwrap();
    let initial = vertical(0., 0., 5);
    assert_eq!(&edited[..5], initial[0].as_array().unwrap());
    assert_eq!(edited.len(), 6, "the family emoji is one grapheme");
    let family = edited[5].as_array().unwrap();
    assert_eq!(
        [&family[0], &family[1], &family[3]],
        [&json!(0.), &json!(70.), &json!(14.)]
    );
    assert_eq!(&family[4..], &[json!(5), json!(1)]);
    let width = family[2].as_f64().unwrap();
    if exact_fallback {
        assert_eq!(
            width, 42.,
            "same three missing-glyph advances as the pinned Flutter font"
        );
    } else {
        let field = runtime.focused_element().unwrap();
        let bounds = runtime
            .tree()
            .editable_composing_rect(field, incular_text::TextRange::new(5, text.len()))
            .unwrap();
        assert!(width > 0.);
        assert_eq!(
            width,
            f64::from(bounds.size.width),
            "the real host uses its own joined-glyph width"
        );
    }

    assert_eq!(
        publish(
            &mut runtime,
            &mut controls,
            editor(Some(20.), Some(45.), TextAlign::Start)
        ),
        vertical(0., 0., 4),
    );
    assert_eq!(
        publish(
            &mut runtime,
            &mut controls,
            editor(Some(20.), Some(45.), TextAlign::Right)
        ),
        vertical(5., 0., 4),
    );
    assert_eq!(scroller.offset(), 0.);
    assert!(scroller.jump_to(14.));
    frame(&mut runtime);
    assert_eq!(scroller.offset(), 14.);
    assert_eq!(
        runtime.flutter_text_input_configuration().unwrap().0,
        client
    );
    runtime
        .publish_flutter_text_input_rects(&mut controls)
        .unwrap();
    assert_eq!(selection_rects(&mut controls), vertical(5., -14., 5));
}

#[test]
fn scribble_waits_for_the_editors_touch_scroll_to_end_before_publishing_bounds() {
    verify_scribble_user_scroll_idle(false, false);
}

#[test]
fn scribble_waits_for_the_editors_touch_fling_to_settle_before_publishing_bounds() {
    verify_scribble_user_scroll_idle(true, false);
}

#[test]
fn a_controller_jump_during_an_editor_fling_wins_and_publishes_its_bounds() {
    verify_scribble_user_scroll_idle(true, true);
}

fn verify_scribble_user_scroll_idle(fling: bool, interrupt: bool) {
    use incular_core::{
        InputEvent, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase, PointerSampleMetadata,
    };
    use std::time::{Duration, Instant};

    if !register_test_font() {
        return;
    }
    let text = if fling {
        (0..80)
            .map(|i| format!("Text{i}"))
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        "Text1\nText2\nText3\nText4\nText5\nText6".to_owned()
    };
    let controller = TextEditingController::with_text(text);
    let focus = FocusNode::new();
    let scroll = interrupt.then(incular_scroll::ScrollController::default);
    let editor = if let Some(scroll) = scroll.as_ref() {
        Align::new(
            Alignment::CENTER,
            ConstrainedBox::new(
                Constraints::tight(Size::new(200., 50.)),
                EditableText::new(controller.clone())
                    .focus_node(focus.clone())
                    .text_direction(TextDirection::Ltr)
                    .max_lines(None)
                    .style(
                        TextStyle::new()
                            .font_size(14.)
                            .font_family("ScribbleFlutterTest"),
                    )
                    .cursor_width(0.)
                    .allow_implicit_caret_scrolling(false)
                    .scroll_controller(scroll.clone()),
            ),
        )
        .into()
    } else {
        configured_editor(
            &controller,
            &focus,
            (Some(200.), Some(50.)),
            TextAlign::Start,
            None,
            true,
        )
    };
    let mut runtime = Runtime::new(editor).unwrap();
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Ios);
    focus.request_focus();
    frame(&mut runtime);
    let field = runtime.focused_element().unwrap();
    let mut controls = FlutterTextInputControls::new(false);
    let client = show(&runtime, &mut controls);
    let initial = selection_rects(&mut controls);
    assert_eq!(initial.len(), 1);

    let bounds = runtime.tree().element_bounds(field).unwrap();
    let center =
        bounds.origin + incular_core::Offset::new(bounds.size.width / 2., bounds.size.height / 2.);
    let distance = if fling { 80. } else { 40. };
    let moved = center - incular_core::Offset::new(0., distance);
    let now = Instant::now();
    let send = |runtime: &mut Runtime, phase, position, millis| {
        let _ = runtime.handle_input_at(
            InputEvent::PointerWithMetadata {
                pointer: 1,
                device: 3,
                kind: PointerDeviceKind::Touch,
                buttons: if phase == PointerPhase::Up {
                    0
                } else {
                    PRIMARY_POINTER_BUTTON
                },
                button: (phase != PointerPhase::Move).then_some(PRIMARY_POINTER_BUTTON),
                phase,
                position,
                sample: PointerSampleMetadata::default(),
            },
            now + Duration::from_millis(millis),
        );
    };
    send(&mut runtime, PointerPhase::Down, center, 0);
    send(
        &mut runtime,
        PointerPhase::Move,
        center - incular_core::Offset::new(0., 20.),
        15,
    );
    if fling {
        for (index, distance) in [40., 60., 80.].into_iter().enumerate() {
            send(
                &mut runtime,
                PointerPhase::Move,
                center - incular_core::Offset::new(0., distance),
                32 + index as u64 * 16,
            );
        }
    } else {
        send(&mut runtime, PointerPhase::Move, moved, 25);
    }
    frame(&mut runtime);
    assert!(runtime.tree().text_field_scroll_offset(field).unwrap().y > 0.);
    let _ = runtime
        .publish_flutter_text_input_rects(&mut controls)
        .unwrap();
    assert!(selection_rects(&mut controls).is_empty());

    let release_ms = if fling { 67 } else { 200 };
    send(&mut runtime, PointerPhase::Up, moved, release_ms);
    if fling {
        let constraints = Constraints::tight(Size::new(800., 600.));
        let offset = |runtime: &Runtime| runtime.tree().text_field_scroll_offset(field).unwrap().y;
        runtime
            .run_frame_at(constraints, now + Duration::from_millis(release_ms))
            .unwrap();
        let mut previous = offset(&runtime);
        let _ = runtime
            .publish_flutter_text_input_rects(&mut controls)
            .unwrap();
        assert!(selection_rects(&mut controls).is_empty());
        for delay in [16, 32] {
            runtime
                .run_frame_at(constraints, now + Duration::from_millis(release_ms + delay))
                .unwrap();
            let next = offset(&runtime);
            assert!(next > previous, "editor stopped moving after finger-up");
            previous = next;
            let _ = runtime
                .publish_flutter_text_input_rects(&mut controls)
                .unwrap();
            assert!(
                selection_rects(&mut controls).is_empty(),
                "sent bounds during user momentum"
            );
        }
        if let Some(scroll) = scroll.as_ref() {
            assert!(scroll.is_scrolling());
            assert!(scroll.jump_to(140.));
        }
        runtime
            .run_frame_at(
                constraints,
                now + Duration::from_millis(release_ms + 10_000),
            )
            .unwrap();
        if let Some(scroll) = scroll.as_ref() {
            assert!(!scroll.is_scrolling());
            assert_eq!(offset(&runtime), 140.);
        }
    } else {
        frame(&mut runtime);
    }
    assert_eq!(
        runtime.flutter_text_input_configuration().unwrap().0,
        client
    );
    assert!(
        runtime
            .publish_flutter_text_input_rects(&mut controls)
            .unwrap()
    );
    let updated = selection_rects(&mut controls);
    assert_eq!(updated.len(), 1);
    assert_ne!(updated, initial);
    assert!(updated[0][0][4].as_u64().unwrap() > initial[0][0][4].as_u64().unwrap());

    frame(&mut runtime);
    assert!(
        !runtime
            .publish_flutter_text_input_rects(&mut controls)
            .unwrap()
    );
    assert!(selection_rects(&mut controls).is_empty());
}
