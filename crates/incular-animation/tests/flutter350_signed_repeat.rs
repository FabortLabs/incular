use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::Duration;

use incular_animation::{AnimationController, RepeatOptions};
use incular_core::time::Instant;

#[test]
fn negative_signed_repeat_is_rejected_without_changing_the_controller_or_its_run() {
    let clock = Instant::now();
    let controller = AnimationController::new(Duration::from_millis(100)).with_value(0.);
    let options = RepeatOptions::default().reverse(true);
    let reject = || {
        let failure = catch_unwind(AssertUnwindSafe(|| {
            controller.repeat_with_signed_count(clock, options, -1)
        }))
        .unwrap_err();
        assert_eq!(
            failure.downcast_ref::<&str>().copied(),
            Some("repeat count must be greater than zero")
        );
    };
    assert_eq!(controller.value(), 0.);
    reject();
    assert_eq!(controller.value(), 0.);
    assert!(!controller.is_animating());

    let active = controller.repeat_with_signed_count(clock, options, 1);
    let _ = controller.tick(clock + Duration::from_millis(25));
    assert_eq!(controller.value(), 0.25);
    reject();
    assert!(active.is_pending());
    assert_eq!(controller.value(), 0.25);
    let _ = controller.tick(clock + Duration::from_millis(100));
    assert!(active.is_complete());
    assert_eq!(controller.value(), 1.);
}
