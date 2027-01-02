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
fn fake_check(
    _: &Locale,
    parts: &[String],
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<Vec<SuggestionSpan>>, PlatformOperationError> {
    parts
        .iter()
        .map(|part| {
            if cancelled() {
                return Err(PlatformOperationError::stale_resource());
            }
            CALLS.with(|calls| calls.borrow_mut().push(part.clone()));
            Ok(part
                .match_indices("wrng")
                .map(|(start, word)| SuggestionSpan::new(start..start + word.len(), ["wrong"]))
                .collect())
        })
        .collect()
}
fn fake_learn(_: &Locale, _: &str) -> PlatformOperationResult {
    Ok(())
}

#[test]
fn provider_only_rechecks_changed_paragraphs_and_ignores_locally() {
    let runtime =
        incular_runtime::Runtime::new(incular_widgets::SizedBox::shrink().into()).unwrap();
    let checker = provider(runtime.spawner(), fake_check, fake_learn, false)();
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
    ) -> Result<Vec<Vec<SuggestionSpan>>, PlatformOperationError> {
        WORKERS.fetch_add(1, Ordering::Relaxed);
        std::thread::sleep(std::time::Duration::from_millis(15));
        if cancelled() {
            return Err(PlatformOperationError::stale_resource());
        }
        Ok(parts
            .iter()
            .map(|part| vec![SuggestionSpan::new(0..part.len(), ["fix"])])
            .collect())
    }
    let mut runtime =
        incular_runtime::Runtime::new(incular_widgets::SizedBox::shrink().into()).unwrap();
    let checker = provider(runtime.spawner(), worker, fake_learn, true)();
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
    let batch = UiBatch {
        locale: "en-US".parse().unwrap(),
        paragraphs: vec![first.clone(), "wrng".to_owned()],
        results: Vec::new(),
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
    CALLS.with(|calls| assert_eq!(*calls.borrow(), [first]));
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
    let checker = sliced_provider(runtime.spawner(), fake_check, fake_learn)();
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
    fn missing(_: &Locale, _: &[String], _: &dyn Fn() -> bool) -> BatchResult {
        Err(PlatformOperationError::unavailable())
    }
    let runtime =
        incular_runtime::Runtime::new(incular_widgets::SizedBox::shrink().into()).unwrap();
    let checker = provider(runtime.spawner(), missing, fake_learn, false)();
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
