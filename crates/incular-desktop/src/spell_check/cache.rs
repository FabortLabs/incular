//! Field-local paragraph cache and exact native range conversion.
use incular_config::Locale;
use incular_platform::SuggestionSpan;
use std::{
    collections::{HashMap, HashSet},
    ops::Range,
};

#[derive(Default)]
pub(super) struct Cache {
    locale: Option<Locale>,
    pub(super) paragraphs: HashMap<String, Vec<SuggestionSpan>>,
    pub(super) ignored: HashMap<Locale, HashSet<String>>,
}

/// Convert an exact UTF-16 range, rejecting half-surrogates and overflow.
pub fn utf16_range(text: &str, start: usize, length: usize) -> Option<Range<usize>> {
    let end = start.checked_add(length)?;
    if length == 0 {
        return None;
    }
    let mut units = 0;
    let mut first = None;
    for (byte, ch) in text
        .char_indices()
        .chain(std::iter::once((text.len(), '\0')))
    {
        if units == start {
            first = Some(byte);
        }
        if units == end {
            return Some(first?..byte);
        }
        if units > end {
            return None;
        }
        units += ch.len_utf16();
    }
    None
}

fn paragraphs(text: &str) -> impl Iterator<Item = &str> {
    // Keep separators in the offset accounting, including Unicode paragraph
    // delimiters and CRLF. Empty lines need no native request.
    text.split_inclusive(['\n', '\r', '\u{2028}', '\u{2029}'])
}

pub(super) fn changes(state: &mut Cache, locale: &Locale, text: &str) -> Vec<String> {
    if state.locale.as_ref() != Some(locale) {
        state.locale = Some(locale.clone());
        state.paragraphs.clear();
    }
    let current: HashSet<_> = paragraphs(text).collect();
    state
        .paragraphs
        .retain(|part, _| current.contains(part.as_str()));
    let mut missing = HashSet::new();
    paragraphs(text)
        .filter(|&part| {
            !part.trim().is_empty() && !state.paragraphs.contains_key(part) && missing.insert(part)
        })
        .map(str::to_owned)
        .collect()
}

pub(super) fn combine(state: &Cache, locale: &Locale, text: &str) -> Vec<SuggestionSpan> {
    let mut offset = 0;
    let mut spans = Vec::new();
    for part in paragraphs(text) {
        if let Some(local) = state.paragraphs.get(part) {
            let mut last = 0;
            for span in local {
                if span.range.start >= last
                    && span.range.start < span.range.end
                    && let Some(word) = part.get(span.range.clone())
                {
                    last = span.range.end;
                    if !state
                        .ignored
                        .get(locale)
                        .is_some_and(|words| words.contains(word))
                    {
                        let mut span = span.clone();
                        span.range = (offset + span.range.start)..(offset + span.range.end);
                        spans.push(span);
                    }
                }
            }
        }
        offset += part.len();
    }
    spans
}

#[cfg(test)]
#[path = "../../tests/unit/spell_cache.rs"]
mod tests;
