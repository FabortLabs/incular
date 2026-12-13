use incular_config::{Constraints, TextDirection};
use incular_core::{Code, InputEvent, KeyboardEvent, KeyboardKey, NamedKey, Size};
use incular_runtime::{Runtime, TextShortcutPlatform};
use incular_text::{TextEditingController, TextSelection};
use incular_widgets::{EditableText, FocusNode, Widget};

#[test]
fn physical_delete_is_safe_when_the_focused_editor_has_an_unset_selection() {
    let before = TextEditingController::new();
    let retained = TextEditingController::with_text("abc");
    let focus = FocusNode::new();
    let build = |value: &TextEditingController| -> Widget {
        EditableText::new(value.clone())
            .text_direction(TextDirection::Ltr)
            .autofocus(true)
            .focus_node(focus.clone())
            .into()
    };
    let view = Constraints::tight(Size::new(800., 600.));
    let mut runtime = Runtime::new(build(&before)).unwrap();
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Android);
    runtime.run_frame(view).unwrap();
    let editor = runtime.focused_element().unwrap();
    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, build(&retained)).unwrap();
    runtime.run_frame(view).unwrap();
    assert_eq!(runtime.focused_element(), Some(editor));
    assert!(focus.has_focus());
    let wire = retained.flutter_selection();
    assert_eq!((wire.base_offset, wire.extent_offset), (-1, -1));
    let delete = |runtime: &mut Runtime| {
        let key = KeyboardKey::Named(NamedKey::Delete);
        for event in [
            KeyboardEvent::key_down(key.clone(), Code::Delete),
            KeyboardEvent::key_up(key, Code::Delete),
        ] {
            let _ = runtime.handle_input(InputEvent::Key(event));
        }
        runtime.run_frame(view).unwrap();
    };
    delete(&mut runtime);
    assert_eq!(retained.text(), "abc");
    assert_eq!(runtime.focused_element(), Some(editor));
    retained.set_selection(TextSelection::collapsed(1));
    delete(&mut runtime);
    assert_eq!(retained.text(), "ac");
}
