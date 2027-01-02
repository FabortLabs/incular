//! Exact, client-scoped native replacement of a UTF-16 document range.

use crate::TextInputState;

/// A native input method's edit relative to the last editor snapshot it saw.
/// Ranges are ordered, end-exclusive UTF-16 offsets. Selection and composing
/// offsets refer to the resulting document, not the removed text.
///
/// The snapshot lets a host reject an edit after intervening programmatic
/// changes, focus transitions or another edit. Never construct this event
/// from an obscured field's surrounding text.
#[derive(Clone, PartialEq, Eq)]
pub struct TextInputReplacement {
    pub expected: TextInputState,
    pub range: (usize, usize),
    pub text: String,
    pub selection: (usize, usize),
    pub composing: Option<(usize, usize)>,
}

impl std::fmt::Debug for TextInputReplacement {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Do not log document or replacement contents.
        f.debug_struct("TextInputReplacement")
            .field("range", &self.range)
            .field("selection", &self.selection)
            .field("composing", &self.composing)
            .finish_non_exhaustive()
    }
}

/// Strict conversion, including rejection of an offset between surrogate
/// halves. Unlike caret projection, an invalid replacement may not round.
#[must_use]
pub fn exact_utf16_byte_offset(text: &str, units: usize) -> Option<usize> {
    let mut remaining = units;
    for (byte, ch) in text.char_indices() {
        if remaining == 0 {
            return Some(byte);
        }
        remaining = remaining.checked_sub(ch.len_utf16())?;
    }
    (remaining == 0).then_some(text.len())
}

impl TextInputReplacement {
    /// Returns the proposed editing state, with byte offsets as required by
    /// the portable editing-state channel. Invalid ranges change nothing.
    #[must_use]
    pub fn apply(&self) -> Option<TextInputState> {
        let (start, end) = self.range;
        if start > end || self.composing.is_some_and(|(a, b)| a > b) {
            return None;
        }
        let old = &self.expected.text;
        if !old.is_char_boundary(self.expected.selection_start)
            || !old.is_char_boundary(self.expected.selection_end)
            || self
                .expected
                .composing
                .is_some_and(|(a, b)| a > b || !old.is_char_boundary(a) || !old.is_char_boundary(b))
        {
            return None;
        }
        let start = exact_utf16_byte_offset(old, start)?;
        let end = exact_utf16_byte_offset(old, end)?;
        let capacity = (old.len() - (end - start)).checked_add(self.text.len())?;
        let mut text = String::new();
        text.try_reserve_exact(capacity).ok()?;
        text.push_str(&old[..start]);
        text.push_str(&self.text);
        text.push_str(&old[end..]);
        let selection_start = exact_utf16_byte_offset(&text, self.selection.0)?;
        let selection_end = exact_utf16_byte_offset(&text, self.selection.1)?;
        let composing = match self.composing {
            Some((a, b)) => Some((
                exact_utf16_byte_offset(&text, a)?,
                exact_utf16_byte_offset(&text, b)?,
            )),
            None => None,
        };
        Some(TextInputState {
            text: text.into(),
            selection_start,
            selection_end,
            composing,
        })
    }
}
