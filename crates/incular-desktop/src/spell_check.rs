//! Field-local paragraph memoization, native callbacks and cancellation.
use incular_config::Locale;
use incular_platform::{
    PlatformOperationError, PlatformOperationResult, SpellCheckCallback, SpellCheckResultCallback,
    SpellCheckService, SpellCheckSuggestionsCallback, SpellCheckWordAction, SpellCheckWordCallback,
    SuggestionSpan,
};
use incular_runtime::{RuntimeSpawner, TaskHandle, TaskScope};
use incular_widgets::DefaultSpellCheckProvider;
use std::{
    cell::RefCell,
    ops::Range,
    rc::Rc,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

mod cache;
use cache::{Cache, changes, combine};
pub use cache::{Utf16Cursor, utf16_range};

pub type CheckResult = Result<Vec<SuggestionSpan>, PlatformOperationError>;
/// A native batch opens its dictionary once and publishes each completed
/// paragraph immediately, including an empty result for a clean paragraph.
pub type BatchCheck = fn(
    &Locale,
    &[String],
    &dyn Fn() -> bool,
    &mut dyn FnMut(&str, Vec<SuggestionSpan>),
) -> PlatformOperationResult;
pub type ResolveLocale = fn(&Locale) -> Result<Locale, PlatformOperationError>;
pub type Suggest = fn(
    &Locale,
    &str,
    Range<usize>,
    &dyn Fn() -> bool,
) -> Result<Vec<String>, PlatformOperationError>;
pub type Learn = fn(&Locale, &str) -> PlatformOperationResult;
const MAX_DOCUMENT_BYTES: usize = 4 * 1024 * 1024;
// Native Learn changes persistent dictionary state shared by editors and
// windows. Track successful mutations made by this process (not arbitrary
// external dictionary changes). Ignore intentionally stays field-local.
static DICTIONARY_REVISION: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy)]
struct DictionarySnapshot {
    revision: &'static AtomicU64,
    value: u64,
}
impl DictionarySnapshot {
    fn capture(revision: &'static AtomicU64) -> Self {
        Self {
            revision,
            value: revision.load(Ordering::Acquire),
        }
    }
    fn current(self) -> bool {
        self.revision.load(Ordering::Acquire) == self.value
    }
}

type SharedCache = Arc<Mutex<Cache>>;
fn cache_lock(cache: &SharedCache) -> MutexGuard<'_, Cache> {
    cache
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[derive(Default)]
struct State {
    cache: SharedCache,
    worker_gate: Arc<Mutex<()>>,
    latest: Arc<AtomicU64>,
    task: Option<TaskHandle>,
    suggestion_task: Option<TaskHandle>,
    generation: u64,
    dictionary_revision: u64,
    ui_pending: Option<UiBatch>,
    ui_scheduled: bool,
    ui_suggestion_pending: Option<Box<dyn FnOnce()>>,
    ui_suggestion_scheduled: bool,
}
impl State {
    fn cancel(&mut self) -> u64 {
        if let Some(task) = self.task.take() {
            task.cancel();
        }
        self.cancel_suggestion();
        self.ui_pending = None;
        self.generation = self.generation.wrapping_add(1);
        self.latest.store(self.generation, Ordering::Release);
        self.generation
    }
    fn cancel_suggestion(&mut self) {
        if let Some(task) = self.suggestion_task.take() {
            task.cancel();
        }
        self.ui_suggestion_pending = None;
    }
    fn observe_dictionary(&mut self, revision: u64) {
        if self.dictionary_revision != revision {
            self.dictionary_revision = revision;
            cache_lock(&self.cache).invalidate();
        }
    }
    fn invalidate(&mut self) {
        self.cancel();
        cache_lock(&self.cache).invalidate();
    }
}
impl Drop for State {
    fn drop(&mut self) {
        self.invalidate();
    }
}
struct Checker {
    state: Rc<RefCell<State>>,
    spawner: RuntimeSpawner,
    scope: TaskScope,
    resolve: ResolveLocale,
    check: BatchCheck,
    suggest: Suggest,
    learn: Learn,
    worker: bool,
    sliced: bool,
    dictionary_revision: &'static AtomicU64,
}

/// Native providers use the existing UI runtime's blocking worker only on
/// demand. AppKit may instead select the UI-thread path.
pub fn provider(
    spawner: RuntimeSpawner,
    resolve: ResolveLocale,
    check: BatchCheck,
    suggest: Suggest,
    learn: Learn,
    worker: bool,
) -> DefaultSpellCheckProvider {
    provider_impl(
        spawner,
        resolve,
        check,
        suggest,
        learn,
        if worker {
            Execution::Worker
        } else {
            Execution::Inline
        },
        &DICTIONARY_REVISION,
    )
}

