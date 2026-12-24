//! Where the caret will be once a field moved it, for the reader to say
//! before the field answers.

use super::action;

/// The next caret offset. Offsets count UTF-16 units.
pub(super) fn predict(text: &str, caret: usize, granularity: i32, forward: bool) -> usize {
    let units: Vec<u16> = text.encode_utf16().collect();
    let caret = caret.min(units.len());
    match (granularity, forward) {
        (action::BY_CHARACTER, true) => (caret + 1).min(units.len()),
        (action::BY_CHARACTER, false) => caret.saturating_sub(1),
        (action::BY_WORD, true) => word_ends(text)
            .filter(|&end| end > caret)
            // The first is the end of the word the caret is in.
            .nth(1)
            .unwrap_or(units.len()),
        (action::BY_WORD, false) => word_starts(text)
            .take_while(|&start| start < caret)
            .last()
            .unwrap_or(caret),
        (action::BY_LINE, true) => (caret + 1..units.len())
            .find(|&at| units[at] == NEWLINE)
            .unwrap_or(units.len()),
        (action::BY_LINE, false) => (0..caret)
            .rev()
            .find(|&at| units[at] == NEWLINE)
            .unwrap_or(0),
        (action::BY_PARAGRAPH | action::BY_PAGE, true) => units.len(),
        (action::BY_PARAGRAPH | action::BY_PAGE, false) => 0,
        _ => caret,
    }
}

const NEWLINE: u16 = b'\n' as u16;

/// Each character with its offset, the offset after it, and its neighbors.
fn letters(text: &str) -> impl Iterator<Item = (usize, usize, Option<char>, Option<char>)> {
    let mut offset = 0;
    let mut before = None;
    let mut characters = text.chars().peekable();
    std::iter::from_fn(move || {
        loop {
            let character = characters.next()?;
            let start = offset;
            offset += character.len_utf16();
            let previous = before.replace(character);
            if character.is_alphabetic() {
                return Some((start, offset, previous, characters.peek().copied()));
            }
        }
    })
}

fn is_word(character: Option<char>) -> bool {
    character.is_some_and(|character| character.is_alphanumeric() || character == '_')
}

fn word_ends(text: &str) -> impl Iterator<Item = usize> {
    letters(text).filter_map(|(_, end, _, next)| (!is_word(next)).then_some(end))
}

fn word_starts(text: &str) -> impl Iterator<Item = usize> {
    letters(text).filter_map(|(start, _, previous, _)| (!is_word(previous)).then_some(start))
}
