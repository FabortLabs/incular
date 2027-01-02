//! AppKit's document coordinates and native edits, independent of Objective-C.

use incular_platform::{
    TextInputConfiguration, TextInputReplacement, TextInputState, TextInputType,
    exact_utf16_byte_offset,
};

pub(crate) fn supports_document_input(configuration: &TextInputConfiguration) -> bool {
    configuration.enabled
        && !configuration.read_only
        && !configuration.obscure_text
        && !matches!(
            configuration.input_type,
            TextInputType::Password | TextInputType::NumberPassword { .. }
        )
        && configuration.traits.enable_ime_personalized_learning
}

pub(crate) fn utf16_range(text: &str, a: usize, b: usize) -> Option<(usize, usize)> {
    let start = a.min(b);
    let end = a.max(b);
    let base = text.get(..start)?.encode_utf16().count();
    let length = text.get(start..end)?.encode_utf16().count();
    Some((base, base + length))
}

pub(crate) fn selection(state: &TextInputState) -> Option<(usize, usize)> {
    utf16_range(&state.text, state.selection_start, state.selection_end)
}

pub(crate) fn marked(state: &TextInputState) -> Option<(usize, usize)> {
    let (a, b) = state.composing?;
    (a != b).then_some(utf16_range(&state.text, a, b)?)
}

/// A programmatic/formatter correction that invalidates the native mark.
pub(crate) fn invalidates_mark(previous: &TextInputState, next: &TextInputState) -> bool {
    previous.composing.is_some()
        && (previous.composing != next.composing || previous.text != next.text)
}

pub(crate) fn replacement_range(
    state: &TextInputState,
    explicit: Option<(usize, usize)>,
) -> Option<(usize, usize)> {
    let (start, end) = explicit
        .or_else(|| marked(state))
        .or_else(|| selection(state))?;
    if start > end {
        return None;
    }
    exact_utf16_byte_offset(&state.text, start)?;
    exact_utf16_byte_offset(&state.text, end)?;
    Some((start, end))
}

/// AppKit reports a marked selection relative to the new marked string.
/// An absent selection commits the insertion and collapses the caret.
pub(crate) fn edit(
    state: &TextInputState,
    explicit: Option<(usize, usize)>,
    text: String,
    marked_selection: Option<(usize, usize)>,
) -> Option<(TextInputReplacement, TextInputState)> {
    let range = replacement_range(state, explicit)?;
    let end = range.0.checked_add(text.encode_utf16().count())?;
    let (selection, composing) = match marked_selection {
        Some((a, b)) => {
            if a > b {
                return None;
            }
            // IMEs may send offsets after the end of replacement text.
            // Clamp there, never into the adjacent document.
            let count = end - range.0;
            let (a, b) = (a.min(count), b.min(count));
            exact_utf16_byte_offset(&text, a)?;
            exact_utf16_byte_offset(&text, b)?;
            (
                (range.0 + a, range.0 + b),
                (range.0 != end).then_some((range.0, end)),
            )
        }
        None => ((end, end), None),
    };
    let replacement = TextInputReplacement {
        expected: state.clone(),
        range,
        text,
        selection,
        composing,
    };
    let next = replacement.apply()?;
    Some((replacement, next))
}

pub(crate) fn unmark(state: &TextInputState) -> Option<(TextInputReplacement, TextInputState)> {
    marked(state)?;
    // A zero-length insertion leaves the document untouched but clears the
    // composing range and preserves the original selection direction.
    let offset = state
        .text
        .get(..state.selection_start)?
        .encode_utf16()
        .count();
    let extent = state
        .text
        .get(..state.selection_end)?
        .encode_utf16()
        .count();
    let replacement = TextInputReplacement {
        expected: state.clone(),
        range: (offset, offset),
        text: String::new(),
        selection: (offset, extent),
        composing: None,
    };
    let next = replacement.apply()?;
    Some((replacement, next))
}

/// The normal Winit keyboard path should get plain key text once, including
/// modifier/shortcut routing. Explicit edits and compositions must instead
/// be consumed by the native text-input path.
pub(crate) fn forward_plain_key(
    key_text: Option<&str>,
    text: &str,
    explicit: bool,
    composing: bool,
) -> bool {
    !explicit && !composing && key_text == Some(text)
}

/// Unmarked, range-less system text is not a keyboard control command.
pub(crate) fn direct_plain_text(text: &str) -> bool {
    text.chars().next().is_some_and(|ch| !ch.is_control())
}

/// The inherited Winit IME callbacks must only see the still-active
/// private editor. A cleared attachment or a hidden/private transition
/// cannot emit an ownerless preedit into a subsequent editor.
pub(crate) fn forward_private_ime(
    active: bool,
    resetting: bool,
    attachment: Option<(bool, bool)>,
) -> bool {
    active && !resetting && attachment.is_some_and(|(shown, private)| shown && private)
}

/// Private editors can take a plain native insertion without disclosing
/// their document. Winit already handles key presses and marked commits;
/// explicit ranges cannot be safely applied without the surrounding text.
pub(crate) fn private_insertion_allowed(during_key: bool, marked: bool, unspecified: bool) -> bool {
    !during_key && !marked && unspecified
}

/// Output of one native key interpretation. An ordinary key or command goes
/// through Winit (and the application's shortcut system), while native
/// edits/IME commands that consumed it do not create a second key/text packet.
#[derive(Default)]
pub(crate) struct KeyOutput {
    pub(crate) plain: bool,
    pub(crate) command: bool,
    pub(crate) edited: bool,
}

impl KeyOutput {
    pub(crate) fn forward(&self, handled: bool, composing: bool, key_equivalent: bool) -> bool {
        !self.edited && (self.plain || self.command || (!composing && (!handled || key_equivalent)))
    }
}

pub(crate) fn substring(
    state: &TextInputState,
    start: usize,
    length: usize,
) -> Option<(&str, (usize, usize))> {
    let byte = exact_utf16_byte_offset(&state.text, start)?;
    if byte == state.text.len() {
        return None;
    }
    let length = length.min(65_536);
    let mut units = 0;
    let mut end_byte = byte;
    for ch in state.text[byte..].chars() {
        if units + ch.len_utf16() > length {
            break;
        }
        units += ch.len_utf16();
        end_byte += ch.len_utf8();
    }
    Some((&state.text[byte..end_byte], (start, start + units)))
}
