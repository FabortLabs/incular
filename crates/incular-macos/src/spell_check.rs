//! AppKit dictionary operations stay on the UI thread. Only changed, bounded
//! paragraphs enter the shared checker, not the entire editor.
use incular_config::Locale;
use incular_desktop::spell_check;
use incular_platform::{PlatformOperationError, PlatformOperationResult, SuggestionSpan};
use objc2_app_kit::NSSpellChecker;
use objc2_foundation::{NSRange, NSString};

fn resolve(locale: &Locale) -> Result<Locale, PlatformOperationError> {
    if *locale != Locale::UNKNOWN {
        return Ok(locale.clone());
    }
    NSSpellChecker::sharedSpellChecker()
        .language()
        .to_string()
        .replace('_', "-")
        .parse()
        .map_err(|_| PlatformOperationError::unavailable())
}
fn language(
    locale: &Locale,
    checker: &NSSpellChecker,
) -> Result<objc2::rc::Retained<NSString>, PlatformOperationError> {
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
        .ok_or_else(PlatformOperationError::unavailable)
}
fn bounded(part: &str) -> PlatformOperationResult {
    if part.len() > 64 * 1024 {
        Err(PlatformOperationError::with_context(
            incular_platform::PlatformOperationErrorKind::InvalidState,
            "AppKit spelling paragraph exceeds 64 KiB limit",
        ))
    } else {
        Ok(())
    }
}
fn check(
    locale: &Locale,
    parts: &[String],
    cancelled: &dyn Fn() -> bool,
    complete: &mut dyn FnMut(&str, Vec<SuggestionSpan>),
) -> PlatformOperationResult {
    let checker = NSSpellChecker::sharedSpellChecker();
    let language = language(locale, &checker)?;
    for part in parts {
        bounded(part)?;
        let string = NSString::from_str(part);
        let mut offset = 0;
        let mut spans = Vec::new();
        let mut cursor = spell_check::Utf16Cursor::new(part);
        while offset < string.length() {
            if cancelled() {
                return Err(PlatformOperationError::stale_resource());
            }
            // SAFETY: retained NSString, nonwrapping native range, and null
            // optional word-count out pointer.
            let range = unsafe {
                checker.checkSpellingOfString_startingAt_language_wrap_inSpellDocumentWithTag_wordCount(
                &string, offset as isize, Some(&language), false, 0, std::ptr::null_mut(),
            )
            };
            if range.length == 0 || range.location < offset {
                break;
            }
            let Some(bytes) = cursor.range(range.location, range.length) else {
                break;
            };
            spans.push(SuggestionSpan::new(bytes, Vec::<String>::new()));
            offset = range.location + range.length;
        }
        complete(part, spans);
    }
    Ok(())
}
fn suggest(
    locale: &Locale,
    part: &str,
    range: std::ops::Range<usize>,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<String>, PlatformOperationError> {
    bounded(part)?;
    if cancelled() {
        return Err(PlatformOperationError::stale_resource());
    }
    let word = part
        .get(range.clone())
        .ok_or_else(PlatformOperationError::stale_resource)?;
    let checker = NSSpellChecker::sharedSpellChecker();
    let language = language(locale, &checker)?;
    let string = NSString::from_str(part);
    let range = NSRange::new(
        part[..range.start].encode_utf16().count(),
        word.encode_utf16().count(),
    );
    // Only the selected word and its paragraph context, in a post-frame slice.
    let guesses = checker
        .guessesForWordRange_inString_language_inSpellDocumentWithTag(
            range,
            &string,
            Some(&language),
            0,
        )
        .map(|guesses| {
            guesses
                .iter()
                .take(32)
                .map(|guess| guess.to_string())
                .collect()
        })
        .unwrap_or_default();
    if cancelled() {
        Err(PlatformOperationError::stale_resource())
    } else {
        Ok(guesses)
    }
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
    spell_check::sliced_provider(spawner, resolve, check, suggest, learn)
}
