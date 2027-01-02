use super::*;

#[test]
fn stale_generation_cancelled() {
    let mut state = State::default();
    let first = state.cancel();
    let second = state.cancel();
    assert_ne!(first, second);
    assert_eq!(state.latest.load(Ordering::Acquire), second);
}

thread_local! {
    static CALLS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}
fn resolve(locale: &Locale) -> Result<Locale, PlatformOperationError> {
    Ok(locale.clone())
}

fn fake_check(
    _: &Locale,
    parts: &[String],
    cancelled: &dyn Fn() -> bool,
    complete: &mut dyn FnMut(&str, Vec<SuggestionSpan>),
) -> PlatformOperationResult {
    for part in parts {
        if cancelled() {
            return Err(PlatformOperationError::stale_resource());
        }
        CALLS.with(|calls| calls.borrow_mut().push(part.clone()));
        complete(
            part,
            part.match_indices("wrng")
                .map(|(start, word)| {
                    SuggestionSpan::new(start..start + word.len(), Vec::<String>::new())
                })
                .collect(),
        );
    }
    Ok(())
}
fn fake_suggest(
    _: &Locale,
    text: &str,
    range: Range<usize>,
    _: &dyn Fn() -> bool,
) -> Result<Vec<String>, PlatformOperationError> {
    assert_eq!(&text[range], "wrng");
    Ok(vec!["wrong".into()])
}
fn fake_learn(_: &Locale, _: &str) -> PlatformOperationResult {
    Ok(())
}

#[test]
fn provider_only_rechecks_changed_paragraphs_and_ignores_locally() {
    let runtime =
        incular_runtime::Runtime::new(incular_widgets::SizedBox::shrink().into()).unwrap();
    let checker = provider(
        runtime.spawner(),
        resolve,
        fake_check,
        fake_suggest,
        fake_learn,
        false,
    )();
    let locale: Locale = "en-US".parse().unwrap();
    let results = Rc::new(RefCell::new(Vec::new()));
    let request = |text: &str| {
        let results = results.clone();
        checker.fetch_spell_check_suggestions(
            &locale,
            text,
            Box::new(move |spans| results.borrow_mut().push(spans.unwrap())),
        );
    };
    CALLS.with(|calls| calls.borrow_mut().clear());
    request("wrng\nunchanged\n");
    request("wrng\nchanged\n");
    CALLS.with(|calls| assert_eq!(*calls.borrow(), ["wrng\n", "unchanged\n", "changed\n"]));
    assert_eq!(results.borrow()[1][0].range, 0..4);
    checker.word_action(
        &locale,
        "wrng",
        SpellCheckWordAction::Ignore,
        Box::new(|result| assert!(result.is_ok())),
    );
    request("wrng\nchanged\n");
    assert!(results.borrow()[2].is_empty());
    CALLS.with(|calls| assert_eq!(calls.borrow().len(), 3));
}

#[test]
fn worker_abandons_older_checks_before_delivery() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static WORKERS: AtomicUsize = AtomicUsize::new(0);
    fn worker(
        _: &Locale,
        parts: &[String],
        cancelled: &dyn Fn() -> bool,
        complete: &mut dyn FnMut(&str, Vec<SuggestionSpan>),
    ) -> PlatformOperationResult {
        WORKERS.fetch_add(1, Ordering::Relaxed);
        std::thread::sleep(std::time::Duration::from_millis(15));
        if cancelled() {
            return Err(PlatformOperationError::stale_resource());
        }
        for part in parts {
            complete(
                part,
                vec![SuggestionSpan::new(0..part.len(), Vec::<String>::new())],
            );
        }
        Ok(())
    }
    let mut runtime =
        incular_runtime::Runtime::new(incular_widgets::SizedBox::shrink().into()).unwrap();
    let checker = provider(
        runtime.spawner(),
        resolve,
        worker,
        fake_suggest,
        fake_learn,
        true,
    )();
    let locale: Locale = "en-US".parse().unwrap();
    let results = Rc::new(RefCell::new(Vec::new()));
    for text in ["a", "abcd"] {
        let results = results.clone();
        checker.fetch_spell_check_suggestions(
            &locale,
            text,
            Box::new(move |result| {
                if let Some(spans) = result {
                    results.borrow_mut().push(spans);
                }
            }),
        );
    }
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while results.borrow().is_empty() && std::time::Instant::now() < deadline {
        runtime.process_runtime_work();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(WORKERS.load(Ordering::Relaxed) >= 1);
    assert_eq!(results.borrow().len(), 1);
    assert_eq!(results.borrow()[0][0].range, 0..4);
}

