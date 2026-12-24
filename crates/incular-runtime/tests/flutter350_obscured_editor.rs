//! Pinned Flutter obscured editor code-point behavior.

use incular_config::{Constraints, TextDirection};
use incular_core::{
    Code, InputEvent, KeyboardEvent, KeyboardKey, NamedKey, Offset, PointerPhase, Size,
};
use incular_runtime::{Runtime, TextShortcutPlatform};
use incular_widgets::{
    EditableText,
    internal::{TextEditingController, TextSelection},
};

fn key(runtime: &mut Runtime, name: NamedKey, code: Code) {
    assert!(
        runtime.dispatch_keyboard_event(KeyboardEvent::key_down(KeyboardKey::Named(name), code))
    );
    let _ = runtime.dispatch_keyboard_event(KeyboardEvent::key_up(KeyboardKey::Named(name), code));
}

fn editor(obscured: bool) -> (Runtime, TextEditingController) {
    let controller = TextEditingController::new();
    let field = EditableText::new(controller.clone())
        .text_direction(TextDirection::Ltr)
        .obscure_text(obscured);
    let mut runtime = Runtime::new(field.into()).unwrap();
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Linux);
    runtime
        .run_frame(Constraints::tight(Size::new(240., 50.)))
        .unwrap();
    for phase in [PointerPhase::Down, PointerPhase::Up] {
        let _ = runtime.handle_input(InputEvent::Pointer {
            phase,
            position: Offset::new(50., 10.),
        });
    }
    assert!(runtime.focused_element().is_some());
    (runtime, controller)
}

#[test]
fn obscured_family_emoji_walks_and_deletes_one_code_point_at_a_time() {
    let (mut runtime, controller) = editor(true);
    let _ = runtime.handle_input(InputEvent::Text("👨‍👩‍👦".into()));
    let caret = || {
        let text = controller.text();
        assert!(controller.selection().is_collapsed());
        text[..controller.selection().extent].encode_utf16().count()
    };
    assert_eq!(controller.text(), "👨‍👩‍👦");
    assert_eq!(caret(), 8);
    for column in [6, 5, 3, 2, 0] {
        key(&mut runtime, NamedKey::ArrowLeft, Code::ArrowLeft);
        assert_eq!(caret(), column);
    }
    for column in [2, 3, 5, 6, 8] {
        key(&mut runtime, NamedKey::ArrowRight, Code::ArrowRight);
        assert_eq!(caret(), column);
    }
    for expected in ["👨‍👩‍", "👨‍👩", "👨‍", "👨", ""] {
        key(&mut runtime, NamedKey::Backspace, Code::Backspace);
        assert_eq!(controller.text(), expected);
        assert_eq!(caret(), expected.encode_utf16().count());
    }
}

#[test]
fn focused_desktop_replacement_and_explicit_caret_delete_different_ranges() {
    let (mut runtime, controller) = editor(false);
    controller.set_text("é👩‍💻");
    assert_eq!(
        controller.selection(),
        TextSelection::new(0, controller.text().len())
    );
    key(&mut runtime, NamedKey::Backspace, Code::Backspace);
    assert!(controller.text().is_empty());

    controller.set_text("é👩‍💻");
    controller.set_selection(TextSelection::collapsed(controller.text().len()));
    key(&mut runtime, NamedKey::Backspace, Code::Backspace);
    assert_eq!(controller.text(), "é");
    controller.set_selection(TextSelection::collapsed(0));
    key(&mut runtime, NamedKey::Delete, Code::Delete);
    assert!(controller.text().is_empty());
}

