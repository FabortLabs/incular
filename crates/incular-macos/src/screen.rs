//! Keeps the display on through an activity of the process.

use incular_platform::{
    CapabilitySupport,
    device::post_to_ui_thread,
    screen::{Capabilities, install_host},
};
use objc2::{rc::Retained, runtime::ProtocolObject};
use objc2_foundation::{NSActivityOptions, NSObjectProtocol, NSProcessInfo, ns_string};
use std::cell::RefCell;

thread_local! {
    /// On the main thread, which alone begins and ends it.
    static ACTIVITY: RefCell<Option<Retained<ProtocolObject<dyn NSObjectProtocol>>>> =
        const { RefCell::new(None) };
}

pub(super) fn install() {
    install_host(
        Capabilities::new(CapabilitySupport::Supported),
        |reply| {
            post_to_ui_thread(move || {
                ACTIVITY.with_borrow_mut(|activity| {
                    activity.get_or_insert_with(|| {
                        NSProcessInfo::processInfo().beginActivityWithOptions_reason(
                            NSActivityOptions::IdleDisplaySleepDisabled,
                            ns_string!("Keeps the screen on"),
                        )
                    });
                });
                reply.send(Ok(()));
            });
        },
        || {
            post_to_ui_thread(|| {
                if let Some(activity) = ACTIVITY.take() {
                    // SAFETY: `beginActivity` returned it, and it ends once.
                    unsafe { NSProcessInfo::processInfo().endActivity(&activity) };
                }
            });
        },
    );
}
