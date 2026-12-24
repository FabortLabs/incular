use incular_ios::keyboard_inset::{Frame, KeyboardChange, KeyboardNotice, Spring};

const SCREEN: Frame = Frame::new(0.0, 0.0, 390.0, 844.0);
const DOCKED: Frame = Frame::new(0.0, 508.0, 390.0, 336.0);

fn change(notice: KeyboardNotice, keyboard: Frame) -> KeyboardChange {
    KeyboardChange {
        notice,
        keyboard,
        view: SCREEN,
        screen: SCREEN,
        local: true,
        floating_window: false,
    }
}

#[test]
fn a_docked_keyboard_covers_its_height() {
    assert_eq!(
        change(KeyboardNotice::WillShow, DOCKED).inset(),
        Some(336.0)
    );
}

#[test]
fn only_the_part_over_the_view_counts() {
    let change = KeyboardChange {
        view: Frame::new(0.0, 100.0, 390.0, 600.0),
        ..change(KeyboardNotice::WillShow, DOCKED)
    };
    assert_eq!(change.inset(), Some(192.0));
}

#[test]
fn hiding_leaves_nothing_covered() {
    assert_eq!(change(KeyboardNotice::WillHide, DOCKED).inset(), Some(0.0));
    let below = Frame::new(0.0, 844.0, 390.0, 336.0);
    assert_eq!(
        change(KeyboardNotice::WillChangeFrame, below).inset(),
        Some(0.0)
    );
}

#[test]
fn a_floating_keyboard_does_not_move_the_page() {
    let floating = Frame::new(40.0, 300.0, 320.0, 250.0);
    assert_eq!(
        change(KeyboardNotice::WillChangeFrame, floating).inset(),
        Some(0.0)
    );
}

#[test]
fn notices_for_something_else_are_ignored() {
    assert_eq!(
        change(KeyboardNotice::WillChangeFrame, Frame::default()).inset(),
        None
    );
    let other_app = KeyboardChange {
        local: false,
        ..change(KeyboardNotice::WillShow, DOCKED)
    };
    assert_eq!(other_app.inset(), None);
}

#[test]
fn a_window_in_slide_over_measures_from_its_own_bottom() {
    // The keyboard's frame ends where the window does, above the screen's end.
    let change = KeyboardChange {
        keyboard: Frame::new(0.0, 444.0, 390.0, 336.0),
        view: Frame::new(0.0, 20.0, 390.0, 760.0),
        floating_window: true,
        ..change(KeyboardNotice::WillShow, DOCKED)
    };
    assert_eq!(change.inset(), Some(336.0));
}

#[test]
fn the_page_follows_the_keyboard_from_start_to_end() {
    // What UIKit uses for the keyboard.
    let spring = Spring {
        stiffness: 1000.0,
        damping: 500.0,
        mass: 3.0,
        initial_velocity: 0.0,
    };
    let bouncy = Spring {
        damping: 20.0,
        ..spring
    };
    for spring in [spring, bouncy] {
        assert_eq!(spring.value(0.0, 336.0, 0.0), 0.0);
        assert!((spring.value(0.0, 336.0, 4.0) - 336.0).abs() < 1.0);
    }
    let samples: Vec<f64> = (0..30)
        .map(|frame| spring.value(0.0, 336.0, f64::from(frame) / 60.0))
        .collect();
    assert!(samples.is_sorted());
}
