//! Enchant 2 is loaded only when an editor requests a dictionary.
use incular_config::Locale;
use incular_desktop::spell_check;
use incular_platform::{PlatformOperationError, PlatformOperationResult, SuggestionSpan};
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use unicode_segmentation::UnicodeSegmentation;

type Handle = *mut c_void;
type Init = unsafe extern "C" fn() -> Handle;
type Free = unsafe extern "C" fn(Handle);
type Request = unsafe extern "C" fn(Handle, *const c_char) -> Handle;
type Release = unsafe extern "C" fn(Handle, Handle);
type Check = unsafe extern "C" fn(Handle, *const c_char, isize) -> c_int;
type Suggest = unsafe extern "C" fn(Handle, *const c_char, isize, *mut usize) -> *mut *mut c_char;
type FreeList = unsafe extern "C" fn(Handle, *mut *mut c_char);
type Add = unsafe extern "C" fn(Handle, *const c_char, isize);

struct Api {
    _library: libloading::Library,
    init: Init,
    free: Free,
    request: Request,
    release: Release,
    check: Check,
    suggest: Suggest,
    free_list: FreeList,
    add: Add,
}
// Enchant registers GObject types in the process. Unloading and reopening
// the library can register the same type twice. Keep the library loaded
// after the first explicit request, while each job frees its own broker.
fn api() -> Result<&'static Api, PlatformOperationError> {
    static API: std::sync::OnceLock<Result<Api, PlatformOperationError>> =
        std::sync::OnceLock::new();
    API.get_or_init(Api::load).as_ref().map_err(Clone::clone)
}

impl Api {
    fn load() -> Result<Self, PlatformOperationError> {
        // SAFETY: fixed system soname; all symbols use Enchant 2's C header ABI.
        unsafe {
            let lib = libloading::Library::new("libenchant-2.so.2")
                .map_err(|_| PlatformOperationError::unavailable())?;
            macro_rules! load {
                ($symbol:literal) => {
                    *lib.get(concat!($symbol, "\0").as_bytes())
                        .map_err(|_| PlatformOperationError::unavailable())?
                };
            }
            Ok(Self {
                init: load!("enchant_broker_init"),
                free: load!("enchant_broker_free"),
                request: load!("enchant_broker_request_dict"),
                release: load!("enchant_broker_free_dict"),
                check: load!("enchant_dict_check"),
                suggest: load!("enchant_dict_suggest"),
                free_list: load!("enchant_dict_free_string_list"),
                add: load!("enchant_dict_add"),
                _library: lib,
            })
        }
    }
    fn dictionary(&self, locale: &Locale) -> Result<Dictionary<'_>, PlatformOperationError> {
        // SAFETY: live library, broker and NUL-terminated language tag.
        unsafe {
            let detected;
            let locale = if *locale == Locale::UNKNOWN {
                detected = sys_locale::get_locale()
                    .and_then(|value| value.parse().ok())
                    .ok_or_else(PlatformOperationError::unavailable)?;
                &detected
            } else {
                locale
            };
            let tag = CString::new(locale.id.to_string().replace('-', "_"))
                .map_err(|_| PlatformOperationError::unavailable())?;
            let broker = (self.init)();
            if broker.is_null() {
                return Err(PlatformOperationError::unavailable());
            }
            let mut dict = (self.request)(broker, tag.as_ptr());
            if dict.is_null() {
                let language =
                    CString::new(locale.id.language.to_string()).expect("language tag has no NUL");
                dict = (self.request)(broker, language.as_ptr());
            }
            if dict.is_null() {
                (self.free)(broker);
                return Err(PlatformOperationError::unavailable());
            }
            Ok(Dictionary {
                api: self,
                broker,
                dict,
            })
        }
    }
}
struct Dictionary<'a> {
    api: &'a Api,
    broker: Handle,
    dict: Handle,
}
impl Drop for Dictionary<'_> {
    fn drop(&mut self) {
        // SAFETY: broker owns this dictionary, library remains alive.
        unsafe {
            (self.api.release)(self.broker, self.dict);
            (self.api.free)(self.broker);
        }
    }
}
impl Dictionary<'_> {
    fn check(&self, text: &str, cancelled: &dyn Fn() -> bool) -> spell_check::CheckResult {
        let mut spans = Vec::new();
        for (start, word) in text.unicode_word_indices() {
            if cancelled() {
                return Err(PlatformOperationError::stale_resource());
            }
            if !word.chars().any(char::is_alphabetic) {
                continue;
            }
            let Ok(cword) = CString::new(word) else {
                continue;
            };
            // SAFETY: valid UTF-8 NUL-terminated word and live dictionary.
            unsafe {
                match (self.api.check)(self.dict, cword.as_ptr(), word.len() as isize) {
                    0 => continue,
                    1 => {}
                    _ => return Err(PlatformOperationError::unavailable()),
                }
                let mut count = 0;
                let raw =
                    (self.api.suggest)(self.dict, cword.as_ptr(), word.len() as isize, &mut count);
                let mut suggestions = Vec::new();
                if !raw.is_null() {
                    for i in 0..count.min(32) {
                        let ptr = *raw.add(i);
                        if !ptr.is_null()
                            && let Ok(value) = CStr::from_ptr(ptr).to_str()
                        {
                            suggestions.push(value.to_owned());
                        }
                    }
                    (self.api.free_list)(self.dict, raw);
                }
                spans.push(SuggestionSpan::new(start..start + word.len(), suggestions));
            }
        }
        Ok(spans)
    }
}
fn check(
    locale: &Locale,
    parts: &[String],
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<Vec<SuggestionSpan>>, PlatformOperationError> {
    if cancelled() {
        return Err(PlatformOperationError::stale_resource());
    }
    let api = api()?;
    let dict = api.dictionary(locale)?;
    parts
        .iter()
        .map(|part| dict.check(part, cancelled))
        .collect()
}
fn learn(locale: &Locale, word: &str) -> PlatformOperationResult {
    let api = api()?;
    let dict = api.dictionary(locale)?;
    let cword = CString::new(word).map_err(|_| PlatformOperationError::unavailable())?;
    // SAFETY: live dictionary and counted UTF-8 word.
    unsafe {
        (api.add)(dict.dict, cword.as_ptr(), word.len() as isize);
    }
    // Verify that the provider acknowledges the addition.
    if unsafe { (api.check)(dict.dict, cword.as_ptr(), word.len() as isize) } == 0 {
        Ok(())
    } else {
        Err(PlatformOperationError::unavailable())
    }
}
pub(super) fn provider(
    spawner: incular_runtime::RuntimeSpawner,
) -> incular_widgets::DefaultSpellCheckProvider {
    spell_check::provider(spawner, check, learn, true)
}

#[cfg(test)]
#[path = "../tests/unit/spell_check.rs"]
mod tests;
