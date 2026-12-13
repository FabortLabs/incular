use incular_config::{Constraints, TextDirection};
use incular_core::{Code, InputEvent, KeyboardEvent, KeyboardKey, Modifiers, NamedKey, Size};
use incular_runtime::{Runtime, TextShortcutPlatform};
use incular_text::{FlutterTextSelection, TextAffinity, TextEditingController, TextStyle};
use incular_widgets::{EditableText, FocusNode};

#[test]
fn disabled_interactive_selection_is_respected_by_each_directional_command() {
    const TEXT: &str = "aa aa aa\naa aa aa\naa aa aa";
    for platform in [
        TextShortcutPlatform::Linux,
        TextShortcutPlatform::MacOs,
        TextShortcutPlatform::Windows,
    ] {
        let text = TextEditingController::with_text(TEXT);
        let focus = FocusNode::new();
        let editor = EditableText::new(text.clone())
            .focus_node(focus.clone())
            .autofocus(true)
            .max_lines(None)
            .multiline(true)
            .cursor_width(0.)
            .style(TextStyle::new().font_size(10.))
            .text_direction(TextDirection::Ltr)
            .enable_interactive_selection(false);
        let mut rt = Runtime::new(editor.into()).unwrap();
        rt.set_text_shortcut_platform(platform);
        let bounds = Constraints::tight(Size::new(201., 200.));
        rt.run_frame(bounds).unwrap();
        let apple = platform == TextShortcutPlatform::MacOs;
        let word = if apple {
            Modifiers::ALT
        } else {
            Modifiers::CONTROL
        };
        let edge = if apple {
            Modifiers::META
        } else {
            Modifiers::ALT
        };
        let steps = [
            (NamedKey::ArrowLeft, Code::ArrowLeft, word),
            (NamedKey::ArrowRight, Code::ArrowRight, word),
            (NamedKey::ArrowLeft, Code::ArrowLeft, edge),
            (NamedKey::ArrowRight, Code::ArrowRight, edge),
            (NamedKey::ArrowDown, Code::ArrowDown, Modifiers::empty()),
            (NamedKey::ArrowUp, Code::ArrowUp, Modifiers::empty()),
            (NamedKey::ArrowDown, Code::ArrowDown, word),
            (NamedKey::ArrowDown, Code::ArrowDown, edge),
            (NamedKey::PageDown, Code::PageDown, Modifiers::empty()),
        ];
        let offsets = [12, 14, 9, 17, 22, 4, 18, 26, 22];
        for (index, (logical, physical, modifier)) in steps.into_iter().enumerate() {
            assert!(text.set_flutter_selection_utf16(FlutterTextSelection::new(13, 13)));
            rt.run_frame(bounds).unwrap();
            let logical = KeyboardKey::Named(logical);
            let mut down = KeyboardEvent::key_down(logical.clone(), physical);
            let mut up = KeyboardEvent::key_up(logical, physical);
            down.modifiers = modifier | Modifiers::SHIFT;
            up.modifiers = down.modifiers;
            for event in [down, up] {
                let _ = rt.handle_input(InputEvent::Key(event));
            }
            rt.run_frame(bounds).unwrap();
            assert_eq!(text.text(), TEXT);
            assert!(focus.has_primary_focus());
            let offset = offsets[index];
            let affinity = if index == 3 || (index == 7 && apple) {
                TextAffinity::Upstream
            } else {
                TextAffinity::Downstream
            };
            assert_eq!(
                text.flutter_selection(),
                FlutterTextSelection {
                    affinity,
                    ..FlutterTextSelection::new(offset, offset)
                },
                "{platform:?} {physical:?} {modifier:?}",
            );
        }
    }
}
