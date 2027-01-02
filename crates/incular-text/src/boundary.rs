//! Text boundaries used by keyboard caret movement and deletion.
//!
//! Character, word, paragraph, and document boundaries use the unchanged
//! UTF-8 text. A line boundary additionally depends on the layout.
//! This mirrors Flutter's logical boundaries without exposing UTF-16 indices.

use std::{cell::RefCell, rc::Rc};

use icu_properties::{
    CodePointMapData,
    props::{GeneralCategory, GraphemeClusterBreak},
};
use icu_segmenter::GraphemeClusterSegmenter;

use crate::{TextGeometry, TextLineRef, TextRange};

type WordBreaks = Rc<dyn Fn(&str) -> Option<Vec<usize>>>;

thread_local! {
    static WORD_SEGMENTER: RefCell<Option<WordBreaks>> = const { RefCell::new(None) };
}

/// Replaces word segmentation on the calling (UI) thread. `segment` returns
/// the ascending UTF-8 byte offsets of a text's word boundaries, including
/// `0` and its length, or `None` to use the built-in segmenter.
///
/// The built-in segmenter follows UAX #29 everywhere. Native targets also
/// segment Chinese, Japanese, Thai, Lao, Khmer and Burmese by dictionary:
/// Windows, macOS, iOS and Android with the platform's own segmenter, unless
/// the `bundled-dictionaries` feature links ICU4X's, and other targets with
/// ICU4X's. The web host supplies the browser's word segmenter.
pub fn set_word_segmenter(segment: impl Fn(&str) -> Option<Vec<usize>> + 'static) {
    WORD_SEGMENTER.set(Some(Rc::new(segment)));
}

fn host_word_boundaries(text: &str) -> Option<Vec<usize>> {
    if let Some(segment) = WORD_SEGMENTER.with_borrow(Clone::clone)
        && let Some(boundaries) = segment(text)
    {
        return Some(boundaries);
    }
    #[cfg(incular_host_segmentation)]
    if !text.is_ascii()
        && let Some(boundaries) = crate::host_segmentation::word_boundaries(text)
    {
        return Some(boundaries);
    }
    None
}

// UAX #29 always breaks between an ASCII space and an ASCII letter
// (WB999). Neither is ignored by WB4 or needs context from the other
// side. Restart there, never in the middle of a word or dictionary run.
// Keep one earlier visible word for assistive backward movement. If a
// short search can't prove both breaks, keep all of the original context.
fn word_scan_start(text: &str, offset: usize) -> usize {
    if offset < 4 {
        return 0;
    }
    let bytes = text.as_bytes();
    let mut seen = false;
    for index in (1..=offset.min(text.len().saturating_sub(1)))
        .rev()
        .take(256)
    {
        if bytes[index - 1] == b' ' && bytes[index].is_ascii_alphabetic() {
            if seen {
                return index;
            }
            seen = true;
        }
    }
    0
}

fn builtin_word_boundaries(text: &str, position: usize) -> impl Iterator<Item = usize> {
    let start = word_scan_start(text, position);
    #[cfg(any(
        feature = "bundled-dictionaries",
        not(any(incular_host_segmentation, target_arch = "wasm32"))
    ))]
    let segmenter = incular_segmenter::word_segmenter(incular_segmenter::Dictionaries::for_text(
        &text[start..],
    ));
    // Windows, Apple platforms, Android and the web segment complex scripts
    // with the host unless the dictionaries are bundled, so their built-in
    // segmenter has none.
    #[cfg(all(
        not(feature = "bundled-dictionaries"),
        any(incular_host_segmentation, target_arch = "wasm32")
    ))]
    let segmenter = icu_segmenter::WordSegmenter::new_for_non_complex_scripts(
        icu_segmenter::options::WordBreakInvariantOptions::default(),
    );
    segmenter
        .segment_str(&text[start..])
        .map(move |offset| start + offset)
}

fn uses_host_words(text: &str) -> bool {
    WORD_SEGMENTER.with_borrow(Option::is_some)
        || (cfg!(incular_host_segmentation) && !text.is_ascii())
}

