//! Shortcuts that name a letter follow the keyboard layout, as Flutter's
//! `SingleActivator` does with the engine's logical keys: the letter a key
//! types counts on a Latin keyboard, and its position on any other.

use incular_config::Constraints;
use incular_core::{
    Code, InputEvent, KeyboardEvent, KeyboardKey, Modifiers, NamedKey, Offset, PointerPhase, Size,
};
use incular_runtime::{Runtime, TextShortcutPlatform};
use incular_text::{TextEditingController, TextSelection};
use incular_widgets::{
    Actions, CallbackShortcuts, EditableText, Focus, FocusableActionDetector, LogicalShortcutKey,
    Shortcuts, SingleActivator, SizedBox, TextDirection, Widget,
};
use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

const CTRL: Modifiers = Modifiers::CONTROL;
const CMD: Modifiers = Modifiers::META;

fn typed(character: &str) -> KeyboardKey {
    KeyboardKey::Character(character.to_owned())
}

/// A focused field that held "abc" until a Backspace at its end.
struct Editor {
    runtime: Runtime,
    controller: TextEditingController,
    now: Instant,
}

impl Editor {
    fn new(platform: TextShortcutPlatform) -> Self {
        let controller = TextEditingController::with_text("abc");
        let field = EditableText::new(controller.clone())
            .text_direction(TextDirection::Ltr)
            .size(Size::new(180., 40.));
        let mut runtime = Runtime::new(field.into()).expect("mount editable text");
        runtime.set_text_shortcut_platform(platform);
        let mut editor = Self {
            runtime,
            controller,
            now: Instant::now(),
        };
        editor.advance(0);
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            let _ = editor.runtime.handle_input_at(
                InputEvent::Pointer {
                    phase,
                    position: Offset::new(20., 20.),
                },
                editor.now,
            );
        }
        editor.controller.set_selection(TextSelection::collapsed(3));
        // The undo history groups edits by the half second.
        editor.advance(600);
        editor.press(
            KeyboardKey::Named(NamedKey::Backspace),
            Code::Backspace,
            Modifiers::empty(),
        );
        editor.advance(600);
        assert_eq!(editor.controller.text(), "ab");
        editor
    }

    fn advance(&mut self, millis: u64) {
        self.now += Duration::from_millis(millis);
        self.runtime
            .run_frame_at(Constraints::tight(Size::new(180., 40.)), self.now)
            .expect("render editable text");
    }

    fn press(&mut self, key: KeyboardKey, code: Code, modifiers: Modifiers) {
        for event in [
            KeyboardEvent::key_down(key.clone(), code),
            KeyboardEvent::key_up(key, code),
        ] {
            let _ = self.runtime.handle_input_at(
                InputEvent::Key(KeyboardEvent { modifiers, ..event }),
                self.now,
            );
        }
        self.advance(16);
    }

    fn selection(&self) -> (usize, usize) {
        let selection = self.controller.selection();
        (selection.base, selection.extent)
    }
}

/// What a chord does to "ab" with the "a" selected and "!" on the clipboard.
fn effect(
    platform: TextShortcutPlatform,
    character: &str,
    code: Code,
    modifiers: Modifiers,
) -> &'static str {
    let mut editor = Editor::new(platform);
    editor.runtime.set_clipboard_text("!");
    editor.controller.set_selection(TextSelection::new(0, 1));
    editor.press(typed(character), code, modifiers);
    match (editor.controller.text().as_str(), editor.selection()) {
        ("abc", _) => return "undo",
        ("b", _) => return "cut",
        ("!b", _) => return "paste",
        ("ab", (0, 2)) => return "select all",
        ("ab", (0, 1)) => {}
        other => panic!("{character} at {code} left {other:?}"),
    }
    // Only a copy leaves another text to paste.
    let command = if platform == TextShortcutPlatform::MacOs {
        CMD
    } else {
        CTRL
    };
    editor.press(typed("v"), Code::KeyV, command);
    match editor.controller.text().as_str() {
        "ab" => "copy",
        "!b" => "nothing",
        other => panic!("{character} at {code}, then paste, left {other:?}"),
    }
}

