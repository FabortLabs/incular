use std::{cell::RefCell, rc::Rc};

use incular_config::{Constraints, TextDirection};
use incular_core::{Code, KeyboardEvent, KeyboardKey, Modifiers, NamedKey, Size};
use incular_runtime::{Runtime, TextShortcutPlatform};
use incular_text::{SelectionChangedCause, TextEditingController};
use incular_widgets::{
    ActionScope, Actions, CopySelectionTextIntent, EditableText, Focus, FocusNode, PasteTextIntent,
    SizedBox,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Command {
    Copy { cut: bool },
    Paste,
}

fn check(keys: &[(Code, KeyboardKey, Modifiers)]) {
    for platform in [
        TextShortcutPlatform::Linux,
        TextShortcutPlatform::Windows,
        TextShortcutPlatform::Android,
    ] {
        let editor = FocusNode::new();
        let parent = FocusNode::new();
        let text = TextEditingController::with_text("dummy text");
        let log = Rc::new(RefCell::new(Vec::new()));
        let mut copy = Actions::<CopySelectionTextIntent>::typed();
        for intent in [
            CopySelectionTextIntent::COPY,
            CopySelectionTextIntent::cut(SelectionChangedCause::Keyboard),
        ] {
            copy.register_handler(intent, {
                let log = log.clone();
                move |invocation| {
                    let command = invocation.command();
                    assert_eq!(command.cause, SelectionChangedCause::Keyboard);
                    log.borrow_mut().push(Command::Copy {
                        cut: command.collapse_selection,
                    });
                    true
                }
            });
        }
        let mut paste = Actions::<PasteTextIntent>::typed();
        paste.register_handler(PasteTextIntent::new(SelectionChangedCause::Keyboard), {
            let log = log.clone();
            move |invocation| {
                assert_eq!(invocation.command().cause, SelectionChangedCause::Keyboard);
                log.borrow_mut().push(Command::Paste);
                true
            }
        });

        let child = EditableText::new(text.clone())
            .focus_node(editor.clone())
            .text_direction(TextDirection::Ltr);
        let mut runtime = Runtime::new(
            ActionScope::new(
                Rc::new(copy),
                ActionScope::new(
                    Rc::new(paste),
                    Focus::new(SizedBox::new().width(201.).height(200.).child(child))
                        .node(parent.clone()),
                ),
            )
            .into(),
        )
        .unwrap();
        runtime.set_text_shortcut_platform(platform);
        let layout = Constraints::tight(Size::new(800., 600.));
        runtime.run_frame(layout).unwrap();
        parent.request_focus();
        runtime.run_frame(layout).unwrap();
        assert!(parent.has_primary_focus() && !editor.has_focus());

        for (index, (code, key, modifiers)) in keys.iter().enumerate() {
            let expected = [
                Command::Copy { cut: true },
                Command::Copy { cut: false },
                Command::Paste,
            ][index];
            assert!(
                runtime.dispatch_keyboard_event(KeyboardEvent {
                    modifiers: *modifiers,
                    ..KeyboardEvent::key_down(key.clone(), *code)
                }),
                "{platform:?} {code:?}"
            );
            runtime.dispatch_keyboard_event(KeyboardEvent {
                modifiers: *modifiers,
                ..KeyboardEvent::key_up(key.clone(), *code)
            });
            assert_eq!(log.borrow().len(), index + 1);
            assert_eq!(log.borrow()[index], expected);
            assert!(parent.has_primary_focus() && !editor.has_focus());
            assert_eq!(text.text(), "dummy text");
            assert!(text.selection_if_set().is_none());
        }
    }
}

#[test]
fn xerox_clipboard_chords_dispatch_default_cut_copy_and_paste_above_editor() {
    use Modifiers as M;
    check(&[
        (Code::KeyX, KeyboardKey::Character("x".into()), M::CONTROL),
        (Code::KeyC, KeyboardKey::Character("c".into()), M::CONTROL),
        (Code::KeyV, KeyboardKey::Character("v".into()), M::CONTROL),
    ]);
}

#[test]
fn ibm_clipboard_chords_dispatch_default_cut_copy_and_paste_above_editor() {
    use Modifiers as M;
    check(&[
        (Code::Delete, KeyboardKey::Named(NamedKey::Delete), M::SHIFT),
        (
            Code::Insert,
            KeyboardKey::Named(NamedKey::Insert),
            M::CONTROL,
        ),
        (Code::Insert, KeyboardKey::Named(NamedKey::Insert), M::SHIFT),
    ]);
}