/// AppKit requires exact-language spelling calls on the UI thread. Changed
/// paragraph batches yield between native calls, and menu guesses are deferred.
pub fn sliced_provider(
    spawner: RuntimeSpawner,
    resolve: ResolveLocale,
    check: BatchCheck,
    suggest: Suggest,
    learn: Learn,
) -> DefaultSpellCheckProvider {
    provider_impl(
        spawner,
        resolve,
        check,
        suggest,
        learn,
        Execution::Sliced,
        &DICTIONARY_REVISION,
    )
}

#[derive(Clone, Copy)]
enum Execution {
    Inline,
    Worker,
    Sliced,
}

fn provider_impl(
    spawner: RuntimeSpawner,
    resolve: ResolveLocale,
    check: BatchCheck,
    suggest: Suggest,
    learn: Learn,
    execution: Execution,
    dictionary_revision: &'static AtomicU64,
) -> DefaultSpellCheckProvider {
    Rc::new(move || {
        Rc::new(Checker {
            state: Rc::default(),
            spawner: spawner.clone(),
            scope: spawner.scope(),
            resolve,
            check,
            suggest,
            learn,
            worker: matches!(execution, Execution::Worker),
            sliced: matches!(execution, Execution::Sliced),
            dictionary_revision,
        })
    })
}

type BatchDone = Box<dyn FnOnce(PlatformOperationResult)>;
struct UiBatch {
    locale: Locale,
    paragraphs: Vec<String>,
    next: usize,
    check: BatchCheck,
    latest: Arc<AtomicU64>,
    generation: u64,
    cache: SharedCache,
    epoch: u64,
    dictionary: DictionarySnapshot,
    complete: BatchDone,
}
impl UiBatch {
    fn advance(mut self) -> Option<Self> {
        let start = incular_core::time::Instant::now();
        let mut bytes = 0;
        while self.next < self.paragraphs.len() {
            if self.latest.load(Ordering::Acquire) != self.generation {
                return None;
            }
            if !self.dictionary.current() {
                (self.complete)(Err(PlatformOperationError::stale_resource()));
                return None;
            }
            let part = &self.paragraphs[self.next];
            self.next += 1;
            if !cache_lock(&self.cache).missing(self.epoch, part) {
                continue;
            }
            let result = (self.check)(
                &self.locale,
                std::slice::from_ref(part),
                &|| {
                    self.latest.load(Ordering::Acquire) != self.generation
                        || !self.dictionary.current()
                },
                &mut |part, spans| {
                    if self.dictionary.current() {
                        cache_lock(&self.cache).commit(self.epoch, part, spans);
                    }
                },
            );
            if let Err(error) = result {
                (self.complete)(Err(error));
                return None;
            }
            bytes += part.len();
            if bytes >= 4096 || start.elapsed() >= std::time::Duration::from_millis(4) {
                break;
            }
        }
        if self.next == self.paragraphs.len() {
            (self.complete)(Ok(()));
            None
        } else {
            Some(self)
        }
    }
}
fn schedule_ui(state: &Rc<RefCell<State>>) {
    {
        let mut state = state.borrow_mut();
        if state.ui_scheduled {
            return;
        }
        state.ui_scheduled = true;
    }
    let weak = Rc::downgrade(state);
    incular_widgets::internal::add_post_frame_callback(move |_| {
        let Some(state) = weak.upgrade() else {
            return;
        };
        let batch = {
            let mut state = state.borrow_mut();
            state.ui_scheduled = false;
            state.ui_pending.take()
        };
        let remaining = batch.and_then(UiBatch::advance);
        let generation = state.borrow().generation;
        if let Some(batch) = remaining
            && generation == batch.generation
        {
            state.borrow_mut().ui_pending = Some(batch);
            schedule_ui(&state);
        }
    });
    incular_widgets::internal::schedule_frame();
}
fn schedule_ui_suggestion(state: &Rc<RefCell<State>>) {
    {
        let mut state = state.borrow_mut();
        if state.ui_suggestion_scheduled {
            return;
        }
        state.ui_suggestion_scheduled = true;
    }
    let weak = Rc::downgrade(state);
    incular_widgets::internal::add_post_frame_callback(move |_| {
        let Some(state) = weak.upgrade() else {
            return;
        };
        let work = {
            let mut state = state.borrow_mut();
            state.ui_suggestion_scheduled = false;
            state.ui_suggestion_pending.take()
        };
        if let Some(work) = work {
            work();
        }
    });
    incular_widgets::internal::schedule_frame();
}

impl SpellCheckService for Checker {
    fn cancel_pending(&self) {
        self.state.borrow_mut().invalidate();
    }

    fn fetch_spell_check_suggestions(&self, locale: &Locale, text: &str, done: SpellCheckCallback) {
        self.fetch_spell_check_result(locale, text, Box::new(move |result| done(result.ok())));
    }

