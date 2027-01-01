use incular_config::ContentSensitivity::{AutoSensitive, NotSensitive, Sensitive};
use incular_platform::{
    ContentSensitivityBackend, ContentSensitivityCapability, ContentSensitivityNoOpReason,
    ContentSensitivityOutcome, HidingContentSensitivityBackend,
};

#[test]
fn only_sensitive_content_hides_a_window() {
    let mut calls = Vec::new();
    let mut backend =
        HidingContentSensitivityBackend::new(ContentSensitivityCapability::Supported, |hidden| {
            calls.push(hidden);
            true
        });
    for sensitivity in [AutoSensitive, Sensitive, AutoSensitive, NotSensitive] {
        assert_eq!(
            backend.apply(sensitivity),
            ContentSensitivityOutcome::Applied { sensitivity }
        );
    }
    assert_eq!(
        backend.apply(NotSensitive),
        ContentSensitivityOutcome::NoOp {
            requested: NotSensitive,
            reason: ContentSensitivityNoOpReason::Unchanged,
        }
    );
    assert_eq!(calls, [true, false]);
}

#[test]
fn a_refused_change_can_be_tried_again() {
    let mut answers = [false, true].into_iter();
    let mut backend =
        HidingContentSensitivityBackend::new(ContentSensitivityCapability::Supported, |_| {
            answers.next().expect("two tries")
        });
    assert_eq!(
        backend.apply(Sensitive),
        ContentSensitivityOutcome::NoOp {
            requested: Sensitive,
            reason: ContentSensitivityNoOpReason::Refused,
        }
    );
    assert!(!backend.apply(Sensitive).is_noop());
}