#[test]
fn restoring_obscuring_while_focused_repaints_every_glyph_as_a_mask() {
    use incular_platform::{PlatformEvent, TextInputState};
    use incular_rendering::PaintCommand;
    use incular_widgets::{FocusNode, Widget};

    for platform in [TextShortcutPlatform::Ios, TextShortcutPlatform::Android] {
        let controller = TextEditingController::new();
        let focus = FocusNode::new();
        let build = |obscure| {
            Widget::from(
                EditableText::new(controller.clone())
                    .focus_node(focus.clone())
                    .text_direction(TextDirection::Ltr)
                    .obscure_text(obscure),
            )
        };
        let mut runtime = Runtime::new(build(true)).unwrap();
        runtime.set_text_shortcut_platform(platform);
        runtime.set_briefly_show_password(false);
        let size = Constraints::tight(Size::new(240., 50.));
        let paint = |runtime: &mut Runtime| {
            runtime
                .run_frame(size)
                .unwrap()
                .0
                .expanded()
                .commands()
                .iter()
                .filter_map(|command| match command {
                    PaintCommand::GlyphRun { run, .. } => {
                        Some(run.glyphs.iter().map(|glyph| glyph.id))
                    }
                    _ => None,
                })
                .flatten()
                .collect::<Vec<_>>()
        };
        focus.request_focus();
        let _ = paint(&mut runtime);
        let field = runtime.focused_element().unwrap();
        let mut masked = Vec::new();
        for plain in ["H", "HH", "HHH"] {
            let _ =
                runtime.handle_platform_event(PlatformEvent::TextEditingState(TextInputState {
                    text: plain.into(),
                    selection_start: plain.len(),
                    selection_end: plain.len(),
                    composing: None,
                }));
            assert_eq!(controller.text(), plain);
            masked = paint(&mut runtime);
            assert_eq!(masked.len(), plain.len());
            assert!(masked.iter().all(|glyph| *glyph == masked[0]));
        }
        let root = runtime.tree().root().unwrap();
        runtime.schedule_update(root, build(false)).unwrap();
        let visible = paint(&mut runtime);
        assert_eq!(visible.len(), 3);
        assert!(visible.iter().all(|glyph| *glyph == visible[0]));
        assert_ne!(visible, masked);

        runtime.schedule_update(root, build(true)).unwrap();
        assert_eq!(paint(&mut runtime), masked);
        assert_eq!(runtime.focused_element(), Some(field));
        assert!(focus.has_primary_focus());
        assert_eq!(controller.text(), "HHH");
        assert_eq!(controller.selection(), TextSelection::collapsed(3));
    }
}

#[test]
fn touching_the_middle_utf16_bullet_preserves_the_caret_but_edits_whole_scalars() {
    use incular_core::{PRIMARY_POINTER_BUTTON, PointerDeviceKind, time::Instant};
    use incular_platform::{
        FlutterTextInputConfiguration, FlutterTextInputControls, TextInputCommand,
    };
    use incular_widgets::RawPointerEvent;
    use std::time::Duration;

    let (mut runtime, controller) = editor(true);
    let field = runtime.focused_element().unwrap();
    let client = runtime
        .take_text_input_commands()
        .into_iter()
        .find_map(|command| match command {
            TextInputCommand::SetClient { configuration, .. } => Some(configuration.client),
            _ => None,
        })
        .expect("masked editor attached");
    let mut host = FlutterTextInputControls::new(false);
    assert!(host.attach_existing(client, FlutterTextInputConfiguration::default(), |_| {}));
    let mut expect_wire = |runtime: &Runtime, column: i64| {
        assert!(
            runtime
                .publish_flutter_text_input_snapshot(&mut host)
                .unwrap()
        );
        let calls = host.take_platform_calls();
        let edits: Vec<_> = calls
            .iter()
            .filter(|call| call.method == "TextInput.setEditingState")
            .collect();
        assert_eq!(edits.len(), 1, "{calls:?}");
        assert_eq!(edits[0].arguments["selectionBase"], column);
        assert_eq!(edits[0].arguments["selectionExtent"], column);
        assert!(
            !runtime
                .publish_flutter_text_input_snapshot(&mut host)
                .unwrap()
        );
        assert!(host.take_platform_calls().is_empty());
    };

    let window = Constraints::tight(Size::new(240., 50.));
    let start = Instant::now();
    let mut time = 0;
    let mut frame = |runtime: &mut Runtime| {
        time += 1000;
        runtime
            .run_frame_at(window, start + Duration::from_millis(time))
            .unwrap();
    };
    let _ = runtime.handle_input(InputEvent::Text("👨‍👩‍👦".into()));
    frame(&mut runtime);
    let selection = || controller.flutter_selection().extent_offset;
    let caret = |runtime: &Runtime| {
        runtime
            .tree()
            .text_field_input_geometry(field)
            .unwrap()
            .caret_rect
    };
    assert_eq!(selection(), 8);
    let end = caret(&runtime);
    key(&mut runtime, NamedKey::ArrowLeft, Code::ArrowLeft);
    frame(&mut runtime);
    assert_eq!(selection(), 6);
    let beginning = caret(&runtime);
    let middle = Offset::new(
        (end.origin.x + beginning.origin.x) * 0.5,
        end.origin.y + end.size.height * 0.5,
    );
    let mut tap_time = 0;
    let mut tap = |runtime: &mut Runtime| {
        // Use packet timestamps, not the wall clock, to stay beyond the
        // earlier focus press and subsequent double-tap deadlines.
        tap_time += 2000;
        frame(runtime);
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            let ms = if phase == PointerPhase::Down {
                tap_time
            } else {
                tap_time + 20
            };
            let _ = runtime.handle_raw_pointer_event(
                RawPointerEvent::new(
                    tap_time,
                    4,
                    PointerDeviceKind::Touch,
                    if phase == PointerPhase::Down {
                        PRIMARY_POINTER_BUTTON
                    } else {
                        0
                    },
                    middle,
                    phase,
                    start + Duration::from_millis(ms),
                )
                .with_button(Some(PRIMARY_POINTER_BUTTON)),
            );
        }
        frame(runtime);
        let byte = controller.selection().extent;
        assert!(controller.text().is_char_boundary(byte));
        assert_eq!(controller.flutter_selection().base_offset, 7);
        assert_eq!(selection(), 7);
        assert!((caret(runtime).origin.x - middle.x).abs() < 0.01);
    };
    tap(&mut runtime);
    expect_wire(&runtime, 7);
    key(&mut runtime, NamedKey::ArrowLeft, Code::ArrowLeft);
    assert_eq!(selection(), 6);
    expect_wire(&runtime, 6);

    tap(&mut runtime);
    expect_wire(&runtime, 7);
    key(&mut runtime, NamedKey::ArrowRight, Code::ArrowRight);
    assert_eq!(selection(), 8);
    expect_wire(&runtime, 8);

    tap(&mut runtime);
    key(&mut runtime, NamedKey::Backspace, Code::Backspace);
    assert_eq!(controller.text(), "👨‍👩‍");
    assert_eq!(selection(), 6);
    assert!(controller.interior_flutter_caret().is_none());
}

