use super::{
    Duration, Instant,
    NativeWindowSystem::{AppKit, Wayland, Web, Win32, X11},
    PhysicalSize, resize_deadline,
};

#[test]
fn only_a_visible_win32_resize_opens_a_single_100_ms_budget() {
    let previous = PhysicalSize::new(50, 20);
    let next = PhysicalSize::new(70, 20);
    let before = Instant::now();
    let end = resize_deadline(Some(Win32), previous, next, true, false, || true, || false).unwrap();
    let budget = Duration::from_millis(100);
    assert!(end >= before + budget && end <= Instant::now() + budget);
    for system in [None, Some(AppKit), Some(Wayland), Some(X11), Some(Web)] {
        assert!(
            resize_deadline(
                system,
                previous,
                next,
                true,
                false,
                || unreachable!(),
                || unreachable!()
            )
            .is_none()
        );
    }
}

#[test]
fn collapsed_repeated_hidden_occluded_and_unavailable_surfaces_do_not_wait() {
    let previous = PhysicalSize::new(50, 20);
    let next = PhysicalSize::new(70, 20);
    for (size, visible, occluded) in [
        (previous, true, false),
        (PhysicalSize::new(0, 1), true, false),
        (PhysicalSize::new(1, 0), true, false),
        (next, false, false),
        (next, true, true),
    ] {
        assert!(
            resize_deadline(
                Some(Win32),
                previous,
                size,
                visible,
                occluded,
                || unreachable!(),
                || unreachable!()
            )
            .is_none()
        );
    }
    assert!(
        resize_deadline(
            Some(Win32),
            previous,
            next,
            true,
            false,
            || false,
            || unreachable!()
        )
        .is_none()
    );
    assert!(resize_deadline(Some(Win32), previous, next, true, false, || true, || true).is_none());
}
