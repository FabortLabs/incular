//! Field-local paragraph cache and exact native range conversion.
use incular_config::Locale;
use incular_platform::SuggestionSpan;
use std::{
    collections::{HashMap, HashSet},
    ops::Range,
};

#[derive(Default)]
pub(super) struct Cache {
    pub(super) locale: Option<Locale>,
    pub(super) epoch: u64,
    // The keys are exactly the non-empty paragraphs wanted by the current
    // document. A missing value is unchecked; an empty vec is a clean result.
    pub(super) paragraphs: HashMap<String, Option<Vec<SuggestionSpan>>>,
    pub(super) ignored: HashMap<Locale, HashSet<String>>,
}
impl Cache {
    pub(super) fn invalidate(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
        self.paragraphs.clear();
    }
    pub(super) fn commit(&mut self, epoch: u64, part: &str, spans: Vec<SuggestionSpan>) {
        if self.epoch == epoch
            && let Some(entry @ None) = self.paragraphs.get_mut(part)
        {
            *entry = Some(spans);
        }
    }
    pub(super) fn missing(&self, epoch: u64, part: &str) -> bool {
        self.epoch == epoch && self.paragraphs.get(part).is_some_and(Option::is_none)
    }
    pub(super) fn ready(&self) -> bool {
        self.paragraphs.values().all(Option::is_some)
    }
}

/// Maps monotonically ordered UTF-16 error ranges to exact UTF-8 byte
/// boundaries in one pass. Invalid, half-surrogate or out-of-order ranges
/// are rejected, without consuming a following valid range.
pub struct Utf16Cursor<'a> {
    text: &'a str,
    byte: usize,
    units: usize,
}
impl<'a> Utf16Cursor<'a> {
    pub fn new(text: &'a str) -> Self {
        Self {
            text,
            byte: 0,
            units: 0,
        }
    }
    fn seek(&mut self, target: usize) -> Option<usize> {
        if target < self.units {
            return None;
        }
        while self.units < target {
            let ch = self.text[self.byte..].chars().next()?;
            let next = self.units + ch.len_utf16();
            // Reject a half-surrogate, leaving the cursor at the preceding
            // scalar boundary, so the next ordered range can still be read.
            if next > target {
                return None;
            }
            self.byte += ch.len_utf8();
            self.units = next;
        }
        Some(self.byte)
    }

    pub fn range(&mut self, start: usize, length: usize) -> Option<Range<usize>> {
        let end = start.checked_add(length)?;
        if length == 0 {
            return None;
        }
        let first = self.seek(start)?;
        let last = self.seek(end)?;
        Some(first..last)
    }
}

/// Convert a single exact UTF-16 range. Repeated ordered native errors use
/// Utf16Cursor instead of restarting this lookup from the paragraph start.
pub fn utf16_range(text: &str, start: usize, length: usize) -> Option<Range<usize>> {
    Utf16Cursor::new(text).range(start, length)
}

fn paragraphs(text: &str) -> impl Iterator<Item = &str> {
    // Keep separators in the offset accounting, including Unicode paragraph
    // delimiters and CRLF. Empty lines need no native request.
    text.split_inclusive(['\n', '\r', '\u{2028}', '\u{2029}'])
}

pub(super) fn changes(state: &mut Cache, locale: &Locale, text: &str) -> Vec<String> {
    if state.locale.as_ref() != Some(locale) {
        state.locale = Some(locale.clone());
        state.invalidate();
    }
    let current: HashSet<_> = paragraphs(text)
        .filter(|part| !part.trim().is_empty())
        .collect();
    state
        .paragraphs
        .retain(|part, _| current.contains(part.as_str()));
    let mut missing = HashSet::new();
    let mut work = Vec::new();
    for part in paragraphs(text).filter(|part| !part.trim().is_empty()) {
        if !state.paragraphs.contains_key(part) {
            state.paragraphs.insert(part.to_owned(), None);
        }
        if state.paragraphs[part].is_none() && missing.insert(part) {
            work.push(part.to_owned());
        }
    }
    work
}

pub(super) fn combine(state: &Cache, locale: &Locale, text: &str) -> Vec<SuggestionSpan> {
    let mut offset = 0;
    let mut spans = Vec::new();
    for part in paragraphs(text) {
        if let Some(Some(local)) = state.paragraphs.get(part) {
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
