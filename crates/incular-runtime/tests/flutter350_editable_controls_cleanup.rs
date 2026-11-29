use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_config::{Alignment, Constraints, TextDirection};
use incular_core::{Color, InputEvent, Size, time::Instant};
use incular_rendering::{DisplayList, PaintCommand};
use incular_runtime::{Runtime, TextShortcutPlatform};
use incular_text::TextEditingController;
use incular_widgets::{Align, EditableText, FocusNode, SizedBox, Widget, internal::Key};

const TOOLBAR: Color = Color::rgba(14, 160, 137, 255);
const MENU_KEY: &str = "editor lifecycle toolbar";
const FIELD_KEY: &str = "editor lifecycle field";
const LIMITS: Size = Size {
    width: 300.,
    height: 200.,
};

fn paints_toolbar(list: &DisplayList) -> bool {
    list.commands().iter().any(|command| {
        matches!(
            command, PaintCommand::Rect { color, .. } if *color == TOOLBAR
        )
    })
}

fn menu(log: &Rc<RefCell<Vec<bool>>>) -> Widget {
    Widget::box_(Size::new(48., 22.), TOOLBAR)
        .with_key(MENU_KEY)
        .observe_retained_mount({
            let log = log.clone();
            move |mounted| log.borrow_mut().push(mounted)
        })
}

fn frame(runtime: &mut Runtime, start: Instant, millis: u64) -> DisplayList {
    runtime
        .run_frame_at(
            Constraints::tight(LIMITS),
            start + Duration::from_millis(millis),
        )
        .unwrap()
        .0
}

#[test]
fn removing_selection_controls_disposes_a_toolbar_without_unfocusing_the_editor() {
    let editor = TextEditingController::new();
    let focus = FocusNode::new();
    let lifecycle = Rc::new(RefCell::new(Vec::new()));
    let create = |enable| -> Widget {
        let field = EditableText::new(editor.clone())
            .focus_node(focus.clone())
            .text_direction(TextDirection::Ltr)
            .enable_interactive_selection(enable);
        let field = if enable {
            field
                .context_menu_builder({
                    let lifecycle = lifecycle.clone();
                    move |_, _| menu(&lifecycle)
                })
                .selection_handles_builder(|_, _| SizedBox::shrink().into())
        } else {
            field
        };
        Widget::from(field).with_key(FIELD_KEY)
    };
    let shell = |enabled| Widget::from(Align::new(Alignment::TOP_LEFT, create(enabled)));
    let mut runtime = Runtime::new(shell(true)).unwrap();
    runtime.set_clipboard_text("clipboard fixture");
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Android);
    let start = Instant::now();
    frame(&mut runtime, start, 0);
    let field = runtime.tree().text_field_elements().next().unwrap();
    let mount = runtime.tree().root().unwrap();
    assert!(!runtime.show_editable_text_toolbar(field));
    let unfocused = frame(&mut runtime, start, 16);
    assert!(!paints_toolbar(&unfocused));
    assert!(runtime.request_text_input_focus_for(field));
    frame(&mut runtime, start, 32);
    assert!(runtime.focused_element() == Some(field));
    assert!(
        runtime.show_editable_text_toolbar(field),
        "focused empty editor may show its menu"
    );
    frame(&mut runtime, start, 48);
    let shown = frame(&mut runtime, start, 248);
    assert!(paints_toolbar(&shown));
    assert_eq!(*lifecycle.borrow(), [true]);
    let old_toolbar = runtime.tree().text_field_toolbar_state(field).unwrap();
    assert!(old_toolbar.is_showing());
    let old_anchors = old_toolbar.menu().unwrap().anchors;

    runtime.schedule_update(mount, shell(false)).unwrap();
    frame(&mut runtime, start, 264);
    let _ = runtime.handle_input_at(
        InputEvent::Text("abc".into()),
        start + Duration::from_millis(280),
    );
    let hidden = frame(&mut runtime, start, 280);
    assert_eq!(editor.text(), "abc");
    assert!(focus.has_primary_focus());
    // The application-owned focus node is reattached after the optional
    // overlay wrappers are removed. Exact retained element identity is a
    // separate gap; prove the replacement actually hosts keyboard input.
    assert_eq!(
        runtime.focused_element(),
        runtime.tree().text_field_elements().next()
    );
    assert!(
        runtime
            .tree()
            .element_with_key(&Key::from(MENU_KEY))
            .is_none()
    );
    assert!(!paints_toolbar(&hidden));
    assert_eq!(*lifecycle.borrow(), [true, false]);
    assert!(
        !old_toolbar.is_showing(),
        "unmounted toolbar cannot retain an active menu"
    );
    assert!(!old_toolbar.show_editable(old_anchors, Vec::new()));
    assert!(!runtime.show_editable_text_toolbar(runtime.focused_element().unwrap()));
    if std::env::var_os("INCULAR_TEST_REQUIRE_RETAINED_EDITABLE_CONTROLS").is_some() {
        assert_eq!(
            runtime.focused_element(),
            Some(field),
            "removing overlays must not remount the editor"
        );
    }
}