/// The string-only boundary kinds a caret can move or delete by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextBoundaryKind {
    /// Grapheme clusters (`CharacterBoundary`).
    Character,
    /// Words with spaces and punctuation skipped (`moveByWordBoundary`).
    Word,
    /// Paragraphs ended by a line terminator (`ParagraphBoundary`).
    Paragraph,
    /// The whole text (`DocumentBoundary`).
    Document,
}

impl TextBoundaryKind {
    /// Flutter's `TextBoundary.getLeadingTextBoundaryAt`: the boundary at or
    /// before `position`, or `None` when there is none.
    #[must_use]
    pub fn leading_at(self, text: &str, position: isize) -> Option<usize> {
        match self {
            Self::Character => character_at(text, position).0,
            Self::Word => (position >= 0).then(|| word_move(text, position, false)),
            Self::Paragraph => paragraph_leading(text, position),
            Self::Document => (position >= 0).then_some(0),
        }
    }

    /// Flutter's `TextBoundary.getTrailingTextBoundaryAt`: the boundary after
    /// `position`, or `None` when there is none.
    #[must_use]
    pub fn trailing_at(self, text: &str, position: isize) -> Option<usize> {
        match self {
            Self::Character => character_at(text, position).1,
            Self::Word => Some(word_move(text, position, true)),
            Self::Paragraph => paragraph_trailing(text, position),
            Self::Document => {
                (position < 0 || (position as usize) < text.len()).then_some(text.len())
            }
        }
    }

    /// Returns both endpoints, using `None` for an unavailable side rather
    /// than Flutter's negative sentinel. Offsets are UTF-8 byte positions.
    #[must_use]
    pub fn at(self, text: &str, position: isize) -> (Option<usize>, Option<usize>) {
        if self == Self::Character {
            return character_at(text, position);
        }
        (
            self.leading_at(text, position),
            self.trailing_at(text, position),
        )
    }

    /// Flutter's `_moveBeyondTextBoundary`: the closest boundary to `extent`
    /// that is not `extent` itself (unless already at the start or end of the
    /// text), in the given direction.
    #[must_use]
    pub fn move_beyond(self, text: &str, extent: usize, forward: bool) -> usize {
        let extent = text.floor_char_boundary(extent);
        if forward {
            self.trailing_at(text, extent as isize)
                .unwrap_or(text.len())
        } else {
            // x - 1 avoids getting stuck at a boundary that maps to itself.
            self.leading_at(text, previous_unit(text, extent))
                .unwrap_or(0)
        }
    }
}

/// Logical boundaries of already laid-out lines. A hard line terminator
/// belongs to the preceding line for selection, but is excluded from the
/// returned text range.
pub struct LineBoundary<'a> {
    layout: &'a dyn TextGeometry,
}

impl<'a> LineBoundary<'a> {
    #[must_use]
    pub fn new(layout: &'a dyn TextGeometry) -> Self {
        Self { layout }
    }

    /// Returns the containing line, clamping negative input to the start.
    #[must_use]
    pub fn at(&self, position: isize) -> Option<TextRange> {
        let line = self.line_at(position)?;
        Some(TextRange::new(line.start(), line.caret_end()))
    }

    /// Returns the measured line corresponding to the logical boundary.
    #[must_use]
    pub fn line_at(&self, position: isize) -> Option<TextLineRef<'a>> {
        let position = position.max(0) as usize;
        let shaped = self
            .layout
            .get_line(self.layout.line_for_offset(position))?;
        if shaped.start() <= position && position <= shaped.caret_end() {
            return Some(shaped);
        }
        // line_for_offset uses half-open shaped ranges. A hard break can
        // start at caret_end even though it has no glyph in that range.
        let mut low = 0;
        let mut high = self.layout.line_count();
        while low < high {
            let middle = low + (high - low) / 2;
            if self.layout.get_line(middle)?.start() <= position {
                low = middle + 1;
            } else {
                high = middle;
            }
        }
        let line = self.layout.get_line(low.checked_sub(1)?)?;
        (position <= line.caret_end()).then_some(line)
    }

    /// Returns no leading boundary before the start of the text.
    #[must_use]
    pub fn leading_at(&self, position: isize) -> Option<usize> {
        if position < 0 {
            return None;
        }
        self.at(position).map(|range| range.start)
    }

    /// Returns the last text position on the containing line.
    #[must_use]
    pub fn trailing_at(&self, position: isize) -> Option<usize> {
        self.at(position).map(|range| range.end)
    }
}

