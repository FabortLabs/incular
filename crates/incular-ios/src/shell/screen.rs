//! Keeps the screen on by turning off the timer that locks it. iOS heeds that
//! only while the app is in front.

use incular_platform::{
    CapabilitySupport,
    device::post_to_ui_thread,
    screen::{Capabilities, install_host},
};
use objc2_foundation::MainThreadMarker;
use objc2_ui_kit::UIApplication;

pub(super) fn install() {
    install_host(
        Capabilities::new(CapabilitySupport::Supported),
        |reply| {
            post_to_ui_thread(move || {
                keep_on(true);
                reply.send(Ok(()));
            });
        },
        || post_to_ui_thread(|| keep_on(false)),
    );
}

fn keep_on(on: bool) {
    let mtm = MainThreadMarker::new().expect("UI work runs on the main thread");
    UIApplication::sharedApplication(mtm).setIdleTimerDisabled(on);
}
