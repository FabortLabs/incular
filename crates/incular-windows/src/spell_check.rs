//! ISpellChecker runs in a worker-owned COM apartment, never in the window loop.
use incular_config::Locale;
use incular_desktop::spell_check;
use incular_platform::{PlatformOperationError, PlatformOperationResult, SuggestionSpan};
use windows::{
    Win32::{
        Globalization::{
            CORRECTIVE_ACTION_DELETE, CORRECTIVE_ACTION_REPLACE, ISpellChecker,
            ISpellCheckerFactory, SpellCheckerFactory,
        },
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
            CoTaskMemFree, CoUninitialize,
        },
    },
    core::{PCWSTR, PWSTR},
};

struct Apartment;
impl Apartment {
    fn new() -> Result<Self, PlatformOperationError> {
        // SAFETY: called from the blocking worker; balance only successful init.
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED)
                .ok()
                .map_err(|_| PlatformOperationError::unavailable())?;
        }
        Ok(Self)
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe {
            CoUninitialize();
        }
    }
}
fn wide(text: &str) -> Result<Vec<u16>, PlatformOperationError> {
    if text.contains('\0') {
        return Err(PlatformOperationError::unavailable());
    }
    Ok(text.encode_utf16().chain(std::iter::once(0)).collect())
}
fn resolve(locale: &Locale) -> Result<Locale, PlatformOperationError> {
    if *locale != Locale::UNKNOWN {
        return Ok(locale.clone());
    }
    sys_locale::get_locale()
        .and_then(|value| value.parse().ok())
        .ok_or_else(PlatformOperationError::unavailable)
}
fn checker(locale: &Locale) -> Result<ISpellChecker, PlatformOperationError> {
    let lang = wide(&locale.id.to_string())?;
    // SAFETY: initialized COM apartment and valid NUL-terminated UTF-16.
    unsafe {
        let factory: ISpellCheckerFactory =
            CoCreateInstance(&SpellCheckerFactory, None, CLSCTX_INPROC_SERVER)
                .map_err(|_| PlatformOperationError::unavailable())?;
        let tag = PCWSTR(lang.as_ptr());
        if !factory
            .IsSupported(tag)
            .map_err(|_| PlatformOperationError::unavailable())?
            .as_bool()
        {
            return Err(PlatformOperationError::unavailable());
        }
        factory
            .CreateSpellChecker(tag)
            .map_err(|_| PlatformOperationError::unavailable())
    }
}
fn take_string(ptr: PWSTR) -> Option<String> {
    if ptr.is_null() {
        return None;
    }
    // SAFETY: COM returned a NUL-terminated CoTaskMem allocation.
    unsafe {
        let text = ptr.to_string().ok();
        CoTaskMemFree(Some(ptr.0.cast()));
        text
    }
}
fn check_part(
    checker: &ISpellChecker,
    text: &str,
    cancelled: &dyn Fn() -> bool,
) -> spell_check::CheckResult {
    let input = wide(text)?;
    // SAFETY: checker lives in this worker apartment and all output allocations
    // belong to COM. Ranges are converted exactly from UTF-16.
    unsafe {
        let errors = checker
            .Check(PCWSTR(input.as_ptr()))
            .map_err(|_| PlatformOperationError::unavailable())?;
        let mut spans = Vec::new();
        let mut cursor = spell_check::Utf16Cursor::new(text);
        loop {
            if cancelled() {
                return Err(PlatformOperationError::stale_resource());
            }
            let mut error = None;
            let status = errors.Next(&mut error);
            if status.is_err() {
                return Err(PlatformOperationError::unavailable());
            }
            let Some(error) = error else { break };
            let start = error
                .StartIndex()
                .map_err(|_| PlatformOperationError::unavailable())?
                as usize;
            let len = error
                .Length()
                .map_err(|_| PlatformOperationError::unavailable())? as usize;
            let Some(range) = cursor.range(start, len) else {
                continue;
            };
            spans.push(SuggestionSpan::new(range, Vec::<String>::new()));
        }
        Ok(spans)
    }
}
fn check(
    locale: &Locale,
    parts: &[String],
    cancelled: &dyn Fn() -> bool,
    complete: &mut dyn FnMut(&str, Vec<SuggestionSpan>),
) -> PlatformOperationResult {
    if cancelled() {
        return Err(PlatformOperationError::stale_resource());
    }
    let _apartment = Apartment::new()?;
    let checker = checker(locale)?;
    for part in parts {
        complete(part, check_part(&checker, part, cancelled)?);
    }
    Ok(())
}
fn suggest(
    locale: &Locale,
    text: &str,
    range: std::ops::Range<usize>,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<String>, PlatformOperationError> {
    if cancelled() {
        return Err(PlatformOperationError::stale_resource());
    }
    let _apartment = Apartment::new()?;
    let checker = checker(locale)?;
    let word = text
        .get(range.clone())
        .ok_or_else(PlatformOperationError::stale_resource)?;
    let target = text[..range.start].encode_utf16().count();
    let length = word.encode_utf16().count();
    let input = wide(text)?;
    // SAFETY: worker apartment and terminated UTF-16 strings. Recheck
    // this paragraph for the target's contextual correction (delete or
    // replace); never ask for suggestions for the other misspellings.
    unsafe {
        let errors = checker
            .Check(PCWSTR(input.as_ptr()))
            .map_err(|_| PlatformOperationError::unavailable())?;
        loop {
            if cancelled() {
                return Err(PlatformOperationError::stale_resource());
            }
            let mut error = None;
            if errors.Next(&mut error).is_err() {
                return Err(PlatformOperationError::unavailable());
            }
            let Some(error) = error else {
                return Err(PlatformOperationError::stale_resource());
            };
            let start = error
                .StartIndex()
                .map_err(|_| PlatformOperationError::unavailable())?
                as usize;
            if start < target {
                continue;
            }
            if start != target
                || error
                    .Length()
                    .map_err(|_| PlatformOperationError::unavailable())? as usize
                    != length
            {
                return Err(PlatformOperationError::stale_resource());
            }
            let action = error
                .CorrectiveAction()
                .map_err(|_| PlatformOperationError::unavailable())?;
            if action == CORRECTIVE_ACTION_DELETE {
                return Ok(vec![String::new()]);
            }
            if action == CORRECTIVE_ACTION_REPLACE {
                return Ok(error
                    .Replacement()
                    .ok()
                    .and_then(take_string)
                    .into_iter()
                    .collect());
            }
            break;
        }
        let word = wide(word)?;
        let items = checker
            .Suggest(PCWSTR(word.as_ptr()))
            .map_err(|_| PlatformOperationError::unavailable())?;
        let mut suggestions = Vec::new();
        for _ in 0..32 {
            if cancelled() {
                return Err(PlatformOperationError::stale_resource());
            }
            let mut item = [PWSTR::null()];
            let mut count = 0;
            let result = items.Next(&mut item, Some(&mut count));
            let value = take_string(item[0]);
            if result.is_err() || count == 0 {
                break;
            }
            if let Some(value) = value {
                suggestions.push(value);
            }
        }
        Ok(suggestions)
    }
}
fn learn(locale: &Locale, word: &str) -> PlatformOperationResult {
    let _apartment = Apartment::new()?;
    let checker = checker(locale)?;
    let word = wide(word)?;
    // SAFETY: worker-local COM checker and UTF-16 word.
    unsafe {
        checker
            .Add(PCWSTR(word.as_ptr()))
            .map_err(|_| PlatformOperationError::unavailable())
    }
}
pub(super) fn provider(
    spawner: incular_runtime::RuntimeSpawner,
) -> incular_widgets::DefaultSpellCheckProvider {
    spell_check::provider(spawner, resolve, check, suggest, learn, true)
}