#[test]
fn ui_batches_yield_at_paragraph_boundaries_and_drop_stale_work() {
    let latest = Arc::new(AtomicU64::new(1));
    let finished = Rc::new(RefCell::new(None));
    let result = finished.clone();
    let first = format!("{}\n", "a".repeat(4096));
    let cache = SharedCache::default();
    let locale: Locale = "en-US".parse().unwrap();
    let epoch = {
        let mut cache = cache_lock(&cache);
        changes(&mut cache, &locale, &format!("{first}wrng"));
        cache.epoch
    };
    let batch = UiBatch {
        locale,
        paragraphs: vec![first.clone(), "wrng".to_owned()],
        next: 0,
        cache: cache.clone(),
        epoch,
        dictionary: DictionarySnapshot::capture(&DICTIONARY_REVISION),
        check: fake_check,
        latest: latest.clone(),
        generation: 1,
        complete: Box::new(move |value| {
            assert!(
                result.borrow_mut().replace(value).is_none(),
                "duplicate completion"
            )
        }),
    };
    CALLS.with(|calls| calls.borrow_mut().clear());
    let remaining = batch.advance().expect("bytes force a slice boundary");
    CALLS.with(|calls| assert_eq!(calls.borrow().as_slice(), std::slice::from_ref(&first)));
    assert!(cache_lock(&cache).paragraphs[&first].is_some());
    assert!(finished.borrow().is_none());
    latest.store(2, Ordering::Release);
    assert!(remaining.advance().is_none());
    assert!(finished.borrow().is_none());
    CALLS.with(|calls| assert_eq!(calls.borrow().len(), 1));
}

#[test]
fn sliced_provider_replaces_pending_work_and_resumes_next_frame() {
    let mut runtime =
        incular_runtime::Runtime::new(incular_widgets::SizedBox::shrink().into()).unwrap();
    let checker = sliced_provider(
        runtime.spawner(),
        resolve,
        fake_check,
        fake_suggest,
        fake_learn,
    )();
    let locale: Locale = "en-US".parse().unwrap();
    let last = Rc::new(RefCell::new(None));
    CALLS.with(|calls| calls.borrow_mut().clear());
    checker.fetch_spell_check_suggestions(&locale, "obsolete", Box::new(|_| panic!("stale check")));
    let first = format!("{}\n", "a".repeat(4096));
    let text = format!("{first}wrng");
    let result = last.clone();
    checker.fetch_spell_check_suggestions(
        &locale,
        &text,
        Box::new(move |spans| {
            *result.borrow_mut() = spans;
        }),
    );
    CALLS.with(|calls| assert!(calls.borrow().is_empty()));
    let constraints = incular_config::Constraints::tight(incular_core::Size::new(40., 30.));
    runtime.run_frame(constraints).unwrap();
    CALLS.with(|calls| assert_eq!(*calls.borrow(), [first]));
    assert!(last.borrow().is_none());
    runtime.run_frame(constraints).unwrap();
    assert_eq!(last.borrow().as_ref().unwrap()[0].range, 4097..4101);
    CALLS.with(|calls| assert_eq!(calls.borrow().len(), 2));
    runtime.run_frame(constraints).unwrap();
    CALLS.with(|calls| assert_eq!(calls.borrow().len(), 2));
}

#[test]
fn typed_backend_failure_is_not_empty_success() {
    fn missing(
        _: &Locale,
        _: &[String],
        _: &dyn Fn() -> bool,
        _: &mut dyn FnMut(&str, Vec<SuggestionSpan>),
    ) -> PlatformOperationResult {
        Err(PlatformOperationError::unavailable())
    }
    let runtime =
        incular_runtime::Runtime::new(incular_widgets::SizedBox::shrink().into()).unwrap();
    let checker = provider(
        runtime.spawner(),
        resolve,
        missing,
        fake_suggest,
        fake_learn,
        false,
    )();
    let locale: Locale = "en-US".parse().unwrap();
    checker.fetch_spell_check_result(
        &locale,
        "wrong",
        Box::new(|result| {
            assert_eq!(
                result.unwrap_err().kind(),
                incular_platform::PlatformOperationErrorKind::Unavailable
            );
        }),
    );
    checker.fetch_spell_check_result(
        &locale,
        "",
        Box::new(|result| {
            assert!(result.unwrap().is_empty());
        }),
    );
}