    fn fetch_spell_check_result(
        &self,
        locale: &Locale,
        text: &str,
        done: SpellCheckResultCallback,
    ) {
        if self.scope.is_cancelled() {
            done(Err(PlatformOperationError::stale_resource()));
            return;
        }
        let dictionary = DictionarySnapshot::capture(self.dictionary_revision);
        let mut state = self.state.borrow_mut();
        let generation = state.cancel();
        state.observe_dictionary(dictionary.value);
        if text.len() > MAX_DOCUMENT_BYTES {
            cache_lock(&state.cache).invalidate();
            drop(state);
            done(Err(PlatformOperationError::with_context(
                incular_platform::PlatformOperationErrorKind::InvalidState,
                "desktop spelling exceeds 4 MiB document limit",
            )));
            return;
        }
        // Cache the effective native locale, not UNKNOWN whose system
        // language might change between requests.
        let locale = match (self.resolve)(locale) {
            Ok(locale) => locale,
            Err(error) => {
                cache_lock(&state.cache).invalidate();
                drop(state);
                done(Err(error));
                return;
            }
        };
        let (missing, epoch) = {
            let mut cache = cache_lock(&state.cache);
            (changes(&mut cache, &locale, text), cache.epoch)
        };
        if missing.is_empty() {
            let spans = combine(&cache_lock(&state.cache), &locale, text);
            drop(state);
            done(if dictionary.current() {
                Ok(spans)
            } else {
                Err(PlatformOperationError::stale_resource())
            });
            return;
        }
        let cache = state.cache.clone();
        let latest = state.latest.clone();
        let gate = state.worker_gate.clone();
        drop(state);
        let weak = Rc::downgrade(&self.state);
        let text = text.to_owned();
        let work_locale = locale.clone();
        let check = self.check;
        let complete = move |result: PlatformOperationResult| {
            let Some(state) = weak.upgrade() else {
                return;
            };
            let mut state = state.borrow_mut();
            if state.generation != generation {
                return;
            }
            state.task = None;
            let result = result.and_then(|()| {
                let cache = cache_lock(&state.cache);
                if cache.epoch != epoch || !dictionary.current() {
                    return Err(PlatformOperationError::stale_resource());
                }
                if !cache.ready() {
                    return Err(PlatformOperationError::unavailable());
                }
                Ok(combine(&cache, &locale, &text))
            });
            drop(state);
            done(if dictionary.current() {
                result
            } else {
                Err(PlatformOperationError::stale_resource())
            });
        };
        if self.sliced {
            self.state.borrow_mut().ui_pending = Some(UiBatch {
                locale: work_locale,
                paragraphs: missing,
                next: 0,
                check,
                latest,
                generation,
                cache,
                epoch,
                dictionary,
                complete: Box::new(complete),
            });
            schedule_ui(&self.state);
            return;
        }
        let work = move || {
            let cancelled =
                || latest.load(Ordering::Acquire) != generation || !dictionary.current();
            if cancelled() {
                return Err(PlatformOperationError::stale_resource());
            }
            let _guard = gate
                .lock()
                .map_err(|_| PlatformOperationError::unavailable())?;
            if cancelled() {
                return Err(PlatformOperationError::stale_resource());
            }
            // An older task may have finished part of the new document while
            // this task waited for the gate. Do not check that part again.
            let mut missing = missing;
            {
                let progress = cache_lock(&cache);
                missing.retain(|part| progress.missing(epoch, part));
            }
            if missing.is_empty() {
                return Ok(());
            }
            check(&work_locale, &missing, &cancelled, &mut |part, spans| {
                // Same dictionary epoch and current exact paragraph only.
                // No UI callbacks or stale document geometry are published.
                if dictionary.current() {
                    cache_lock(&cache).commit(epoch, part, spans);
                }
            })
        };
        if self.worker {
            let task = self
                .spawner
                .spawn_blocking_in(&self.scope, work, move |result, _| {
                    complete(result.unwrap_or_else(|_| Err(PlatformOperationError::unavailable())));
                });
            self.state.borrow_mut().task = Some(task);
        } else {
            complete(work());
        }
    }

    fn supports_lazy_suggestions(&self) -> bool {
        true
    }

