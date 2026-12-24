//! Hardware keyboard keys, which UIKit reports as USB HID usage codes.

use incular_core::{Code, KeyState, KeyboardEvent, KeyboardKey, Location, Modifiers, NamedKey};

/// One key press or release as `UIKey` describes it.
#[derive(Clone, Copy, Debug)]
pub struct HardwareKey<'a> {
    /// `UIKeyboardHIDUsage`.
    pub usage: isize,
    /// What the key types with the held modifiers, and without them.
    pub characters: &'a str,
    pub unmodified: &'a str,
    /// `UIKeyModifierFlags`.
    pub modifiers: isize,
    pub down: bool,
}

/// The keyboard event of `key`, or `None` for a key that has neither a known
/// position nor a character.
#[must_use]
pub fn keyboard_event(key: HardwareKey<'_>) -> Option<KeyboardEvent> {
    let modifiers = modifiers(key.modifiers);
    // A shortcut names the key itself; Option would type a special character.
    let shortcut = modifiers.intersects(Modifiers::CONTROL | Modifiers::ALT | Modifiers::META);
    let text = if shortcut {
        key.unmodified
    } else {
        key.characters
    };
    // Keys without a character report a name such as "UIKeyInputF1".
    let text = Some(text).filter(|text| {
        !text.is_empty()
            && !text.starts_with("UIKeyInput")
            && !text.chars().any(|character| {
                character.is_control() || matches!(character, '\u{f700}'..='\u{f8ff}')
            })
    });
    let (code, named) = match position(key.usage) {
        Some(position) => position,
        None if text.is_some() => (Code::Unidentified, None),
        None => return None,
    };
    Some(KeyboardEvent {
        state: if key.down {
            KeyState::Down
        } else {
            KeyState::Up
        },
        key: match (named, text) {
            (Some(named), _) => KeyboardKey::Named(named),
            (None, Some(text)) => KeyboardKey::Character(text.to_owned()),
            (None, None) => KeyboardKey::Named(NamedKey::Unidentified),
        },
        location: location(key.usage),
        code,
        modifiers,
        ..KeyboardEvent::default()
    })
}

/// `UIKeyModifierFlags` bits.
fn modifiers(flags: isize) -> Modifiers {
    let mut modifiers = Modifiers::empty();
    for (bit, modifier) in [
        (16, Modifiers::CAPS_LOCK),
        (17, Modifiers::SHIFT),
        (18, Modifiers::CONTROL),
        (19, Modifiers::ALT),
        (20, Modifiers::META),
    ] {
        if flags & (1 << bit) != 0 {
            modifiers |= modifier;
        }
    }
    modifiers
}

const fn location(usage: isize) -> Location {
    match usage {
        0x54..=0x63 | 0x67 | 0x85 => Location::Numpad,
        0xE0..=0xE3 => Location::Left,
        0xE4..=0xE7 => Location::Right,
        _ => Location::Standard,
    }
}

