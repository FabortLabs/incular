//! Word and line boundaries from the platform's own segmenter, so the
//! dictionaries for scripts written without spaces stay out of the binary.
//!
//! Windows uses its system ICU, Apple platforms `CFStringTokenizer` and
//! Android `android.icu.text.BreakIterator`. Each backend reports the
//! ascending UTF-8 byte offsets of a text's boundaries, including `0` and its
//! length, or `None` when the platform can't segment it.

use std::ops::Range;

use icu_properties::{CodePointMapData, props::LineBreak};

#[cfg(target_os = "android")]
mod android;
#[cfg(target_os = "android")]
use android as platform;
#[cfg(target_vendor = "apple")]
mod apple;
#[cfg(target_vendor = "apple")]
use apple as platform;
#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
use windows as platform;

/// What a backend segments a text into.
#[derive(Clone, Copy)]
enum Unit {
    Word,
    Line,
}

pub(super) fn word_boundaries(text: &str) -> Option<Vec<usize>> {
    platform::boundaries(text, Unit::Word)
}

/// Parley already handles ordinary Unicode line breaks. Supply the missing
/// soft wrap opportunities inside runs of complex-context characters. A style
/// covering just the following character adds a break at its leading edge.
pub(super) fn dictionary_line_breaks(text: &str) -> Vec<Range<usize>> {
    let properties = CodePointMapData::<LineBreak>::new();
    let complex = |ch| properties.get(ch) == LineBreak::ComplexContext;
    if text.is_ascii() || !text.chars().any(complex) {
        return Vec::new();
    }

    let mut ranges = Vec::new();
    for offset in platform::boundaries(text, Unit::Line).unwrap_or_default() {
        let Some((before, after)) = text.split_at_checked(offset) else {
            continue;
        };
        if before.chars().next_back().is_some_and(complex)
            && let Some(next) = after.chars().next()
            && complex(next)
        {
            ranges.push(offset..offset + next.len_utf8());
        }
    }
    ranges
}

/// Maps UTF-16 code unit offsets, in any order and possibly repeated, to the
/// ascending, distinct UTF-8 byte offsets of the same positions, starting at
/// `0` and ending at the text's length. An offset inside a surrogate pair or
/// past the end names no character boundary and is dropped.
#[cfg(any(target_os = "android", target_vendor = "apple"))]
fn utf8_offsets(text: &str, mut utf16: Vec<usize>) -> Vec<usize> {
    utf16.sort_unstable();
    let mut offsets = Vec::with_capacity(utf16.len() + 2);
    offsets.push(0);
    let mut chars = text.chars();
    let (mut unit, mut byte) = (0, 0);
    for target in utf16 {
        while unit < target {
            let Some(ch) = chars.next() else {
                break;
            };
            unit += ch.len_utf16();
            byte += ch.len_utf8();
        }
        if unit == target && offsets.last() != Some(&byte) {
            offsets.push(byte);
        }
    }
    if offsets.last() != Some(&text.len()) {
        offsets.push(text.len());
    }
    offsets
}
