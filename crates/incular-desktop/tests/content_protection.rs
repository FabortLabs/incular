use incular_config::ContentSensitivity::{self, AutoSensitive, NotSensitive, Sensitive};
use incular_desktop::ContentProtection;
use incular_platform::{
    ContentSensitivityCapability, HidingContentSensitivityBackend, MemoryContentSensitivityBackend,
    NoopContentSensitivityBackend, PlatformOperationError, PlatformOperationErrorKind,
};

fn settled(own: ContentSensitivity, parent: ContentSensitivity) -> ContentSensitivity {
    let mut window = ContentProtection::new(Box::new(MemoryContentSensitivityBackend::supported()));
    window.request(own);
    window.settle(parent).expect("the backend takes all");
    window.applied()
}

#[test]
fn a_window_hides_for_itself_or_with_its_parent() {
    assert_eq!(settled(Sensitive, NotSensitive), Sensitive);
    assert_eq!(settled(NotSensitive, Sensitive), Sensitive);
    assert_eq!(settled(AutoSensitive, NotSensitive), AutoSensitive);

    let mut window = ContentProtection::new(Box::new(MemoryContentSensitivityBackend::supported()));
    window.request(AutoSensitive);
    for parent in [Sensitive, NotSensitive] {
        window.settle(parent).expect("the backend takes all");
        assert_eq!(window.applied(), parent.max(AutoSensitive));
    }
}

#[test]
fn a_system_that_hides_nothing_fails_only_what_was_asked() {
    let mut window = ContentProtection::new(Box::new(NoopContentSensitivityBackend));
    assert_eq!(window.settle(NotSensitive), Ok(()));
    window.request(Sensitive);
    assert_eq!(
        window.settle(NotSensitive),
        Err(PlatformOperationError::unsupported())
    );
    // A later change of its parent doesn't bring that up again.
    assert_eq!(window.settle(NotSensitive), Ok(()));
}

#[test]
fn a_refusal_leaves_the_window_as_it_was() {
    let refuses =
        HidingContentSensitivityBackend::new(ContentSensitivityCapability::Supported, |_| false);
    let mut window = ContentProtection::new(Box::new(refuses));
    window.request(Sensitive);
    let error = window.settle(NotSensitive).expect_err("the system refuses");
    assert_eq!(error.kind(), PlatformOperationErrorKind::RejectedByPlatform);
    assert_eq!(window.applied(), NotSensitive);
}