/// The physical key of a HID usage, with its named key when it types no
/// character.
#[rustfmt::skip]
fn position(usage: isize) -> Option<(Code, Option<NamedKey>)> {
    use Code as C;
    use NamedKey as N;
    const LETTERS: [Code; 26] = [
        C::KeyA, C::KeyB, C::KeyC, C::KeyD, C::KeyE, C::KeyF, C::KeyG, C::KeyH, C::KeyI,
        C::KeyJ, C::KeyK, C::KeyL, C::KeyM, C::KeyN, C::KeyO, C::KeyP, C::KeyQ, C::KeyR,
        C::KeyS, C::KeyT, C::KeyU, C::KeyV, C::KeyW, C::KeyX, C::KeyY, C::KeyZ,
    ];
    // HID counts 1 to 9 and then 0.
    const DIGITS: [Code; 10] = [
        C::Digit1, C::Digit2, C::Digit3, C::Digit4, C::Digit5,
        C::Digit6, C::Digit7, C::Digit8, C::Digit9, C::Digit0,
    ];
    const NUMPAD: [Code; 10] = [
        C::Numpad1, C::Numpad2, C::Numpad3, C::Numpad4, C::Numpad5,
        C::Numpad6, C::Numpad7, C::Numpad8, C::Numpad9, C::Numpad0,
    ];
    const FUNCTION: [(Code, NamedKey); 24] = [
        (C::F1, N::F1), (C::F2, N::F2), (C::F3, N::F3), (C::F4, N::F4), (C::F5, N::F5),
        (C::F6, N::F6), (C::F7, N::F7), (C::F8, N::F8), (C::F9, N::F9), (C::F10, N::F10),
        (C::F11, N::F11), (C::F12, N::F12), (C::F13, N::F13), (C::F14, N::F14), (C::F15, N::F15),
        (C::F16, N::F16), (C::F17, N::F17), (C::F18, N::F18), (C::F19, N::F19), (C::F20, N::F20),
        (C::F21, N::F21), (C::F22, N::F22), (C::F23, N::F23), (C::F24, N::F24),
    ];
    let index = |first: isize| usize::try_from(usage - first).unwrap_or(0);
    let named = |(code, key): (Code, NamedKey)| (code, Some(key));
    let (code, key) = match usage {
        0x04..=0x1D => return Some((LETTERS[index(0x04)], None)),
        0x1E..=0x27 => return Some((DIGITS[index(0x1E)], None)),
        0x59..=0x62 => return Some((NUMPAD[index(0x59)], None)),
        0x3A..=0x45 => return Some(named(FUNCTION[index(0x3A)])),
        0x68..=0x73 => return Some(named(FUNCTION[index(0x68) + 12])),
        0x2C => (C::Space, None),
        0x2D => (C::Minus, None),
        0x2E => (C::Equal, None),
        0x2F => (C::BracketLeft, None),
        0x30 => (C::BracketRight, None),
        0x31 => (C::Backslash, None),
        0x33 => (C::Semicolon, None),
        0x34 => (C::Quote, None),
        0x35 => (C::Backquote, None),
        0x36 => (C::Comma, None),
        0x37 => (C::Period, None),
        0x38 => (C::Slash, None),
        0x54 => (C::NumpadDivide, None),
        0x55 => (C::NumpadMultiply, None),
        0x56 => (C::NumpadSubtract, None),
        0x57 => (C::NumpadAdd, None),
        0x63 => (C::NumpadDecimal, None),
        0x64 => (C::IntlBackslash, None),
        0x67 => (C::NumpadEqual, None),
        0x85 => (C::NumpadComma, None),
        0x87 => (C::IntlRo, None),
        0x89 => (C::IntlYen, None),
        0x28 => (C::Enter, Some(N::Enter)),
        0x29 => (C::Escape, Some(N::Escape)),
        0x2A => (C::Backspace, Some(N::Backspace)),
        0x2B => (C::Tab, Some(N::Tab)),
        0x39 => (C::CapsLock, Some(N::CapsLock)),
        0x46 => (C::PrintScreen, Some(N::PrintScreen)),
        0x47 => (C::ScrollLock, Some(N::ScrollLock)),
        0x48 => (C::Pause, Some(N::Pause)),
        0x49 => (C::Insert, Some(N::Insert)),
        0x4A => (C::Home, Some(N::Home)),
        0x4B => (C::PageUp, Some(N::PageUp)),
        0x4C => (C::Delete, Some(N::Delete)),
        0x4D => (C::End, Some(N::End)),
        0x4E => (C::PageDown, Some(N::PageDown)),
        0x4F => (C::ArrowRight, Some(N::ArrowRight)),
        0x50 => (C::ArrowLeft, Some(N::ArrowLeft)),
        0x51 => (C::ArrowDown, Some(N::ArrowDown)),
        0x52 => (C::ArrowUp, Some(N::ArrowUp)),
        0x53 => (C::NumLock, Some(N::NumLock)),
        0x58 => (C::NumpadEnter, Some(N::Enter)),
        0x65 => (C::ContextMenu, Some(N::ContextMenu)),
        0x75 => (C::Help, Some(N::Help)),
        0x88 => (C::KanaMode, Some(N::KanaMode)),
        0x8A => (C::Convert, Some(N::Convert)),
        0x8B => (C::NonConvert, Some(N::NonConvert)),
        0x90 => (C::Lang1, Some(N::HangulMode)),
        0x91 => (C::Lang2, Some(N::HanjaMode)),
        0xE0 => (C::ControlLeft, Some(N::Control)),
        0xE1 => (C::ShiftLeft, Some(N::Shift)),
        0xE2 => (C::AltLeft, Some(N::Alt)),
        0xE3 => (C::MetaLeft, Some(N::Meta)),
        0xE4 => (C::ControlRight, Some(N::Control)),
        0xE5 => (C::ShiftRight, Some(N::Shift)),
        0xE6 => (C::AltRight, Some(N::Alt)),
        0xE7 => (C::MetaRight, Some(N::Meta)),
        _ => return None,
    };
    Some((code, key))
}
