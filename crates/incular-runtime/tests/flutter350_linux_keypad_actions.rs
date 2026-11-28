use std::{cell::RefCell, rc::Rc};

use incular_config::{Constraints, TextDirection};
use incular_core::{Code, KeyboardEvent, KeyboardKey, Modifiers, NamedKey, Size};
use incular_runtime::{Runtime, TextShortcutPlatform};
use incular_text::TextEditingController;
use incular_widgets::{
    ActionScope, Actions, DeleteCharacterIntent as Delete,
    DeleteToNextWordBoundaryIntent as DeleteWord, EditableText,
    ExtendSelectionByCharacterIntent as Character,
    ExtendSelectionToNextParagraphBoundaryIntent as Paragraph,
    ExtendSelectionToNextWordBoundaryIntent as Word,
    ExtendSelectionVerticallyToAdjacentLineIntent as Line,
    ExtendSelectionVerticallyToAdjacentPageIntent as Page, Focus, FocusNode, SizedBox, Widget,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Command {
    Character(Character),
    Line(Line),
    Page(Page),
    Word(Word),
    Paragraph(Paragraph),
    Delete(Delete),
    DeleteWord(DeleteWord),
}

fn key(runtime: &mut Runtime, code: Code, key: KeyboardKey, modifiers: Modifiers) -> bool {
    let handled = runtime.dispatch_keyboard_event(KeyboardEvent {
        modifiers,
        ..KeyboardEvent::key_down(key.clone(), code)
    });
    let _ = runtime.dispatch_keyboard_event(KeyboardEvent {
        modifiers,
        ..KeyboardEvent::key_up(key, code)
    });
    handled
}

fn check(locked: bool) {
    let commands = Rc::new(RefCell::new(Vec::new()));
    let editor = FocusNode::new();
    let spy = FocusNode::new();
    let controller = TextEditingController::with_text("dummy text");
    let collapse = !locked;
    let mut scope: Widget = Focus::new(
        SizedBox::new().width(201.).height(200.).child(
            EditableText::new(controller.clone())
                .focus_node(editor.clone())
                .text_direction(TextDirection::Ltr)
                .max_lines(None),
        ),
    )
    .node(spy.clone())
    .into();
    macro_rules! actions {
        ($intent:ty, $variant:ident, $make:expr) => {{
            let mut actions = Actions::<$intent>::typed();
            for forward in [false, true] {
                actions.register_handler($make(forward), {
                    let commands = commands.clone();
                    move |call| {
                        commands
                            .borrow_mut()
                            .push(Command::$variant(*call.command()));
                        true
                    }
                });
            }
            scope = ActionScope::new(Rc::new(actions), scope).into();
        }};
    }
    actions!(Character, Character, |f| Character::new(f, collapse));
    actions!(Line, Line, |f| Line::new(f, collapse));
    actions!(Page, Page, |f| Page::new(f, collapse));
    actions!(Word, Word, |f| Word::new(f, collapse));
    actions!(Paragraph, Paragraph, |f| Paragraph::new(f, collapse));
    actions!(Delete, Delete, Delete::new);
    actions!(DeleteWord, DeleteWord, DeleteWord::new);

    let mut runtime = Runtime::new(scope).unwrap();
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Linux);
    let constraints = Constraints::tight(Size::new(800., 600.));
    runtime.run_frame(constraints).unwrap();
    spy.request_focus();
    runtime.run_frame(constraints).unwrap();
    if locked {
        assert!(!key(
            &mut runtime,
            Code::NumLock,
            KeyboardKey::Named(NamedKey::NumLock),
            Modifiers::empty()
        ));
    }
    assert_eq!(
        runtime
            .hardware_keyboard()
            .lock_modes_enabled()
            .contains(Modifiers::NUM_LOCK),
        locked
    );
    let modifiers = if locked {
        Modifiers::SHIFT
    } else {
        Modifiers::empty()
    };
    for (code, digit, expected) in [
        (
            Code::Numpad6,
            "6",
            Command::Character(Character::new(true, collapse)),
        ),
        (
            Code::Numpad4,
            "4",
            Command::Character(Character::new(false, collapse)),
        ),
        (
            Code::Numpad8,
            "8",
            Command::Line(Line::new(false, collapse)),
        ),
        (Code::Numpad2, "2", Command::Line(Line::new(true, collapse))),
        (
            Code::Numpad9,
            "9",
            Command::Page(Page::new(false, collapse)),
        ),
        (Code::Numpad3, "3", Command::Page(Page::new(true, collapse))),
        (
            Code::Numpad7,
            "7",
            Command::Line(Line::new(false, collapse)),
        ),
        (Code::Numpad1, "1", Command::Line(Line::new(true, collapse))),
        (Code::NumpadDecimal, ".", Command::Delete(Delete::new(true))),
    ] {
        assert!(
            key(
                &mut runtime,
                code,
                KeyboardKey::Character(digit.into()),
                modifiers
            ),
            "{code:?}, locked={locked}"
        );
        assert_eq!(commands.take().as_slice(), &[expected]);
    }
    for (code, digit, expected) in [
        (Code::Numpad6, "6", Command::Word(Word::new(true, collapse))),
        (
            Code::Numpad4,
            "4",
            Command::Word(Word::new(false, collapse)),
        ),
        (
            Code::Numpad8,
            "8",
            Command::Paragraph(Paragraph::new(false, collapse)),
        ),
        (
            Code::Numpad2,
            "2",
            Command::Paragraph(Paragraph::new(true, collapse)),
        ),
        (
            Code::NumpadDecimal,
            ".",
            Command::DeleteWord(DeleteWord::new(true)),
        ),
    ] {
        assert!(
            key(
                &mut runtime,
                code,
                KeyboardKey::Character(digit.into()),
                modifiers | Modifiers::CONTROL
            ),
            "{code:?}, locked={locked}"
        );
        assert_eq!(commands.take().as_slice(), &[expected]);
    }
    assert!(!key(
        &mut runtime,
        Code::Numpad4,
        KeyboardKey::Character("4".into()),
        modifiers ^ Modifiers::SHIFT
    ));
    assert!(commands.take().is_empty());
    assert!(spy.has_primary_focus() && !editor.has_focus());
    assert_eq!(controller.text(), "dummy text");
    assert!(controller.selection_if_set().is_none());
}

#[test]
fn linux_keypad_defaults_dispatch_typed_actions_when_numlock_is_locked() {
    check(true);
}

#[test]
fn linux_keypad_defaults_dispatch_typed_actions_when_numlock_is_unlocked() {
    check(false);
}
