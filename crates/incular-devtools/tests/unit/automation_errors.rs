use super::*;

#[test]
fn history_is_bounded_redacted_and_drained_once() {
    let history = ErrorRing::default();
    for index in 0..MAX_ERRORS + 4 {
        history.record(&format!("error {index}\n{}", "é".repeat(300)));
    }
    let batch = history.drain();
    assert_eq!(batch.entries.len(), MAX_ERRORS);
    assert_eq!(batch.dropped, 4);
    assert!(batch.entries[0].summary.starts_with("error 4 "));
    assert!(
        batch
            .entries
            .iter()
            .all(|entry| entry.summary.len() <= 512 && !entry.summary.contains('\n'))
    );
    assert_eq!(history.drain(), AutomationErrors::default());
}
