//! Keeps the screen on through the app's view, which needs no permission.

use super::java;
use incular_platform::{
    CapabilitySupport,
    device::post_to_ui_thread,
    screen::{Capabilities, install_host},
};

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
    java::call_void(c"setAppKeepsScreenOn", c"(Z)V", &[java::Arg::Bool(on)]);
}