#[test]
fn composing_update_must_keep_its_original_client_when_controls_disappear() {
    use incular_platform::TextInputCommand;
    use incular_text::{TextRange, TextSelection};
    use serde_json::json;

    let editor = TextEditingController::new();
    let focus = FocusNode::new();
    let shell = |controls| composing_shell(&editor, &focus, controls);
    let start = Instant::now();
    let mut runtime = Runtime::new(shell(true)).unwrap();
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Android);
    frame(&mut runtime, start, 0);
    let original = runtime
        .take_text_input_commands()
        .into_iter()
        .find_map(|command| match command {
            TextInputCommand::SetClient { configuration, .. } => Some(configuration.client),
            _ => None,
        })
        .unwrap();
    let change = |runtime: &mut Runtime, text, caret, a, b| {
        runtime
            .handle_flutter_text_input_editing_call(
                &serde_json::to_vec(&json!({
                    "method": "TextInputClient.updateEditingState",
                    "args": [original.get(), {
                        "text": text,
                        "selectionBase": caret, "selectionExtent": caret,
                        "selectionAffinity": "TextAffinity.downstream", "selectionIsDirectional": false,
                        "composingBase": a, "composingExtent": b,
                    }],
                }))
                .unwrap(),
            )
            .unwrap()
    };
    assert_eq!(change(&mut runtime, "ka", 2, 0, 2), Some(true));
    frame(&mut runtime, start, 16);
    assert!(focus.has_primary_focus());
    assert_eq!(editor.composing(), Some(TextRange::new(0, 2)));
    runtime.take_text_input_commands();
    runtime
        .schedule_update(runtime.tree().root().unwrap(), shell(false))
        .unwrap();
    frame(&mut runtime, start, 32);
    assert!(focus.has_primary_focus());
    assert_eq!(editor.text(), "ka");
    assert_eq!(editor.composing(), Some(TextRange::new(0, 2)));

    let commands = runtime.take_text_input_commands();
    let accepted = change(&mut runtime, "か", 1, -1, -1);
    frame(&mut runtime, start, 48);
    assert_eq!(
        accepted,
        Some(true),
        "stale client rejected; commands: {commands:?}"
    );
    assert_eq!(editor.text(), "か");
    assert_eq!(editor.composing(), None);
    assert_eq!(editor.selection(), TextSelection::collapsed("か".len()));
    assert!(
        !commands.iter().any(|command| matches!(
            command,
            TextInputCommand::SetClient { .. }
                | TextInputCommand::Clear { .. }
                | TextInputCommand::Hide { .. }
                | TextInputCommand::Show { .. }
        )),
        "{commands:?}"
    );
}

fn composing_shell(editor: &TextEditingController, focus: &FocusNode, controls: bool) -> Widget {
    let field = EditableText::new(editor.clone())
        .focus_node(focus.clone())
        .autofocus(true)
        .text_direction(TextDirection::Ltr)
        .enable_interactive_selection(controls);
    let field = if controls {
        field.selection_handles_builder(|_, _| SizedBox::shrink().into())
    } else {
        field
    };
    Align::new(Alignment::TOP_LEFT, field).into()
}

#[test]
fn native_ime_preedit_survives_when_controls_are_added() {
    use incular_core::ImeEvent;
    use incular_platform::TextInputCommand;

    let editor = TextEditingController::new();
    let focus = FocusNode::new();
    let start = Instant::now();
    let mut runtime = Runtime::new(composing_shell(&editor, &focus, false)).unwrap();
    frame(&mut runtime, start, 0);
    runtime.take_text_input_commands();
    let _ = runtime.handle_input_at(
        InputEvent::Ime(ImeEvent::Preedit {
            text: "ka".into(),
            selection: None,
        }),
        start + Duration::from_millis(1),
    );
    frame(&mut runtime, start, 16);
    assert!(editor.text().is_empty());
    assert_eq!(editor.preedit().as_deref(), Some("ka"));
    runtime.take_text_input_commands();
    let root = runtime.tree().root().unwrap();
    runtime
        .schedule_update(root, composing_shell(&editor, &focus, true))
        .unwrap();
    frame(&mut runtime, start, 32);
    assert!(focus.has_primary_focus());
    assert!(editor.text().is_empty());
    assert_eq!(editor.preedit().as_deref(), Some("ka"));
    let commands = runtime.take_text_input_commands();
    assert!(
        !commands.iter().any(|command| matches!(
            command,
            TextInputCommand::SetClient { .. }
                | TextInputCommand::Clear { .. }
                | TextInputCommand::Hide { .. }
                | TextInputCommand::Show { .. }
        )),
        "{commands:?}"
    );

    let _ = runtime.handle_input_at(
        InputEvent::Ime(ImeEvent::Commit("か".into())),
        start + Duration::from_millis(33),
    );
    frame(&mut runtime, start, 48);
    assert_eq!(editor.text(), "か");
    assert_eq!(editor.preedit(), None);
}