/// The byte offset one character before `offset`, or -1 at the start.
fn previous_unit(text: &str, offset: usize) -> isize {
    text[..offset]
        .char_indices()
        .next_back()
        .map_or(-1, |(index, _)| index as isize)
}

fn clamp_position(text: &str, position: isize) -> usize {
    text.floor_char_boundary(position.max(0) as usize)
}

// ----- Character -----

fn character_at(text: &str, position: isize) -> (Option<usize>, Option<usize>) {
    character_in_slice::<true>(text, position)
}

/// As for the whole string, but return no boundaries if the grapheme
/// depends on context before the slice. A caller with more text after
/// the slice must also reject a stop at its artificial end.
pub(crate) fn character_in_slice<const STARTS_AT_BREAK: bool>(
    text: &str,
    position: isize,
) -> (Option<usize>, Option<usize>) {
    if position < 0 {
        return (None, Some(0));
    }
    let position = clamp_position(text, position);
    if position >= text.len() {
        return (Some(text.len()), None);
    }
    if position == 0 && !STARTS_AT_BREAK {
        return (None, None);
    }
    // The only non-break between two ASCII scalars is CR × LF (GB3).
    // Require both neighboring boundaries: a non-ASCII Prepend or Extend
    // can make even an ASCII letter part of a larger cluster.
    let bytes = text.as_bytes();
    if bytes[position].is_ascii()
        && !matches!(bytes[position], b'\r' | b'\n')
        && (position == 0 || bytes[position - 1].is_ascii())
        && bytes.get(position + 1).is_none_or(u8::is_ascii)
    {
        return (Some(position), Some(position + 1));
    }
    let start = grapheme_scan_start(text, position);
    if start == 0 && !STARTS_AT_BREAK {
        return (None, None);
    }
    let mut leading = start;
    // The scan proved a break on the left. If this is the last scalar,
    // the end of the text supplies the other break (GB2).
    if start == position && text.ceil_char_boundary(position + 1) == text.len() {
        return (Some(position), Some(text.len()));
    }
    for relative in GraphemeClusterSegmenter::new().segment_str(&text[start..]) {
        let boundary = start + relative;
        if boundary > position {
            return (Some(leading), Some(boundary));
        }
        leading = boundary;
    }
    (Some(leading), Some(text.len()))
}

// ICU segments forward. Restart only at a guaranteed break under UAX #29:
// after LF (GB4), or between two ordinary scalars (GB999). Neither can
// split a CRLF, Indic conjunct, emoji sequence or regional-indicator pair.
// Keep this scan inside both segmenters. An out-of-line call here
// slowed flat-text CJK movement in the caret_editing benchmark.
#[inline(always)]
fn grapheme_scan_start(text: &str, position: usize) -> usize {
    let classes = CodePointMapData::<GraphemeClusterBreak>::new();
    let mut right = classes.get(
        text[position..]
            .chars()
            .next()
            .expect("position is inside the text"),
    );
    // Bound the extra work on runs with no easy break. A fixed-size suffix
    // alone would lose context, so fall back to the full string in that case.
    for (index, c) in text[..position].char_indices().rev().take(32) {
        let left = classes.get(c);
        if left == GraphemeClusterBreak::LF
            || (left == GraphemeClusterBreak::Other && right == GraphemeClusterBreak::Other)
        {
            return index + c.len_utf8();
        }
        right = left;
    }
    0
}

// ----- Word -----

fn is_newline(c: char) -> bool {
    // WordBoundary._isNewline: a carriage return is not a hard line break.
    matches!(
        c,
        '\u{000A}' | '\u{0085}' | '\u{000B}' | '\u{000C}' | '\u{2028}' | '\u{2029}'
    )
}

fn is_space_separator_or_punctuation(c: char) -> bool {
    matches!(
        CodePointMapData::<GeneralCategory>::new().get(c),
        GeneralCategory::SpaceSeparator
            | GeneralCategory::ConnectorPunctuation
            | GeneralCategory::DashPunctuation
            | GeneralCategory::OpenPunctuation
            | GeneralCategory::ClosePunctuation
            | GeneralCategory::InitialPunctuation
            | GeneralCategory::FinalPunctuation
            | GeneralCategory::OtherPunctuation
    )
}

