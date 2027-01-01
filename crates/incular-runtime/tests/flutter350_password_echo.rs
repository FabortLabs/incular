use std::time::Duration;

use incular_config::{Constraints, TargetPlatform, TextDirection};
use incular_core::{Offset, Size, time::Instant};
use incular_platform::{PlatformEvent, TextInputState};
use incular_rendering::PaintCommand;
use incular_runtime::Runtime;
use incular_text::{TextEditingController, TextSelection};
use incular_widgets::{EditableText, FocusNode, Widget};

const BOUNDS: Size = Size {
    width: 280.,
    height: 55.,
};

fn editor(controller: &TextEditingController, focus: &FocusNode, opaque: bool) -> Widget {
    EditableText::new(controller.clone())
        .focus_node(focus.clone())
        .autofocus(true)
        .text_direction(TextDirection::Ltr)
        .obscure_text(opaque)
        .into()
}

fn glyphs(runtime: &mut Runtime, at: Instant) -> Vec<u16> {
    runtime
        .run_frame_at(Constraints::tight(BOUNDS), at)
        .unwrap()
        .0
        .expanded()
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::GlyphRun { run, .. } => Some(run.glyphs.iter().map(|glyph| glyph.id)),
            _ => None,
        })
        .flatten()
        .collect()
}

/// What an ordinary field paints for `text`. A font may draw a bullet higher
/// beside a capital letter, so an echo is compared with the whole text.
fn plain_glyphs(text: &str, at: Instant) -> Vec<u16> {
    let controller = TextEditingController::with_text(text);
    let field = editor(&controller, &FocusNode::new(), false);
    glyphs(&mut Runtime::new(field).unwrap(), at)
}

fn edit(runtime: &mut Runtime, text: &str, caret: usize) {
    let _ = runtime.handle_platform_event(PlatformEvent::TextEditingState(TextInputState {
        text: text.into(),
        selection_start: caret,
        selection_end: caret,
        composing: None,
    }));
}

#[test]
fn host_allowed_mobile_echo_is_paint_only_and_expires_without_a_cursor_tick() {
    for target in [
        TargetPlatform::Ios,
        TargetPlatform::Android,
        TargetPlatform::Fuchsia,
    ] {
        let controller = TextEditingController::new();
        let focus = FocusNode::new();
        let mut runtime = Runtime::new(editor(&controller, &focus, true)).unwrap();
        runtime.set_text_target_platform(target);
        runtime.set_debug_deterministic_cursor(true);
        runtime.set_platform_semantics_enabled(true);
        let start = Instant::now();
        assert!(glyphs(&mut runtime, start).is_empty());
        let id = runtime.focused_element().unwrap();
        let render = runtime.tree().render_id(id).unwrap();

        edit(&mut runtime, "AA", 2);
        let masked_two = glyphs(&mut runtime, start);
        assert_eq!(masked_two, [masked_two[0]; 2]);
        let bullet = masked_two[0];
        let echo = plain_glyphs("••W", start);
        assert_ne!(echo[2], bullet);

        edit(&mut runtime, "AAW", 3);
        let expiry = runtime.tree().text_field_password_deadline(id).unwrap();
        assert!(
            runtime
                .next_frame_deadline()
                .is_some_and(|wake| wake <= expiry)
        );
        let painted = glyphs(&mut runtime, expiry - Duration::from_millis(1));
        assert_eq!(painted, echo);
        assert_eq!(
            runtime.tree().text_field_plain_text(id).as_deref(),
            Some("•••")
        );
        let semantics = runtime.tree().semantics();
        let node = semantics.node(semantics.roots()[0]).unwrap();
        assert_eq!(node.value.as_deref(), Some("•••"));
        assert!(
            !node
                .actions
                .contains(&incular_semantics::SemanticActionKind::Copy)
        );
        let selection = node.state.selection.unwrap();
        assert_eq!((selection.base, selection.extent), (3, 3));

        // A one-byte W replaces a three-byte bullet. The live caret hit on
        // the far end must still resolve against the original UTF-8 value.
        assert_eq!(
            runtime
                .tree()
                .text_field_position_at(id, Offset::new(250., 12.))
                .map(|(byte, _)| byte),
            Some(3)
        );
        assert_eq!(glyphs(&mut runtime, expiry), [bullet; 3]);
        assert!(runtime.tree().text_field_password_deadline(id).is_none());
        assert_eq!(runtime.focused_element(), Some(id));
        assert_eq!(runtime.tree().render_id(id), Some(render));
        assert_eq!(controller.selection(), TextSelection::collapsed(3));
    }
}

