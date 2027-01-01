//! Keeps the display on for as long as the UI thread asks for it.

use incular_platform::{
    CapabilitySupport,
    device::{DeviceError, post_to_ui_thread},
    screen::{Capabilities, install_host},
};
use windows_sys::Win32::System::Power::{
    ES_CONTINUOUS, ES_DISPLAY_REQUIRED, EXECUTION_STATE, SetThreadExecutionState,
};

pub(super) fn install() {
    install_host(
        Capabilities::new(CapabilitySupport::Supported),
        |reply| {
            post_to_ui_thread(move || {
                reply.send(if set(ES_CONTINUOUS | ES_DISPLAY_REQUIRED) {
                    Ok(())
                } else {
                    Err(DeviceError::Unavailable)
                });
            });
        },
        || {
            post_to_ui_thread(|| {
                set(ES_CONTINUOUS);
            });
        },
    );
}

/// Windows keeps the state of each thread, so this has to run on the same one
/// each time. It ends with the thread.
fn set(state: EXECUTION_STATE) -> bool {
    // SAFETY: the call takes only flags.
    unsafe { SetThreadExecutionState(state) != 0 }
}