/// `WordBoundary._skipSpacesAndPunctuations`: whether a word-break `offset`
/// is a place a word move may stop at. Breaks next to spaces or punctuation
/// are skipped, except where a hard break (text edge, newline) applies.
fn stops_at(text: &str, offset: usize, forward: bool) -> bool {
    let before = text[..offset].chars().next_back();
    let after = text[offset..].chars().next();
    // "inner" is the character before the break in the search direction.
    let (inner, outer) = if forward {
        (before, after)
    } else {
        (after, before)
    };
    let hard_break = match (inner, outer) {
        (Some(inner), Some(outer)) => is_newline(inner) || is_newline(outer),
        _ => true,
    };
    hard_break || inner.is_some_and(|c| !is_space_separator_or_punctuation(c))
}

// A host callback can decline a query or even install another segmenter.
// Keep querying it at each skipped segment, including at the end of the
// text, just as before. Only built-in segmentation can assume a single
// consistent result across all skipped boundaries.
fn host_word_move(text: &str, mut position: usize, forward: bool) -> usize {
    loop {
        let (start, end) = word_range_at(text, position);
        let boundary = if forward { end } else { start };
        if stops_at(text, boundary, forward) {
            return boundary;
        }
        position = if forward {
            end
        } else {
            text.floor_char_boundary(start - 1)
        };
    }
}

// A move may cross many whitespace and punctuation segments. Scan them
// in one segmentation pass, never restarting ICU at a partial word.
fn word_move(text: &str, position: isize, forward: bool) -> usize {
    let position = clamp_position(text, position);
    if uses_host_words(text) {
        return host_word_move(text, position, forward);
    }
    if position == text.len() {
        return position;
    }
    let mut breaks = builtin_word_boundaries(text, position);
    if forward {
        return breaks
            .find(|&offset| offset > position && stops_at(text, offset, true))
            .unwrap_or(text.len());
    }
    previous_segment(breaks, position, |_, end| stops_at(text, end, false))
        .map_or(0, |(_, end)| end)
}

// ICU yields breaks only in forward order. Check each bounded batch in
// reverse, so a query at the end of a document need not classify every
// preceding segment. Carry over the last offset to preserve crossing pairs.
fn previous_segment(
    breaks: impl Iterator<Item = usize>,
    position: usize,
    accept: impl Fn(usize, usize) -> bool,
) -> Option<(usize, usize)> {
    let mut recent = [0; 32];
    let mut count = 0;
    let mut previous = None;
    let last_match = |offsets: &[usize]| {
        offsets
            .windows(2)
            .rev()
            .find(|pair| accept(pair[0], pair[1]))
            .map(|pair| (pair[0], pair[1]))
    };
    for offset in breaks {
        if offset > position {
            break;
        }
        if count == recent.len() {
            previous = last_match(&recent).or(previous);
            recent[0] = recent[count - 1];
            count = 1;
        }
        recent[count] = offset;
        count += 1;
    }
    last_match(&recent[..count]).or(previous)
}

// ----- Paragraph -----

fn is_line_terminator(c: char) -> bool {
    matches!(
        c,
        '\u{000A}' | '\u{000B}' | '\u{000C}' | '\u{000D}' | '\u{0085}' | '\u{2028}' | '\u{2029}'
    )
}

fn paragraph_leading(text: &str, position: isize) -> Option<usize> {
    if position < 0 || text.is_empty() {
        return None;
    }
    let position = clamp_position(text, position);
    if position >= text.len() {
        return Some(text.len());
    }
    if position == 0 {
        return Some(0);
    }
    let mut index = position;
    let char_at = |index: usize| text[index..].chars().next();
    let char_before = |index: usize| text[..index].chars().next_back();
    // A CRLF pair counts as one terminator: step back over both.
    if index > 1 && char_at(index) == Some('\n') && char_before(index) == Some('\r') {
        index = previous_unit(text, index - 1).max(0) as usize;
    } else if char_at(index).is_some_and(is_line_terminator) {
        index = previous_unit(text, index).max(0) as usize;
    }
    while index > 0 {
        if let Some(c) = char_at(index)
            && is_line_terminator(c)
        {
            return Some(index + c.len_utf8());
        }
        index = previous_unit(text, index).max(0) as usize;
    }
    Some(0)
}