#[test]
fn losing_permission_mode_or_focus_clears_echo_without_reusing_it() {
    let controller = TextEditingController::new();
    let focus = FocusNode::new();
    let mut runtime = Runtime::new(editor(&controller, &focus, true)).unwrap();
    runtime.set_text_target_platform(TargetPlatform::Android);
    runtime.set_debug_deterministic_cursor(true);
    runtime.set_briefly_show_password(true);
    let start = Instant::now();
    glyphs(&mut runtime, start);
    let id = runtime.focused_element().unwrap();
    edit(&mut runtime, "HH", 2);
    let bullet = glyphs(&mut runtime, start)[0];
    edit(&mut runtime, "HHH", 3);
    assert_ne!(glyphs(&mut runtime, start)[2], bullet);
    // Turning the preference off hides the glyph on the next cursor tick,
    // not at once.
    let end = runtime.tree().text_field_password_deadline(id).unwrap();
    runtime.set_briefly_show_password(false);
    let tick = runtime.tree().text_field_password_deadline(id).unwrap();
    assert_eq!(end - tick, Duration::from_millis(1000));
    assert_ne!(
        glyphs(&mut runtime, tick - Duration::from_millis(1))[2],
        bullet
    );
    assert_eq!(glyphs(&mut runtime, tick), [bullet; 3]);
    runtime.set_briefly_show_password(true);
    assert_eq!(glyphs(&mut runtime, start), [bullet; 3]);

    edit(&mut runtime, "HHHH", 4);
    assert_ne!(glyphs(&mut runtime, start)[3], bullet);
    runtime
        .schedule_update(id, editor(&controller, &focus, false))
        .unwrap();
    assert_ne!(glyphs(&mut runtime, start)[3], bullet);
    runtime
        .schedule_update(id, editor(&controller, &focus, true))
        .unwrap();
    assert_eq!(glyphs(&mut runtime, start), [bullet; 4]);

    edit(&mut runtime, "HHHHH", 5);
    assert_ne!(glyphs(&mut runtime, start)[4], bullet);
    controller.set_text("ZZZZZ");
    assert_eq!(glyphs(&mut runtime, start), [bullet; 5]);
    controller.set_selection(TextSelection::collapsed(5));
    edit(&mut runtime, "ZZZZZH", 6);
    assert_ne!(glyphs(&mut runtime, start)[5], bullet);
    focus.unfocus();
    assert_eq!(glyphs(&mut runtime, start), [bullet; 6]);
    assert_ne!(runtime.focused_element(), Some(id));
}

#[test]
fn even_an_enabled_preference_does_not_echo_on_desktop_or_non_single_insertions() {
    for target in [TargetPlatform::Linux, TargetPlatform::Android] {
        let controller = TextEditingController::new();
        let focus = FocusNode::new();
        let mut runtime = Runtime::new(editor(&controller, &focus, true)).unwrap();
        runtime.set_text_target_platform(target);
        runtime.set_briefly_show_password(true);
        let start = Instant::now();
        glyphs(&mut runtime, start);
        edit(&mut runtime, "AA", 2);
        let bullet = glyphs(&mut runtime, start)[0];
        if target == TargetPlatform::Linux {
            edit(&mut runtime, "AAW", 3);
            assert_eq!(glyphs(&mut runtime, start), [bullet; 3]);
        } else {
            edit(&mut runtime, "AA😀", 6);
            assert_eq!(glyphs(&mut runtime, start), [bullet; 4]);
            edit(&mut runtime, "WWWWW", 5);
            assert_eq!(glyphs(&mut runtime, start), [bullet; 5]);
        }
    }
}

