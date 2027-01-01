//! The letter a shortcut calls a key: what the key types on a keyboard with
//! Latin letters, and its position on any other, as Flutter's engines derive
//! `LogicalKeyboardKey` from the layout.

use incular_core::{Code, KeyboardKey, NamedKey, shortcut_letter};

fn typed(character: &str, code: Code) -> Option<char> {
    shortcut_letter(&KeyboardKey::Character(character.into()), code)
}

#[test]
fn a_latin_key_is_the_letter_it_types() {
    // US, AZERTY, QWERTZ and Dvorak.
    assert_eq!(typed("z", Code::KeyZ), Some('z'));
    assert_eq!(typed("z", Code::KeyW), Some('z'));
    assert_eq!(typed("z", Code::KeyY), Some('z'));
    assert_eq!(typed("z", Code::Slash), Some('z'));
    // Shift or Caps Lock.
    assert_eq!(typed("Z", Code::KeyW), Some('z'));
}

#[test]
fn a_latin_key_without_a_letter_has_none_in_its_position_either() {
    // Dvorak, Turkish F, Bépo, Vietnamese.
    for (character, code) in [
        (";", Code::KeyZ),
        ("ö", Code::KeyX),
        ("à", Code::KeyZ),
        (".", Code::KeyV),
        ("ạ", Code::KeyA),
        ("€", Code::KeyE),
        ("1", Code::Digit1),
        ("ch", Code::KeyC),
        ("", Code::KeyC),
    ] {
        assert_eq!(typed(character, code), None, "{character} at {code}");
    }
    for named in [NamedKey::Dead, NamedKey::Control, NamedKey::Backspace] {
        let key = KeyboardKey::Named(named);
        assert_eq!(shortcut_letter(&key, Code::KeyA), None);
    }
}

#[test]
fn a_key_of_another_script_goes_by_its_position() {
    // Russian, Greek, Hebrew, Arabic (two letters in one key), Thai and the
    // Devanagari vowel sign O.
    for (character, code, letter) in [
        ("с", Code::KeyC, 'c'),
        ("С", Code::KeyC, 'c'),
        ("ψ", Code::KeyC, 'c'),
        ("ב", Code::KeyC, 'c'),
        ("لا", Code::KeyB, 'b'),
        ("ผ", Code::KeyZ, 'z'),
        ("\u{94b}", Code::KeyA, 'a'),
    ] {
        assert_eq!(
            typed(character, code),
            Some(letter),
            "{character} at {code}"
        );
    }
    assert_eq!(typed("ж", Code::Semicolon), None);
}

#[test]
fn a_key_without_a_known_character_goes_by_its_position() {
    for named in [NamedKey::Unidentified, NamedKey::Process] {
        let key = KeyboardKey::Named(named);
        assert_eq!(shortcut_letter(&key, Code::KeyS), Some('s'));
        assert_eq!(shortcut_letter(&key, Code::Enter), None);
    }
    // Ctrl+A as a control character.
    assert_eq!(typed("\u{1}", Code::KeyA), Some('a'));
}