fn check(platform: TextShortcutPlatform, command: Modifiers, keys: &[(&str, Code, &str)]) {
    for &(character, code, expected) in keys {
        assert_eq!(
            effect(platform, character, code, command),
            expected,
            "{character} at {code} on {platform:?}"
        );
    }
}

const AZERTY: &[(&str, Code, &str)] = &[
    ("a", Code::KeyQ, "select all"),
    ("q", Code::KeyA, "nothing"),
    ("z", Code::KeyW, "undo"),
    ("w", Code::KeyZ, "nothing"),
    ("x", Code::KeyX, "cut"),
    ("c", Code::KeyC, "copy"),
    ("v", Code::KeyV, "paste"),
];

const QWERTZ: &[(&str, Code, &str)] = &[("z", Code::KeyY, "undo"), ("y", Code::KeyZ, "nothing")];

const DVORAK: &[(&str, Code, &str)] = &[
    ("a", Code::KeyA, "select all"),
    ("q", Code::KeyX, "nothing"),
    ("x", Code::KeyB, "cut"),
    ("j", Code::KeyC, "nothing"),
    ("c", Code::KeyI, "copy"),
    ("k", Code::KeyV, "nothing"),
    ("v", Code::Period, "paste"),
    (";", Code::KeyZ, "nothing"),
    ("z", Code::Slash, "undo"),
];

const RUSSIAN: &[(&str, Code, &str)] = &[
    ("ф", Code::KeyA, "select all"),
    ("ч", Code::KeyX, "cut"),
    ("с", Code::KeyC, "copy"),
    ("м", Code::KeyV, "paste"),
    ("я", Code::KeyZ, "undo"),
    ("н", Code::KeyY, "nothing"),
];

const CAPS_LOCK: &[(&str, Code, &str)] = &[
    ("A", Code::KeyA, "select all"),
    ("X", Code::KeyX, "cut"),
    ("C", Code::KeyC, "copy"),
    ("V", Code::KeyV, "paste"),
    ("Z", Code::KeyZ, "undo"),
];

#[test]
fn text_editing_letters_follow_the_keyboard_layout() {
    for (platform, command) in [
        (TextShortcutPlatform::Windows, CTRL),
        (TextShortcutPlatform::MacOs, CMD),
    ] {
        for layout in [AZERTY, QWERTZ, DVORAK, RUSSIAN] {
            check(platform, command, layout);
        }
        check(platform, command | Modifiers::CAPS_LOCK, CAPS_LOCK);
    }
}

#[test]
fn redo_is_shift_and_the_key_of_undo() {
    let redone = |character: &str, code: Code| {
        let mut editor = Editor::new(TextShortcutPlatform::Windows);
        editor.press(typed("z"), Code::KeyZ, CTRL);
        assert_eq!(editor.controller.text(), "abc");
        editor.press(typed(character), code, CTRL | Modifiers::SHIFT);
        editor.controller.text() == "ab"
    };
    assert!(redone("Z", Code::KeyW), "AZERTY");
    assert!(!redone("W", Code::KeyZ), "AZERTY");
    assert!(redone("Я", Code::KeyZ), "Russian");
    assert!(redone("~", Code::KeyZ), "Arabic");
    assert!(redone("(", Code::KeyZ), "Thai");
    assert!(!redone(":", Code::KeyZ), "Dvorak");
}

#[test]
fn mac_control_letters_follow_the_keyboard_layout() {
    let caret = |character: &str, code: Code| {
        let mut editor = Editor::new(TextShortcutPlatform::MacOs);
        editor.controller.set_selection(TextSelection::collapsed(1));
        editor.press(typed(character), code, CTRL);
        editor.selection()
    };
    assert_eq!(caret("a", Code::KeyQ), (0, 0), "AZERTY");
    assert_eq!(caret("q", Code::KeyA), (1, 1), "AZERTY");
    assert_eq!(caret("e", Code::KeyD), (2, 2), "Dvorak");
    assert_eq!(caret(".", Code::KeyE), (1, 1), "Dvorak");
    assert_eq!(caret("у", Code::KeyE), (2, 2), "Russian");
}