#[test]
fn interrupted_first_check_makes_progress_across_twenty_long_document_edits() {
    let mut runtime =
        incular_runtime::Runtime::new(incular_widgets::SizedBox::shrink().into()).unwrap();
    let checker = sliced_provider(
        runtime.spawner(),
        resolve,
        fake_check,
        fake_suggest,
        fake_learn,
    )();
    let locale: Locale = "en-US".parse().unwrap();
    let mut paragraphs = (0..256)
        .map(|n| format!("{n}:{}\n", "x".repeat(4096)))
        .collect::<Vec<_>>();
    let constraints = incular_config::Constraints::tight(incular_core::Size::new(40., 30.));
    let delivered = Rc::new(std::cell::Cell::new(0));
    CALLS.with(|calls| calls.borrow_mut().clear());
    for edit in 0..20 {
        paragraphs[255] = format!("255:{edit}\n");
        let delivered = delivered.clone();
        checker.fetch_spell_check_result(
            &locale,
            &paragraphs.concat(),
            Box::new(move |r| {
                if r.is_ok() {
                    delivered.set(delivered.get() + 1);
                }
            }),
        );
        runtime.run_frame(constraints).unwrap();
    }
    CALLS.with(|calls| {
        let calls = calls.borrow();
        assert_eq!(calls.len(), 20);
        assert_eq!(
            calls.iter().collect::<std::collections::HashSet<_>>().len(),
            20
        );
    });
    assert_eq!(delivered.get(), 0);
    for _ in 0..256 {
        if delivered.get() != 0 {
            break;
        }
        runtime.run_frame(constraints).unwrap();
    }
    assert_eq!(delivered.get(), 1);
    CALLS.with(|calls| assert_eq!(calls.borrow().len(), 256));
}

#[test]
fn menu_requests_only_the_selected_word_and_can_be_cancelled() {
    use std::sync::atomic::{AtomicBool, AtomicUsize};
    static GUESSES: AtomicUsize = AtomicUsize::new(0);
    fn suggest(
        _: &Locale,
        text: &str,
        range: Range<usize>,
        _: &dyn Fn() -> bool,
    ) -> Result<Vec<String>, PlatformOperationError> {
        assert_eq!(&text[range], "wrng");
        GUESSES.fetch_add(1, Ordering::Relaxed);
        Ok(vec!["wrong".into()])
    }
    let mut runtime =
        incular_runtime::Runtime::new(incular_widgets::SizedBox::shrink().into()).unwrap();
    let checker = sliced_provider(runtime.spawner(), resolve, fake_check, suggest, fake_learn)();
    let locale: Locale = "en-US".parse().unwrap();
    let text = "wrng ".repeat(1000);
    let counted = Rc::new(std::cell::Cell::new(0));
    let copy = counted.clone();
    checker.fetch_spell_check_result(
        &locale,
        &text,
        Box::new(move |result| {
            let spans = result.unwrap();
            assert!(spans.iter().all(|s| s.suggestions.is_empty()));
            copy.set(spans.len());
        }),
    );
    let constraints = incular_config::Constraints::tight(incular_core::Size::new(40., 30.));
    runtime.run_frame(constraints).unwrap();
    assert_eq!(counted.get(), 1000);
    assert_eq!(GUESSES.load(Ordering::Relaxed), 0);
    let cancelled = Arc::new(AtomicBool::new(false));
    checker.fetch_word_suggestions(
        &locale,
        &text,
        0..4,
        cancelled.clone(),
        Box::new(|_| panic!("dismissed")),
    );
    cancelled.store(true, Ordering::Release);
    let received = Rc::new(RefCell::new(None));
    let result = received.clone();
    checker.fetch_word_suggestions(
        &locale,
        &text,
        100..104,
        Arc::new(AtomicBool::new(false)),
        Box::new(move |r| {
            result.replace(Some(r.unwrap()));
        }),
    );
    assert!(
        received.borrow().is_none(),
        "native guesses wait for a slice"
    );
    runtime.run_frame(constraints).unwrap();
    assert_eq!(GUESSES.load(Ordering::Relaxed), 1);
    assert_eq!(*received.borrow(), Some(vec!["wrong".to_owned()]));
}