    fn fetch_word_suggestions(
        &self,
        locale: &Locale,
        paragraph: &str,
        range: Range<usize>,
        cancelled: Arc<AtomicBool>,
        done: SpellCheckSuggestionsCallback,
    ) {
        if self.scope.is_cancelled() || cancelled.load(Ordering::Acquire) {
            return;
        }
        if paragraph.len() > MAX_DOCUMENT_BYTES
            || paragraph
                .get(range.clone())
                .is_none_or(|word| word.is_empty() || word.len() > 4096 || word.contains('\0'))
        {
            done(Err(PlatformOperationError::new(
                incular_platform::PlatformOperationErrorKind::InvalidState,
            )));
            return;
        }
        let locale = match (self.resolve)(locale) {
            Ok(locale) => locale,
            Err(error) => {
                done(Err(error));
                return;
            }
        };
        let dictionary = DictionarySnapshot::capture(self.dictionary_revision);
        let (generation, latest, gate) = {
            let mut state = self.state.borrow_mut();
            if state.dictionary_revision != dictionary.value
                || !cache_lock(&state.cache)
                    .locale
                    .as_ref()
                    .is_some_and(|current| *current == locale)
            {
                drop(state);
                done(Err(PlatformOperationError::stale_resource()));
                return;
            }
            state.cancel_suggestion();
            (
                state.generation,
                state.latest.clone(),
                state.worker_gate.clone(),
            )
        };
        let paragraph = paragraph.to_owned();
        let suggest = self.suggest;
        let stop = cancelled.clone();
        let generation_token = latest.clone();
        let work = move || {
            let cancelled = || {
                stop.load(Ordering::Acquire)
                    || generation_token.load(Ordering::Acquire) != generation
                    || !dictionary.current()
            };
            if cancelled() {
                return Err(PlatformOperationError::stale_resource());
            }
            let _guard = gate
                .lock()
                .map_err(|_| PlatformOperationError::unavailable())?;
            if cancelled() {
                return Err(PlatformOperationError::stale_resource());
            }
            suggest(&locale, &paragraph, range, &cancelled)
        };
        let complete = move |result| {
            if !cancelled.load(Ordering::Acquire)
                && latest.load(Ordering::Acquire) == generation
                && dictionary.current()
            {
                done(result);
            }
        };
        if self.worker {
            let task = self
                .spawner
                .spawn_blocking_in(&self.scope, work, move |result, _| {
                    complete(result.unwrap_or_else(|_| Err(PlatformOperationError::unavailable())));
                });
            self.state.borrow_mut().suggestion_task = Some(task);
        } else if self.sliced {
            self.state.borrow_mut().ui_suggestion_pending =
                Some(Box::new(move || complete(work())));
            schedule_ui_suggestion(&self.state);
        } else {
            complete(work());
        }
    }

    fn supports_word_actions(&self) -> bool {
        true
    }

    fn word_action(
        &self,
        locale: &Locale,
        word: &str,
        action: SpellCheckWordAction,
        done: SpellCheckWordCallback,
    ) {
        if self.scope.is_cancelled() {
            done(Err(PlatformOperationError::stale_resource()));
            return;
        }
        if word.is_empty() || word.len() > 4096 || word.contains('\0') {
            done(Err(PlatformOperationError::new(
                incular_platform::PlatformOperationErrorKind::InvalidState,
            )));
            return;
        }
        let locale = match (self.resolve)(locale) {
            Ok(locale) => locale,
            Err(error) => {
                done(Err(error));
                return;
            }
        };
        let dictionary = DictionarySnapshot::capture(self.dictionary_revision);
        let stale = {
            let state = self.state.borrow();
            state.dictionary_revision != dictionary.value
                || cache_lock(&state.cache).locale.as_ref() != Some(&locale)
        };
        if stale {
            done(Err(PlatformOperationError::stale_resource()));
            return;
        }
        if action == SpellCheckWordAction::Ignore {
            let mut state = self.state.borrow_mut();
            state.cancel();
            cache_lock(&state.cache)
                .ignored
                .entry(locale)
                .or_default()
                .insert(word.to_owned());
            drop(state);
            done(Ok(()));
            return;
        }
        let (cache, gate) = {
            let mut state = self.state.borrow_mut();
            state.invalidate();
            (state.cache.clone(), state.worker_gate.clone())
        };
        let weak = Rc::downgrade(&self.state);
        let word = word.to_owned();
        let learn = self.learn;
        let work = move || {
            let _guard = gate
                .lock()
                .map_err(|_| PlatformOperationError::unavailable())?;
            let result = learn(&locale, &word);
            // Retire pre-learn results even if the UI callback was superseded.
            if result.is_ok() {
                dictionary.revision.fetch_add(1, Ordering::AcqRel);
                cache_lock(&cache).invalidate();
            }
            result
        };
        let complete = move |result: PlatformOperationResult| {
            if weak.upgrade().is_some() {
                done(result);
            }
        };
        if self.worker {
            self.spawner
                .spawn_blocking_in(&self.scope, work, move |result, _| {
                    complete(result.unwrap_or_else(|_| Err(PlatformOperationError::unavailable())));
                });
        } else {
            complete(work());
        }
    }
}

#[cfg(test)]
#[path = "../tests/unit/spell_check.rs"]
mod tests;
