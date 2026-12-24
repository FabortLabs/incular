use incular_core::{Code, KeyState, KeyboardKey, Location, Modifiers, NamedKey};
use incular_ios::hardware_keys::{HardwareKey, keyboard_event};

const SHIFT: isize = 1 << 17;
const COMMAND: isize = 1 << 20;
const OPTION: isize = 1 << 19;

fn key<'a>(usage: isize, characters: &'a str, unmodified: &'a str) -> HardwareKey<'a> {
    HardwareKey {
        usage,
        characters,
        unmodified,
        modifiers: 0,
        down: true,
    }
}

#[test]
fn a_letter_has_its_position_and_its_character() {
    let event = keyboard_event(HardwareKey {
        modifiers: SHIFT,
        ..key(0x14, "A", "a")
    })
    .unwrap();
    assert_eq!(event.code, Code::KeyQ);
    assert_eq!(event.key, KeyboardKey::Character("A".into()));
    assert_eq!(event.modifiers, Modifiers::SHIFT);
    assert_eq!(event.state, KeyState::Down);
}

#[test]
fn a_shortcut_names_the_key_rather_than_what_it_would_type() {
    for modifiers in [COMMAND, OPTION] {
        let event = keyboard_event(HardwareKey {
            modifiers,
            ..key(0x06, "ç", "c")
        })
        .unwrap();
        assert_eq!(event.key, KeyboardKey::Character("c".into()));
    }
}

#[test]
fn digits_start_at_one_and_end_with_zero() {
    assert_eq!(
        keyboard_event(key(0x1E, "1", "1")).unwrap().code,
        Code::Digit1
    );
    assert_eq!(
        keyboard_event(key(0x27, "0", "0")).unwrap().code,
        Code::Digit0
    );
    let numpad = keyboard_event(key(0x62, "0", "0")).unwrap();
    assert_eq!(numpad.code, Code::Numpad0);
    assert_eq!(numpad.location, Location::Numpad);
}

#[test]
fn keys_without_a_character_are_named() {
    for (usage, characters, code, named) in [
        (0x52, "UIKeyInputUpArrow", Code::ArrowUp, NamedKey::ArrowUp),
        (0x28, "\r", Code::Enter, NamedKey::Enter),
        (0x2A, "\u{8}", Code::Backspace, NamedKey::Backspace),
        (0x3A, "UIKeyInputF1", Code::F1, NamedKey::F1),
        (0x73, "", Code::F24, NamedKey::F24),
        (0xE7, "", Code::MetaRight, NamedKey::Meta),
    ] {
        let event = keyboard_event(key(usage, characters, characters)).unwrap();
        assert_eq!((event.code, event.key), (code, KeyboardKey::Named(named)));
    }
    assert_eq!(
        keyboard_event(key(0xE7, "", "")).unwrap().location,
        Location::Right
    );
}

#[test]
fn an_unknown_key_still_types_and_an_empty_one_is_left_to_the_system() {
    let typed = keyboard_event(key(0x1FF, "é", "é")).unwrap();
    assert_eq!(typed.code, Code::Unidentified);
    assert_eq!(typed.key, KeyboardKey::Character("é".into()));
    assert!(keyboard_event(key(0x1FF, "", "")).is_none());
}
