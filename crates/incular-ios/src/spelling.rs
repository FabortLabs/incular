//! How iOS names a language and a misspelled word.

use incular_config::Locale;
use std::ops::Range;

/// The name `UITextChecker` lists a locale's dictionary under, `en_US` or
/// `da`. A page that names no language is read in the first of the user's
/// `preferred` ones.
#[must_use]
pub fn checker_language(locale: &Locale, preferred: &[Locale]) -> String {
    let locale = if locale.id.language.is_unknown() {
        preferred.first().unwrap_or(locale)
    } else {
        locale
    };
    let language = locale.id.language;
    match locale.id.region {
        Some(region) => format!("{language}_{region}"),
        None => language.to_string(),
    }
}

/// The byte range of a range in UTF-16 code units; `None` for one that is
/// empty or past the text.
#[must_use]
pub fn misspelled_bytes(text: &str, units: Range<usize>) -> Option<Range<usize>> {
    let start = incular_mobile::text_offsets::utf8_offset(text, units.start);
    let end = incular_mobile::text_offsets::utf8_offset(text, units.end);
    (start < end).then_some(start..end)
}
