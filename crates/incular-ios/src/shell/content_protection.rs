//! Covers sensitive content while something else may see it: a recording, a
//! mirrored screen, or the app switcher, whose picture iOS takes once the app
//! is no longer active. Nothing keeps it out of a screenshot.

use super::{controller, launch};
use block2::RcBlock;
use incular_config::ContentSensitivity;
use incular_platform::set_app_hidden_from_own_capture;
use objc2::{msg_send, rc::Retained};
use objc2_foundation::{MainThreadMarker, NSNotification, NSNotificationCenter};
use objc2_ui_kit::{UIScreenCapturedDidChangeNotification, UIView, UIWindow};
use std::{
    cell::{Cell, RefCell},
    ptr::NonNull,
};

thread_local! {
    static IS_SENSITIVE: Cell<bool> = const { Cell::new(false) };
    static IS_ACTIVE: Cell<bool> = const { Cell::new(true) };
    static COVER: RefCell<Option<Retained<UIView>>> = const { RefCell::new(None) };
}

/// Follows the screen for as long as the app runs.
pub(super) fn observe() {
    let changed = RcBlock::new(|_: NonNull<NSNotification>| update());
    // SAFETY: a constant of UIKit, which posts it on the main thread, and a
    // block that takes what the center hands it.
    unsafe {
        let _ = NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
            Some(UIScreenCapturedDidChangeNotification),
            None,
            None,
            &changed,
        );
    }
}

pub(super) fn apply(sensitivity: ContentSensitivity) {
    let is_sensitive = sensitivity == ContentSensitivity::Sensitive;
    IS_SENSITIVE.set(is_sensitive);
    // ReplayKit's recording of the app by itself doesn't count as one of the
    // screen.
    set_app_hidden_from_own_capture(is_sensitive);
    update();
}

pub(super) fn set_active(is_active: bool) {
    IS_ACTIVE.set(is_active);
    update();
}

/// Covers the window, or uncovers it.
pub(super) fn update() {
    let window = controller()
        .filter(|_| IS_SENSITIVE.get())
        .and_then(|controller| controller.viewIfLoaded()?.window())
        .filter(|window| !IS_ACTIVE.get() || is_captured(window));
    let cover = COVER.take();
    let Some(window) = window else {
        if let Some(cover) = cover {
            cover.removeFromSuperview();
        }
        return;
    };
    let cover = cover.unwrap_or_else(|| {
        let cover = launch::launch_screen(MainThreadMarker::from(&*window));
        // What lies under it can't be seen, so it takes no touches.
        cover.setUserInteractionEnabled(true);
        cover
    });
    // Also takes it over from the window before, and brings it in front of what
    // the app presented since.
    launch::lay_over(&cover, &window);
    COVER.set(Some(cover));
}

fn is_captured(window: &UIWindow) -> bool {
    window.windowScene().is_some_and(|scene| {
        // SAFETY: a getter that `objc2-ui-kit` lacks, which takes nothing and
        // returns a `BOOL`.
        unsafe { msg_send![&*scene.screen(), isCaptured] }
    })
}