fn hits(child: impl FnOnce(Rc<Cell<usize>>) -> Widget, event: KeyboardEvent) -> usize {
    let hits = Rc::new(Cell::new(0));
    let mut runtime = Runtime::new(child(hits.clone())).expect("mount shortcuts");
    runtime
        .run_frame(Constraints::tight(Size::new(20., 20.)))
        .expect("frame");
    assert!(runtime.focused_element().is_some());
    let _ = runtime.dispatch_keyboard_event(event);
    hits.get()
}

fn chord(key: KeyboardKey, code: Code, modifiers: Modifiers) -> KeyboardEvent {
    KeyboardEvent {
        modifiers,
        ..KeyboardEvent::key_down(key, code)
    }
}

/// Keys with Control held, and whether they are Ctrl+S.
fn control_s() -> [(KeyboardKey, Code, bool); 6] {
    [
        (typed("s"), Code::KeyS, true),
        (typed("s"), Code::Semicolon, true),
        (typed("o"), Code::KeyS, false),
        (typed("ы"), Code::KeyS, true),
        (typed("ß"), Code::KeyS, false),
        // Android reports no character with Control held.
        (KeyboardKey::Named(NamedKey::Unidentified), Code::KeyS, true),
    ]
}

#[test]
fn a_single_activator_letter_names_the_key() {
    let count = |trigger: &str, modifiers, event| {
        let activator = SingleActivator::new(typed(trigger), modifiers);
        hits(
            |hits| {
                CallbackShortcuts::new(Focus::new(SizedBox::shrink()).autofocus(true))
                    .shortcut(activator, move || hits.set(hits.get() + 1))
                    .into()
            },
            event,
        )
    };
    for (key, code, matches) in control_s() {
        let event = chord(key.clone(), code, CTRL);
        assert_eq!(count("s", CTRL, event), usize::from(matches), "{key:?}");
    }
    let caps_lock = chord(typed("S"), Code::KeyS, CTRL | Modifiers::CAPS_LOCK);
    assert_eq!(count("s", CTRL, caps_lock), 1);
    let shift = chord(typed("S"), Code::KeyS, CTRL | Modifiers::SHIFT);
    assert_eq!(count("s", CTRL | Modifiers::SHIFT, shift.clone()), 1);
    assert_eq!(count("s", CTRL, shift), 0, "Shift still counts");
}

#[test]
fn a_logical_shortcut_letter_names_the_key() {
    #[derive(Clone, Copy, PartialEq, Eq, Hash)]
    struct Save;
    let count = |bound: &str, modifiers, event| {
        let mut shortcuts = Shortcuts::<Save>::typed();
        shortcuts.bind_logical(LogicalShortcutKey::new(typed(bound), modifiers), Save);
        hits(
            |hits| {
                let mut actions = Actions::<Save>::typed();
                actions.register(Save, move || hits.set(hits.get() + 1));
                FocusableActionDetector::new(SizedBox::shrink())
                    .autofocus(true)
                    .shortcuts(Rc::new(shortcuts))
                    .actions(Rc::new(actions))
                    .into()
            },
            event,
        )
    };
    for (key, code, matches) in control_s() {
        let event = chord(key.clone(), code, CTRL);
        assert_eq!(count("s", CTRL, event), usize::from(matches), "{key:?}");
    }
    let shift = CTRL | Modifiers::SHIFT;
    for bound in ["s", "S"] {
        let event = chord(typed("Ы"), Code::KeyS, shift);
        assert_eq!(count(bound, shift, event), 1, "{bound}");
    }
}