#[test]
fn a_platform_password_edit_remains_masked_through_each_caret_tick() {
    use std::time::Duration;

    use incular_core::time::Instant;
    use incular_platform::{PlatformEvent, TextInputState};
    use incular_rendering::PaintCommand;
    use incular_widgets::FocusNode;

    let bounds = Constraints::tight(Size::new(240., 50.));
    for platform in [TextShortcutPlatform::Ios, TextShortcutPlatform::Android] {
        let create = |obscuring| {
            let controller = TextEditingController::new();
            let focus = FocusNode::new();
            let widget = EditableText::new(controller.clone())
                .focus_node(focus.clone())
                .text_direction(TextDirection::Ltr)
                .obscure_text(obscuring);
            let mut runtime = Runtime::new(widget.into()).unwrap();
            runtime.set_text_shortcut_platform(platform);
            runtime.set_briefly_show_password(false);
            focus.request_focus();
            (runtime, controller, focus)
        };
        let (mut native, controller, focus) = create(true);
        let (mut plain, _, _) = create(false);
        let start = Instant::now();
        let glyphs = |runtime: &mut Runtime, now| {
            runtime
                .run_frame_at(bounds, now)
                .unwrap()
                .0
                .expanded()
                .commands()
                .iter()
                .filter_map(|command| match command {
                    PaintCommand::GlyphRun { run, .. } => {
                        Some(run.glyphs.iter().map(|glyph| glyph.id))
                    }
                    _ => None,
                })
                .flatten()
                .collect::<Vec<_>>()
        };
        let set = |runtime: &mut Runtime, text: &str| {
            let _ =
                runtime.handle_platform_event(PlatformEvent::TextEditingState(TextInputState {
                    text: text.into(),
                    selection_start: text.len(),
                    selection_end: text.len(),
                    composing: None,
                }));
        };
        assert!(glyphs(&mut native, start).is_empty());
        assert!(glyphs(&mut plain, start).is_empty());
        let target = native.focused_element().unwrap();
        set(&mut plain, "A");
        let plain_glyph = glyphs(&mut plain, start);
        assert_eq!(plain_glyph.len(), 1);

        set(&mut native, "AA");
        let first = glyphs(&mut native, start);
        assert_eq!(first.len(), 2);
        let bullet = first[0];
        assert_eq!(first, [bullet; 2]);
        assert_ne!(bullet, plain_glyph[0]);
        set(&mut native, "AAA");
        for tick in [0, 500, 1000, 1500, 2000] {
            assert_eq!(
                glyphs(&mut native, start + Duration::from_millis(tick)),
                [bullet; 3],
                "{platform:?} @ {tick}ms"
            );
            assert_eq!(native.focused_element(), Some(target));
            assert!(focus.has_primary_focus());
            assert_eq!(controller.text(), "AAA");
            assert_eq!(controller.selection(), TextSelection::collapsed(3));
        }
    }
}
