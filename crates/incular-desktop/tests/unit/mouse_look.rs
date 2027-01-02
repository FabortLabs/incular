use super::*;

#[test]
fn pending_is_not_active_and_only_one_window_owns_the_lock() {
    let mut look = MouseLook::default();
    let a = WindowId::from(1);
    let b = WindowId::from(2);
    let request = NativeRequestId::new(17);
    let generation = look.begin(a, Some(request)).unwrap();
    assert!(look.matches(a, generation));
    assert!(!look.active(a));
    assert_eq!(look.begin(b, None), None);
    assert!(look.take(b).is_none());
    assert_eq!(look.settle(LockPhase::Active), Some(request));
    assert!(look.active(a));
    assert!(!look.active(b));
    assert_eq!(look.take(a).unwrap().request, None);
    assert!(!look.active(a));
    assert!(!look.matches(a, generation));
}

#[test]
fn release_relock_never_accepts_stale_generation_or_unverified_motion() {
    let mut look = MouseLook::default();
    let a = WindowId::from(5);
    let first = look.begin(a, None).unwrap();
    assert_eq!(look.settle(LockPhase::Unverified), None);
    assert!(!look.active(a));
    assert_eq!(look.take(a).unwrap().generation, first);
    let second = look.begin(a, Some(NativeRequestId::new(9))).unwrap();
    assert_ne!(first, second);
    assert!(!look.matches(a, first));
    assert!(!look.active(a));
    let cancelled = look.take(a).unwrap();
    assert_eq!(cancelled.request, Some(NativeRequestId::new(9)));
    assert!(!look.matches(a, second));
}

#[test]
fn relative_motion_has_no_absolute_position_and_requires_finite_nonzero_delta() {
    use incular_platform::RelativeMouseMotionEvent;
    assert!(RelativeMouseMotionEvent::new(1, 0.0, -0.0).is_none());
    assert!(RelativeMouseMotionEvent::new(1, f64::NAN, 5.0).is_none());
    assert!(RelativeMouseMotionEvent::new(1, 5.0, f64::INFINITY).is_none());
    let sample = RelativeMouseMotionEvent::new(42, -1.25, 3.5).unwrap();
    assert_eq!(sample.device, 42);
    assert_eq!((sample.delta_x, sample.delta_y), (-1.25, 3.5));
}