fn in_flight_paragraph(privacy: bool) {
    use std::sync::atomic::{AtomicBool, AtomicUsize};
    static ENTERED: AtomicBool = AtomicBool::new(false);
    static RELEASE: AtomicBool = AtomicBool::new(false);
    static KEEP: AtomicUsize = AtomicUsize::new(0);
    ENTERED.store(false, Ordering::Release);
    RELEASE.store(false, Ordering::Release);
    KEEP.store(0, Ordering::Release);
    fn worker(
        _: &Locale,
        parts: &[String],
        cancelled: &dyn Fn() -> bool,
        complete: &mut dyn FnMut(&str, Vec<SuggestionSpan>),
    ) -> PlatformOperationResult {
        for part in parts {
            if cancelled() {
                return Err(PlatformOperationError::stale_resource());
            }
            if part == "keep\n" {
                KEEP.fetch_add(1, Ordering::Relaxed);
                if !ENTERED.swap(true, Ordering::AcqRel) {
                    let timeout = std::time::Instant::now() + std::time::Duration::from_secs(5);
                    while !RELEASE.load(Ordering::Acquire) && std::time::Instant::now() < timeout {
                        std::thread::sleep(std::time::Duration::from_millis(1));
                    }
                }
            }
            // A real indivisible dictionary call already in flight can
            // complete after cancellation. Publish only its paragraph.
            complete(part, Vec::new());
        }
        Ok(())
    }
    let mut runtime =
        incular_runtime::Runtime::new(incular_widgets::SizedBox::shrink().into()).unwrap();
    let checker = provider(
        runtime.spawner(),
        resolve,
        worker,
        fake_suggest,
        fake_learn,
        true,
    )();
    let locale: Locale = "en-US".parse().unwrap();
    checker.fetch_spell_check_result(&locale, "keep\nold", Box::new(|_| panic!("stale result")));
    let timeout = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !ENTERED.load(Ordering::Acquire) && std::time::Instant::now() < timeout {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert!(ENTERED.load(Ordering::Acquire));
    if privacy {
        checker.cancel_pending();
    }
    let received = Rc::new(std::cell::Cell::new(false));
    let answer = received.clone();
    checker.fetch_spell_check_result(
        &locale,
        "keep\nnew",
        Box::new(move |r| answer.set(r.is_ok())),
    );
    RELEASE.store(true, Ordering::Release);
    let timeout = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !received.get() && std::time::Instant::now() < timeout {
        runtime.process_runtime_work();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert!(received.get());
    assert_eq!(KEEP.load(Ordering::Relaxed), if privacy { 2 } else { 1 });
}
#[test]
fn worker_caches_an_in_flight_exact_paragraph_after_an_edit_but_not_privacy() {
    in_flight_paragraph(false);
    in_flight_paragraph(true);
}

#[test]
fn persistent_learn_invalidates_other_editors_but_ignore_stays_local() {
    // Isolate this fake dictionary's revision from unrelated parallel tests.
    static REVISION: AtomicU64 = AtomicU64::new(0);
    thread_local! { static LEARNED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
    fn check(
        locale: &Locale,
        parts: &[String],
        cancelled: &dyn Fn() -> bool,
        complete: &mut dyn FnMut(&str, Vec<SuggestionSpan>),
    ) -> PlatformOperationResult {
        if LEARNED.get() {
            for part in parts {
                complete(part, Vec::new());
            }
            Ok(())
        } else {
            fake_check(locale, parts, cancelled, complete)
        }
    }
    fn learn(_: &Locale, _: &str) -> PlatformOperationResult {
        LEARNED.set(true);
        Ok(())
    }
    let runtime =
        incular_runtime::Runtime::new(incular_widgets::SizedBox::shrink().into()).unwrap();
    let first = provider_impl(
        runtime.spawner(),
        resolve,
        check,
        fake_suggest,
        learn,
        Execution::Inline,
        &REVISION,
    )();
    let second = provider_impl(
        runtime.spawner(),
        resolve,
        check,
        fake_suggest,
        learn,
        Execution::Inline,
        &REVISION,
    )();
    let locale: Locale = "en-US".parse().unwrap();
    let fetch = |checker: &dyn SpellCheckService| {
        let answer = Rc::new(RefCell::new(None));
        let copy = answer.clone();
        checker.fetch_spell_check_result(
            &locale,
            "wrng",
            Box::new(move |result| {
                copy.replace(Some(result.unwrap()));
            }),
        );
        answer.borrow_mut().take().unwrap()
    };
    LEARNED.set(false);
    assert_eq!(fetch(&*first).len(), 1);
    assert_eq!(fetch(&*second).len(), 1);
    first.word_action(
        &locale,
        "wrng",
        SpellCheckWordAction::Ignore,
        Box::new(|r| r.unwrap()),
    );
    assert!(fetch(&*first).is_empty());
    assert_eq!(fetch(&*second).len(), 1);
    first.word_action(
        &locale,
        "wrng",
        SpellCheckWordAction::Learn,
        Box::new(|r| r.unwrap()),
    );
    // An older menu must not ask for guesses after the mutation.
    second.fetch_word_suggestions(
        &locale,
        "wrng",
        0..4,
        Arc::new(AtomicBool::new(false)),
        Box::new(|result| {
            assert_eq!(
                result.unwrap_err().kind(),
                incular_platform::PlatformOperationErrorKind::StaleResource
            )
        }),
    );
    assert!(fetch(&*first).is_empty());
    assert!(fetch(&*second).is_empty());
}

#[test]
fn dictionary_mutation_during_native_check_rejects_old_result() {
    static REVISION: AtomicU64 = AtomicU64::new(0);
    fn check(
        _: &Locale,
        parts: &[String],
        _: &dyn Fn() -> bool,
        complete: &mut dyn FnMut(&str, Vec<SuggestionSpan>),
    ) -> PlatformOperationResult {
        let changed = REVISION.load(Ordering::Acquire) == 0;
        if changed {
            // A native Learn in another checker may finish while this
            // indivisible native call is still returning old results.
            REVISION.fetch_add(1, Ordering::AcqRel);
        }
        for part in parts {
            complete(
                part,
                if changed {
                    vec![SuggestionSpan::new(0..part.len(), Vec::<String>::new())]
                } else {
                    Vec::new()
                },
            );
        }
        Ok(())
    }
    let runtime =
        incular_runtime::Runtime::new(incular_widgets::SizedBox::shrink().into()).unwrap();
    let checker = provider_impl(
        runtime.spawner(),
        resolve,
        check,
        fake_suggest,
        fake_learn,
        Execution::Inline,
        &REVISION,
    )();
    let locale: Locale = "en-US".parse().unwrap();
    checker.fetch_spell_check_result(
        &locale,
        "wrng",
        Box::new(|result| {
            assert_eq!(
                result.unwrap_err().kind(),
                incular_platform::PlatformOperationErrorKind::StaleResource
            );
        }),
    );
    checker.fetch_spell_check_result(
        &locale,
        "wrng",
        Box::new(|result| assert!(result.unwrap().is_empty())),
    );
}

#[test]
fn dictionary_mutation_retires_pending_ui_batch_before_next_native_call() {
    static REVISION: AtomicU64 = AtomicU64::new(0);
    let result = Rc::new(RefCell::new(None));
    let copy = result.clone();
    let first = format!("{}\n", "a".repeat(4096));
    let cache = SharedCache::default();
    let locale: Locale = "en-US".parse().unwrap();
    let epoch = {
        let mut cache = cache_lock(&cache);
        changes(&mut cache, &locale, &format!("{first}wrng"));
        cache.epoch
    };
    let batch = UiBatch {
        locale,
        paragraphs: vec![first.clone(), "wrng".to_owned()],
        next: 0,
        check: fake_check,
        latest: Arc::new(AtomicU64::new(1)),
        generation: 1,
        cache,
        epoch,
        dictionary: DictionarySnapshot::capture(&REVISION),
        complete: Box::new(move |answer| {
            copy.replace(Some(answer));
        }),
    };
    CALLS.with(|calls| calls.borrow_mut().clear());
    let remaining = batch.advance().unwrap();
    REVISION.fetch_add(1, Ordering::AcqRel);
    assert!(remaining.advance().is_none());
    assert_eq!(
        result.borrow_mut().take().unwrap().unwrap_err().kind(),
        incular_platform::PlatformOperationErrorKind::StaleResource
    );
    CALLS.with(|calls| assert_eq!(*calls.borrow(), [first]));
}