fn paragraph_trailing(text: &str, position: isize) -> Option<usize> {
    if text.is_empty() {
        return None;
    }
    if position < 0 {
        return Some(0);
    }
    let position = clamp_position(text, position);
    if position >= text.len() {
        return None;
    }
    let mut index = position;
    loop {
        let c = text[index..].chars().next()?;
        if is_line_terminator(c) {
            // A CRLF pair ends the paragraph after both characters.
            let next = index + c.len_utf8();
            return Some(if c == '\r' && text[next..].starts_with('\n') {
                next + 1
            } else {
                next
            });
        }
        index += c.len_utf8();
        if index == text.len() {
            return Some(index);
        }
    }
}

/// Flutter's `TextPainter.getWordBoundary`: the UAX #29 word segment that
/// contains `offset` (whitespace and punctuation runs are segments too), as
/// a `(start, end)` byte range. An offset at the end of the text yields the
/// empty range there.
#[must_use]
pub fn word_boundary_at(text: &str, offset: usize) -> (usize, usize) {
    let offset = text.floor_char_boundary(offset);
    if offset >= text.len() {
        return (text.len(), text.len());
    }
    word_range_at(text, offset)
}

fn word_range_at(text: &str, offset: usize) -> (usize, usize) {
    if let Some(bounds) = host_word_boundaries(text) {
        let next = bounds.partition_point(|&boundary| boundary <= offset);
        let (before, after) = bounds.split_at(next);
        return (
            before.last().copied().unwrap_or(0),
            after.first().copied().unwrap_or(text.len()),
        );
    }
    let mut start = 0;
    for boundary in builtin_word_boundaries(text, offset) {
        if boundary > offset {
            return (start, boundary);
        }
        start = boundary;
    }
    (start, text.len())
}

/// The next/previous visible word's beginning for an assistive cursor move.
#[doc(hidden)]
#[must_use]
pub fn accessibility_word_cursor(text: &str, offset: usize, forward: bool) -> Option<usize> {
    let offset = text.floor_char_boundary(offset);
    let visible = |start, end| {
        text.get(start..end)
            .is_some_and(|word| word.chars().any(|c| !is_layout_whitespace(c)))
    };
    if let Some(bounds) = host_word_boundaries(text) {
        let current = bounds
            .partition_point(|&boundary| boundary <= offset)
            .saturating_sub(1);
        let visible_word = |pair: &&[usize]| visible(pair[0], pair[1]);
        return if forward {
            bounds.windows(2).skip(current + 1).find(visible_word)
        } else {
            bounds.windows(2).take(current).rev().find(visible_word)
        }
        .map(|word| word[0]);
    }
    let mut breaks = builtin_word_boundaries(text, offset);
    if !forward {
        return previous_segment(breaks, offset, visible).map(|(start, _)| start);
    }
    let mut start = breaks.next()?;
    for end in breaks {
        if start > offset && visible(start, end) {
            return Some(start);
        }
        start = end;
    }
    None
}

/// Where each visible word of `text` begins, in order: the offsets at which
/// [`accessibility_word_cursor`] stops. A word runs to the next one's start,
/// so the white space after it is a part of it.
#[doc(hidden)]
#[must_use]
pub fn accessibility_word_starts(text: &str) -> Vec<usize> {
    let bounds =
        host_word_boundaries(text).unwrap_or_else(|| builtin_word_boundaries(text, 0).collect());
    bounds
        .windows(2)
        .filter(|word| {
            text.get(word[0]..word[1])
                .is_some_and(|word| word.chars().any(|c| !is_layout_whitespace(c)))
        })
        .map(|word| word[0])
        .collect()
}

/// The end of each extended grapheme cluster of `text`, in order.
#[doc(hidden)]
pub fn grapheme_ends(text: &str) -> impl Iterator<Item = usize> {
    GraphemeClusterSegmenter::new().segment_str(text).skip(1)
}

/// Flutter's `TextLayoutMetrics.isWhitespace` for one character.
#[must_use]
pub const fn is_layout_whitespace(c: char) -> bool {
    matches!(
        c as u32,
        0x0009..=0x000D
            | 0x001C..=0x0020
            | 0x00A0
            | 0x1680
            | 0x2000..=0x200A
            | 0x202F
            | 0x205F
            | 0x3000
    )
}
