//! AppKit dictionary operations stay on the UI thread. Only changed, bounded
//! paragraphs enter the shared checker, not the entire editor.
use incular_config::Locale;
use incular_desktop::spell_check;
use incular_platform::{PlatformOperationError, PlatformOperationResult, SuggestionSpan};
use objc2_app_kit::NSSpellChecker;
use objc2_foundation::NSString;

fn language(
    locale: &Locale,
    checker: &NSSpellChecker,
) -> Result<Option<objc2::rc::Retained<NSString>>, PlatformOperationError> {
    if *locale == Locale::UNKNOWN {
        return Ok(None);
    }
    let tag = locale.id.to_string();
    let languages = checker.availableLanguages();
    let matches =
        |candidate: &NSString, value: &str| candidate.to_string().replace('_', "-") == value;
    languages
        .iter()
        .find(|candidate| matches(candidate, &tag))
        .or_else(|| {
            languages
                .iter()
                .find(|candidate| matches(candidate, &locale.id.language.to_string()))
        })
        .map(Some)
        .ok_or_else(PlatformOperationError::unavailable)
}
fn check(
    locale: &Locale,
    parts: &[String],
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<Vec<SuggestionSpan>>, PlatformOperationError> {
    let checker = NSSpellChecker::sharedSpellChecker();
    let language = language(locale, &checker)?;
    // Reject a single arbitrarily large (indivisible) paragraph on the UI thread.
    if parts.iter().any(|part| part.len() > 64 * 1024) {
        return Err(PlatformOperationError::with_context(
            incular_platform::PlatformOperationErrorKind::InvalidState,
            "AppKit spelling paragraph exceeds 64 KiB limit",
        ));
    }
    parts.iter().map(|part| {
        let string = NSString::from_str(part);
        let mut offset = 0;
        let mut spans = Vec::new();
        while offset < string.length() {
                    if cancelled() { return Err(PlatformOperationError::stale_resource()); }
            // SAFETY: NSString is retained and null optional word-count pointer.
            let range = unsafe { checker.checkSpellingOfString_startingAt_language_wrap_inSpellDocumentWithTag_wordCount(&string, offset as isize, language.as_deref(), false, 0, std::ptr::null_mut()) };
            if range.length == 0 || range.location < offset { break; }
            let Some(bytes) = spell_check::utf16_range(part, range.location, range.length) else { break };
            let suggestions = checker.guessesForWordRange_inString_language_inSpellDocumentWithTag(range, &string, language.as_deref(), 0)
                .map(|guesses| guesses.iter().take(32).map(|guess| guess.to_string()).collect::<Vec<_>>()).unwrap_or_default();
            spans.push(SuggestionSpan::new(bytes, suggestions));
            offset = range.location + range.length;
        }
        Ok(spans)
    }).collect()
}
fn learn(locale: &Locale, word: &str) -> PlatformOperationResult {
    let checker = NSSpellChecker::sharedSpellChecker();
    let _language = language(locale, &checker)?;
    let word = NSString::from_str(word);
    checker.learnWord(&word);
    if checker.hasLearnedWord(&word) {
        Ok(())
    } else {
        Err(PlatformOperationError::unavailable())
    }
}
pub(super) fn provider(
    spawner: incular_runtime::RuntimeSpawner,
) -> incular_widgets::DefaultSpellCheckProvider {
    spell_check::sliced_provider(spawner, check, learn)
}
