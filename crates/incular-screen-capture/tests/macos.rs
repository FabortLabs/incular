//! Captures the real main display, on a Mac that lets this process do so.

use incular_platform::{
    device::{BackgroundWork, install_background, install_ui_thread},
    permissions::{self, PermissionStatus},
};
use incular_screen_capture::{self as screen_capture, CaptureOptions};
use pollster::block_on;
use std::thread;

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    safe fn CGPreflightScreenCaptureAccess() -> bool;
}

/// Tests run one at a time and on the main thread, see `RUST_TEST_THREADS` in
/// `.cargo/config.toml`, so work for that thread can run where it is sent.
fn stand_in_for_the_application() {
    install_ui_thread(|work| work());
    install_background(|work| {
        thread::spawn(|| match work {
            BackgroundWork::Future(future) => block_on(future),
            BackgroundWork::Blocking(work) => work(),
        });
    });
}

#[test]
fn the_main_display_is_captured() {
    if !CGPreflightScreenCaptureAccess() {
        eprintln!("skipped: this process may not capture the screen");
        return;
    }
    stand_in_for_the_application();
    let _allowed = permissions::fake(|request| request.answer(PermissionStatus::Granted));
    let displays = block_on(screen_capture::displays());
    // Only the main thread may ask for them. With several test threads this is
    // another one.
    let Some(display) = displays
        .ok()
        .and_then(|displays| displays.into_iter().next())
    else {
        eprintln!("skipped: the displays are out of reach");
        return;
    };
    let options = CaptureOptions::new().display(display.id());
    let screenshot = block_on(screen_capture::screenshot_with(options))
        .unwrap()
        .expect("no dialog to close");
    assert_eq!(screenshot.size(), display.size());
}
