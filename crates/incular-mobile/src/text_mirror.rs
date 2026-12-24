//! The focused field's value as an input method that edits the text itself
//! sees it.
//!
//! UIKit's `UITextInput` asks the app for its text and tells it what to
//! change, one call at a time and between frames, so the iOS shell keeps this
//! mirror and reports its whole state after each edit. The edits follow
//! Flutter's `FlutterTextInputView`. Offsets are UTF-16 code units, as
//! `NSString` counts them.

use crate::text_offsets::{utf8_offset, utf16_offset};
use icu_properties::{CodePointSetData, props::Emoji};
use icu_segmenter::GraphemeClusterSegmenter;
use incular_platform::TextInputState;
use std::ops::Range;

/// What [`TextMirror::set_state`] changed, for the input method to be told.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MirrorChange {
    pub text: bool,
    pub selection: bool,
}

/// The text, selection and composing range of one field.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextMirror {
    text: Vec<u16>,
    selection: Range<usize>,
    marked: Option<Range<usize>>,
    /// The emoji the last delete removed. iOS sometimes follows with its
    /// first code unit alone (flutter/flutter#111494).
    deleted_emoji: Vec<u16>,
}

impl TextMirror {
    /// The number of UTF-16 code units.
    #[must_use]
    pub fn len(&self) -> usize {
        self.text.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    #[must_use]
    pub fn selection(&self) -> Range<usize> {
        self.selection.clone()
    }

    /// The composing text, when an input method is composing.
    #[must_use]
    pub fn marked(&self) -> Option<Range<usize>> {
        self.marked.clone()
    }

    /// The text in `range`, cut to what exists.
    #[must_use]
    pub fn text_in(&self, range: Range<usize>) -> String {
        String::from_utf16_lossy(&self.text[self.clamp(range)])
    }

    /// The value in the runtime's terms. Half a surrogate pair, which an
    /// input method can leave behind for a moment, becomes U+FFFD.
    #[must_use]
    pub fn state(&self) -> TextInputState {
        let text = String::from_utf16_lossy(&self.text);
        let offset = |utf16| utf8_offset(&text, utf16);
        TextInputState {
            selection_start: offset(self.selection.start),
            selection_end: offset(self.selection.end),
            composing: self
                .marked
                .as_ref()
                .map(|range| (offset(range.start), offset(range.end))),
            text: text.into(),
        }
    }

    /// Takes the field's value after the app changed it.
    pub fn set_state(&mut self, state: &TextInputState) -> MirrorChange {
        let text = &*state.text;
        let changed = !text.encode_utf16().eq(self.text.iter().copied());
        if changed {
            self.text.clear();
            self.text.extend(text.encode_utf16());
        }
        let range = |a: usize, b: usize| {
            utf16_offset(text, a.min(b).min(text.len()))
                ..utf16_offset(text, a.max(b).min(text.len()))
        };
        self.marked = state
            .composing
            .map(|(start, end)| range(start, end))
            .filter(|range| !range.is_empty());
        let selection = range(state.selection_start, state.selection_end);
        let selected = selection != self.selection;
        if selected {
            self.selection = self.snap(selection);
        }
        MirrorChange {
            text: changed,
            selection: selected,
        }
    }

    /// Selects `range`, moved off the middle of a character.
    pub fn set_selection(&mut self, range: Range<usize>) {
        self.selection = self.snap(range);
    }

    /// Replaces `range` and puts the caret after `text`, ending composition.
    pub fn replace(&mut self, range: Range<usize>, text: &[u16]) {
        let caret = range.start + text.len();
        let range = self.clamp(range);
        self.text.splice(range, text.iter().copied());
        self.selection = self.snap(caret..caret);
        self.marked = None;
    }

    /// Starts a new edit, after which a lone code unit means itself again.
    pub fn begin_edit(&mut self) {
        self.deleted_emoji.clear();
    }

    /// Types `text` over the composing text, or over the selection.
    pub fn insert(&mut self, text: &[u16]) {
        let restored = match text {
            [unit] if is_surrogate(*unit) && self.deleted_emoji.first() == Some(unit) => {
                std::mem::take(&mut self.deleted_emoji)
            }
            _ => Vec::new(),
        };
        let text = if restored.is_empty() { text } else { &restored };
        let range = self.marked.clone().unwrap_or_else(|| self.selection());
        self.replace(range, text);
    }

    /// Deletes the selection, or what a backspace at the caret removes: a
    /// whole emoji, otherwise one code point, since Thai and other scripts
    /// delete a character's marks one at a time. Returns whether anything was
    /// there to delete.
    pub fn delete_backward(&mut self) -> bool {
        let range = if self.selection.is_empty() {
            let caret = self.selection.start.min(self.len());
            let Some(last) = caret.checked_sub(1) else {
                return false;
            };
            let character = self.character_at(last);
            if self.is_emoji(&character) {
                character.start..caret
            } else if is_low_surrogate(self.text[last])
                && last > 0
                && is_high_surrogate(self.text[last - 1])
            {
                last - 1..caret
            } else {
                last..caret
            }
        } else {
            self.clamp(self.selection())
        };
        if range.is_empty() {
            return false;
        }
        if self.is_emoji(&range) {
            let first = self.character_at(range.start);
            self.deleted_emoji = self.text[first.start..first.end.min(range.end)].to_vec();
        }
        self.replace(range, &[]);
        true
    }

    /// Replaces the composing text, or the selection when there is none, with
    /// `text` and selects `selected` within it.
    pub fn set_marked(&mut self, text: &[u16], selected: Range<usize>) {
        let replaced = self.clamp(self.marked.clone().unwrap_or_else(|| self.selection()));
        let start = replaced.start;
        self.text.splice(replaced, text.iter().copied());
        self.marked = (!text.is_empty()).then(|| start..start + text.len());
        self.selection = self.snap(start + selected.start..start + selected.end);
    }

    /// Keeps the composing text as typed. Returns whether there was any.
    pub fn unmark(&mut self) -> bool {
        self.marked.take().is_some()
    }

    /// The position `by` characters from `position`, or `None` when that many
    /// code units would leave the text.
    #[must_use]
    pub fn offset(&self, position: usize, by: isize) -> Option<usize> {
        let target = position.checked_add_signed(by)?;
        if target > self.len() {
            return None;
        }
        let mut position = position;
        for _ in 0..by.unsigned_abs() {
            let next = if by < 0 {
                self.previous(position)
            } else {
                self.next(position)
            };
            if next == position {
                break;
            }
            position = next;
        }
        Some(position)
    }

    /// The end of the character at `position`.
    #[must_use]
    pub fn next(&self, position: usize) -> usize {
        (position + self.character_at(position).len()).min(self.len())
    }

    /// The start of the character before `position`.
    #[must_use]
    pub fn previous(&self, position: usize) -> usize {
        self.character_at(position.min(self.len()).saturating_sub(1))
            .start
    }

    /// The user-perceived character that holds the code unit at `index`,
    /// empty at the end of the text.
    #[must_use]
    pub fn character_at(&self, index: usize) -> Range<usize> {
        if index >= self.len() {
            return self.len()..self.len();
        }
        // Characters do not cross a line break, so a long document is not
        // segmented from its start.
        let line = self.line_at(index);
        let line_end = (line.end + 1).min(self.len());
        let units = &self.text[line.start..line_end];
        let mut start = line.start;
        for boundary in GraphemeClusterSegmenter::new()
            .segment_utf16(units)
            .map(|boundary| line.start + boundary)
        {
            if boundary > index {
                return start..boundary;
            }
            start = boundary;
        }
        start..line_end
    }

    /// The line that holds `position`, without its line break.
    #[must_use]
    pub fn line_at(&self, position: usize) -> Range<usize> {
        const BREAK: u16 = b'\n' as u16;
        let position = position.min(self.len());
        let start = self.text[..position]
            .iter()
            .rposition(|unit| *unit == BREAK)
            .map_or(0, |index| index + 1);
        let end = self.text[position..]
            .iter()
            .position(|unit| *unit == BREAK)
            .map_or(self.len(), |index| position + index);
        start..end
    }

    fn clamp(&self, range: Range<usize>) -> Range<usize> {
        let start = range.start.min(self.len());
        start..range.end.clamp(start, self.len())
    }

    /// Clamps `range`, and moves it to the start of the character it begins
    /// in without changing its length.
    fn snap(&self, range: Range<usize>) -> Range<usize> {
        let range = self.clamp(range);
        let start = if range.start < self.len() {
            self.character_at(range.start).start
        } else {
            range.start
        };
        start..start + range.len()
    }

    /// Whether the character at the start of `range` is an emoji.
    fn is_emoji(&self, range: &Range<usize>) -> bool {
        char::decode_utf16(self.text[range.clone()].iter().copied())
            .next()
            .and_then(Result::ok)
            .is_some_and(|character| CodePointSetData::new::<Emoji>().contains(character))
    }
}

const fn is_high_surrogate(unit: u16) -> bool {
    matches!(unit, 0xD800..=0xDBFF)
}

const fn is_low_surrogate(unit: u16) -> bool {
    matches!(unit, 0xDC00..=0xDFFF)
}

const fn is_surrogate(unit: u16) -> bool {
    matches!(unit, 0xD800..=0xDFFF)
}
