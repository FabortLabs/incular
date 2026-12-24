//! The system's spell checker, after Flutter's `FlutterSpellCheckPlugin`.

use super::environment::preferred_locales;
use crate::spelling::{checker_language, misspelled_bytes};
use incular_config::Locale;
use incular_platform::{SpellCheckCallback, SpellCheckService, SuggestionSpan};
use objc2::rc::Retained;
use objc2_foundation::{MainThreadMarker, NSNotFound, NSRange, NSString};
use objc2_ui_kit::UITextChecker;
use std::cell::OnceCell;

/// Creating the checker is slow, so it waits for the first text.
#[derive(Default)]
pub(super) struct IosSpellChecker(OnceCell<Retained<UITextChecker>>);

impl SpellCheckService for IosSpellChecker {
    fn fetch_spell_check_suggestions(&self, locale: &Locale, text: &str, done: SpellCheckCallback) {
        done(MainThreadMarker::new().and_then(|mtm| self.check(mtm, locale, text)));
    }
}

impl IosSpellChecker {
    /// `None` when iOS has no dictionary for the language.
    fn check(
        &self,
        mtm: MainThreadMarker,
        locale: &Locale,
        text: &str,
    ) -> Option<Vec<SuggestionSpan>> {
        let language = NSString::from_str(&checker_language(locale, &preferred_locales()));
        if !UITextChecker::availableLanguages(mtm).containsObject(&language) {
            return None;
        }
        let checker = self.0.get_or_init(|| UITextChecker::new(mtm));
        let native = NSString::from_str(text);
        let length = native.length();
        let mut spans = Vec::new();
        let mut start = 0;
        while start < length {
            let misspelled = checker.rangeOfMisspelledWordInString_range_startingAt_wrap_language(
                &native,
                NSRange::new(0, length),
                start as isize,
                false,
                &language,
            );
            // An empty range would be found again and again.
            if misspelled.location == NSNotFound as usize || misspelled.length == 0 {
                break;
            }
            start = misspelled.location + misspelled.length;
            if let Some(bytes) = misspelled_bytes(text, misspelled.location..start) {
                let guesses =
                    checker.guessesForWordRange_inString_language(misspelled, &native, &language);
                spans.push(SuggestionSpan::new(
                    bytes,
                    guesses.iter().flatten().map(|guess| guess.to_string()),
                ));
            }
        }
        Some(spans)
    }
}
