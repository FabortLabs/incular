use super::{Code, Key, NamedKey};

const LETTERS: [Code; 26] = [
    Code::KeyA,
    Code::KeyB,
    Code::KeyC,
    Code::KeyD,
    Code::KeyE,
    Code::KeyF,
    Code::KeyG,
    Code::KeyH,
    Code::KeyI,
    Code::KeyJ,
    Code::KeyK,
    Code::KeyL,
    Code::KeyM,
    Code::KeyN,
    Code::KeyO,
    Code::KeyP,
    Code::KeyQ,
    Code::KeyR,
    Code::KeyS,
    Code::KeyT,
    Code::KeyU,
    Code::KeyV,
    Code::KeyW,
    Code::KeyX,
    Code::KeyY,
    Code::KeyZ,
];

/// The letter `a` to `z` that a shortcut such as Ctrl+Z calls a key, which is
/// the key's `LogicalKeyboardKey` in Flutter.
///
/// It is the letter the key types, in either case: on a French keyboard the
/// key left of X is `w`, whatever its `code` says. A keyboard for another
/// script has no such letters, so there a key goes by the letter that a US
/// keyboard has in its place, and Ctrl+C works on a Russian one. So does a key
/// whose character the system did not report. Any other key has no letter,
/// among them the ones that type `é` or `;` where a US keyboard has a letter.
#[must_use]
pub fn shortcut_letter(key: &Key, code: Code) -> Option<char> {
    let by_position = match key {
        // An input method hides the key it handles behind `Process`.
        Key::Named(NamedKey::Unidentified | NamedKey::Process) => true,
        Key::Named(_) => false,
        Key::Character(text) => {
            let mut characters = text.chars();
            let first = characters.next()?;
            if first.is_ascii_alphabetic() {
                let only = characters.next().is_none();
                return only.then_some(first.to_ascii_lowercase());
            }
            // Control turns a letter into a control character on some systems.
            first.is_control() || is_of_another_script(first)
        }
    };
    if !by_position {
        return None;
    }
    let index = LETTERS.iter().position(|&letter| letter == code)?;
    Some(char::from(b'a' + u8::try_from(index).ok()?))
}

/// Whether only a keyboard for a script other than Latin types `character`.
/// Greek is the first such block. The later blocks listed here hold Latin
/// letters, or symbols that any keyboard may have.
const fn is_of_another_script(character: char) -> bool {
    character >= '\u{370}'
        && !matches!(
            character,
            '\u{1d00}'..='\u{1dbf}'
                | '\u{1e00}'..='\u{1eff}'
                | '\u{2000}'..='\u{2bff}'
                | '\u{2c60}'..='\u{2c7f}'
                | '\u{a720}'..='\u{a7ff}'
                | '\u{ab30}'..='\u{ab6f}'
                | '\u{e000}'..='\u{f8ff}'
                | '\u{fb00}'..='\u{fb06}'
        )
}