#[test]
fn focus_acquired_inside_layout_cannot_leave_the_old_password_echo_in_that_frame() {
    use incular_widgets::{Column, LayoutBuilder, SizedBox};
    use std::cell::Cell;

    let password = TextEditingController::new();
    let focus = FocusNode::new();
    let next = FocusNode::new();
    let shell = |open| -> Widget {
        let late = Widget::from(LayoutBuilder::new({
            let next = next.clone();
            let requested = Cell::new(false);
            let controller = TextEditingController::new();
            move |_, _| {
                if open {
                    if !requested.replace(true) {
                        next.request_focus();
                    }
                    EditableText::new(controller.clone())
                        .focus_node(next.clone())
                        .text_direction(TextDirection::Ltr)
                        .into()
                } else {
                    SizedBox::shrink().into()
                }
            }
        }));
        Column::new([editor(&password, &focus, true), late]).into()
    };
    let mut runtime = Runtime::new(shell(false)).unwrap();
    runtime.set_text_target_platform(TargetPlatform::Ios);
    runtime.set_briefly_show_password(true);
    let start = Instant::now();
    glyphs(&mut runtime, start);
    let original = runtime.focused_element().unwrap();
    edit(&mut runtime, "WW", 2);
    let bullet = glyphs(&mut runtime, start)[0];
    edit(&mut runtime, "WWW", 3);
    assert_ne!(glyphs(&mut runtime, start)[2], bullet);
    runtime
        .schedule_update(runtime.tree().root().unwrap(), shell(true))
        .unwrap();
    assert_eq!(glyphs(&mut runtime, start), [bullet; 3]);
    assert!(next.has_primary_focus());
    assert_ne!(runtime.focused_element(), Some(original));
    assert_eq!(runtime.tree().text_field_password_deadline(original), None);
}

#[test]
fn flutter_wire_insertion_after_a_surrogate_pair_echoes_the_inserted_glyph_not_the_suffix() {
    use incular_platform::TextInputCommand;
    use serde_json::json;

    let controller = TextEditingController::new();
    let focus = FocusNode::new();
    let mut runtime = Runtime::new(editor(&controller, &focus, true)).unwrap();
    runtime.set_text_target_platform(TargetPlatform::Android);
    runtime.set_platform_semantics_enabled(true);
    runtime.set_briefly_show_password(true);
    let start = Instant::now();
    glyphs(&mut runtime, start);
    let client = runtime
        .take_text_input_commands()
        .into_iter()
        .find_map(|command| match command {
            TextInputCommand::SetClient { configuration, .. } => Some(configuration.client.get()),
            _ => None,
        })
        .unwrap();
    let host_value = |runtime: &mut Runtime, text, caret| {
        let message = serde_json::to_vec(&json!({
            "method": "TextInputClient.updateEditingState",
            "args": [client, {
                "text": text, "selectionBase": caret, "selectionExtent": caret,
                "selectionAffinity": "TextAffinity.downstream", "selectionIsDirectional": false,
                "composingBase": -1, "composingExtent": -1,
            }]
        }))
        .unwrap();
        assert_eq!(
            runtime
                .handle_flutter_text_input_editing_call(&message)
                .unwrap(),
            Some(true)
        );
    };

    host_value(&mut runtime, "A😀B", 3);
    let masked = glyphs(&mut runtime, start);
    assert_eq!(masked, [masked[0]; 4]);
    let bullet = masked[0];
    assert_eq!(
        controller.selection(),
        TextSelection::collapsed("A😀".len())
    );

    let echo = plain_glyphs("•••W•", start);
    assert_ne!(echo[3], bullet);
    host_value(&mut runtime, "A😀WB", 4);
    assert_eq!(glyphs(&mut runtime, start), echo);
    assert_eq!(
        controller.selection(),
        TextSelection::collapsed("A😀W".len())
    );
    let semantics = runtime.tree().semantics();
    let node = semantics.node(semantics.roots()[0]).unwrap();
    assert_eq!(node.value.as_deref(), Some("•••••"));
    let caret = node.state.selection.unwrap();
    // The retained Rust graph records model byte offsets; the Flutter
    // input channel is measured separately in UTF-16 units.
    assert_eq!((caret.base, caret.extent), ("A😀W".len(), "A😀W".len()));
    let wire = controller.flutter_selection();
    assert_eq!((wire.base_offset, wire.extent_offset), (4, 4));

    host_value(&mut runtime, "AB", 1);
    host_value(&mut runtime, "A😀B", 3);
    assert_eq!(glyphs(&mut runtime, start), [bullet; 4]);
}
