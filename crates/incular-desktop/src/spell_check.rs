//! Per-editor paragraph memoization, native callbacks and cancellation.
use incular_config::Locale;
use incular_platform::{
    PlatformOperationError, PlatformOperationResult, SpellCheckCallback, SpellCheckResultCallback,
    SpellCheckService, SpellCheckWordAction, SpellCheckWordCallback, SuggestionSpan,
};
use incular_runtime::{RuntimeSpawner, TaskHandle, TaskScope};
use incular_widgets::DefaultSpellCheckProvider;
use std::{
    cell::RefCell,
    rc::Rc,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

mod cache;
pub use cache::utf16_range;
use cache::{Cache, changes, combine};

pub type CheckResult = Result<Vec<SuggestionSpan>, PlatformOperationError>;
pub type BatchCheck = fn(
    &Locale,
    &[String],
    &dyn Fn() -> bool,
) -> Result<Vec<Vec<SuggestionSpan>>, PlatformOperationError>;
pub type Learn = fn(&Locale, &str) -> PlatformOperationResult;
const MAX_DOCUMENT_BYTES: usize = 4 * 1024 * 1024;

#[derive(Default)]
struct State {
    cache: Cache,
    worker_gate: Arc<Mutex<()>>,
    latest: Arc<AtomicU64>,
    task: Option<TaskHandle>,
    generation: u64,
    ui_pending: Option<UiBatch>,
    ui_scheduled: bool,
}
impl State {
    fn cancel(&mut self) -> u64 {
        if let Some(task) = self.task.take() {
            task.cancel();
        }
        self.ui_pending = None;
        self.generation = self.generation.wrapping_add(1);
        self.latest.store(self.generation, Ordering::Release);
        self.generation
    }
}
impl Drop for State {
    fn drop(&mut self) {
        self.cancel();
    }
}
struct Checker {
    state: Rc<RefCell<State>>,
    spawner: RuntimeSpawner,
    scope: TaskScope,
    check: BatchCheck,
    learn: Learn,
    worker: bool,
    sliced: bool,
}

/// Native providers use the existing UI runtime's blocking worker only on
/// demand. AppKit may instead select the UI-thread path.
pub fn provider(
    spawner: RuntimeSpawner,
    check: BatchCheck,
    learn: Learn,
    worker: bool,
) -> DefaultSpellCheckProvider {
    provider_impl(spawner, check, learn, worker, false)
}

/// AppKit requires the exact-language spelling calls to stay on the UI thread.
/// Each changed paragraph is indivisible; batches yield between paragraphs.
pub fn sliced_provider(
    spawner: RuntimeSpawner,
    check: BatchCheck,
    learn: Learn,
) -> DefaultSpellCheckProvider {
    provider_impl(spawner, check, learn, false, true)
}

fn provider_impl(
    spawner: RuntimeSpawner,
    check: BatchCheck,
    learn: Learn,
    worker: bool,
    sliced: bool,
) -> DefaultSpellCheckProvider {
    Rc::new(move || {
        Rc::new(Checker {
            state: Rc::default(),
            spawner: spawner.clone(),
            scope: spawner.scope(),
            check,
            learn,
            worker,
            sliced,
        })
    })
}

type BatchResult = Result<Vec<Vec<SuggestionSpan>>, PlatformOperationError>;
type BatchDone = Box<dyn FnOnce((Vec<String>, BatchResult))>;

struct UiBatch {
    locale: Locale,
    paragraphs: Vec<String>,
    results: Vec<Vec<SuggestionSpan>>,
    check: BatchCheck,
    latest: Arc<AtomicU64>,
    generation: u64,
    complete: BatchDone,
}

impl UiBatch {
    fn advance(mut self) -> Option<Self> {
        let start = incular_core::time::Instant::now();
        let mut bytes = 0;
        while self.results.len() < self.paragraphs.len() {
            if self.latest.load(Ordering::Acquire) != self.generation {
                return None;
            }
            let part = &self.paragraphs[self.results.len()];
            bytes += part.len();
            match (self.check)(&self.locale, std::slice::from_ref(part), &|| {
                self.latest.load(Ordering::Acquire) != self.generation
            }) {
                Ok(mut result) if result.len() == 1 => {
                    self.results.push(result.pop().expect("one paragraph"))
                }
                Err(error) => {
                    (self.complete)((self.paragraphs, Err(error)));
                    return None;
                }
                _ => {
                    (self.complete)((self.paragraphs, Err(PlatformOperationError::unavailable())));
                    return None;
                }
            }
            // Native calls cannot be preempted. Yield at paragraph
            // boundaries before further work can monopolize a frame.
            if bytes >= 4096 || start.elapsed() >= std::time::Duration::from_millis(4) {
                break;
            }
        }
        if self.results.len() == self.paragraphs.len() {
            (self.complete)((self.paragraphs, Ok(self.results)));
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

impl SpellCheckService for Checker {
    fn cancel_pending(&self) {
        let mut state = self.state.borrow_mut();
        state.cancel();
        state.cache.paragraphs.clear();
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
        let mut state = self.state.borrow_mut();
        let generation = state.cancel();
        if text.len() > MAX_DOCUMENT_BYTES {
            state.cache.paragraphs.clear();
            drop(state);
            done(Err(PlatformOperationError::with_context(
                incular_platform::PlatformOperationErrorKind::InvalidState,
                "desktop spelling exceeds 4 MiB document limit",
            )));
            return;
        }
        let missing = changes(&mut state.cache, locale, text);
        if missing.is_empty() {
            let spans = combine(&state.cache, locale, text);
            drop(state);
            done(Ok(spans));
            return;
        }
        let latest = state.latest.clone();
        let gate = state.worker_gate.clone();
        drop(state);
        let weak = Rc::downgrade(&self.state);
        let text = text.to_owned();
        let locale = locale.clone();
        let check = self.check;
        let work_locale = locale.clone();
        let complete = move |(missing, results): (
            Vec<String>,
            Result<Vec<Vec<SuggestionSpan>>, PlatformOperationError>,
        )| {
            let Some(state) = weak.upgrade() else { return };
            let mut state = state.borrow_mut();
            if state.generation != generation {
                return;
            }
            state.task = None;
            let results = match results {
                Ok(results) if results.len() == missing.len() => results,
                Ok(_) => {
                    drop(state);
                    done(Err(PlatformOperationError::unavailable()));
                    return;
                }
                Err(error) => {
                    drop(state);
                    done(Err(error));
                    return;
                }
            };
            state
                .cache
                .paragraphs
                .extend(missing.into_iter().zip(results));
            let spans = combine(&state.cache, &locale, &text);
            drop(state);
            done(Ok(spans));
        };
        if self.sliced {
            self.state.borrow_mut().ui_pending = Some(UiBatch {
                locale: work_locale,
                paragraphs: missing,
                results: Vec::new(),
                check,
                latest,
                generation,
                complete: Box::new(complete),
            });
            schedule_ui(&self.state);
            return;
        }
        let work = move || {
            let results = (|| {
                if latest.load(Ordering::Acquire) != generation {
                    return Err(PlatformOperationError::stale_resource());
                }
                let _guard = gate
                    .lock()
                    .map_err(|_| PlatformOperationError::unavailable())?;
                if latest.load(Ordering::Acquire) != generation {
                    return Err(PlatformOperationError::stale_resource());
                }
                check(&work_locale, &missing, &|| {
                    latest.load(Ordering::Acquire) != generation
                })
            })();
            (missing, results)
        };
        if self.worker {
            let task = self
                .spawner
                .spawn_blocking_in(&self.scope, work, move |result, _| {
                    complete(result.unwrap_or_else(|_| {
                        (Vec::new(), Err(PlatformOperationError::unavailable()))
                    }));
                });
            self.state.borrow_mut().task = Some(task);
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
        if action == SpellCheckWordAction::Ignore {
            let mut state = self.state.borrow_mut();
            state.cancel();
            state
                .cache
                .ignored
                .entry(locale.clone())
                .or_default()
                .insert(word.to_owned());
            drop(state);
            done(Ok(()));
            return;
        }
        let gate = {
            let mut state = self.state.borrow_mut();
            state.cancel();
            state.cache.paragraphs.clear();
            state.worker_gate.clone()
        };
        let weak = Rc::downgrade(&self.state);
        let locale = locale.clone();
        let word = word.to_owned();
        let learn = self.learn;
        let work = move || {
            let _guard = gate
                .lock()
                .map_err(|_| PlatformOperationError::unavailable())?;
            learn(&locale, &word)
        };
        let complete = move |result: PlatformOperationResult| {
            let Some(state) = weak.upgrade() else { return };
            if result.is_ok() {
                let mut state = state.borrow_mut();
                state.cache.paragraphs.clear();
            }
            done(result);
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
