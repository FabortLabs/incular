//! Opens addresses in the user's app for them. Links reach the app through
//! `activation`.

use incular_platform::{
    CapabilitySupport,
    device::{DeviceError, post_to_ui_thread},
    links::{Capabilities, Url, install_host, to_rfc3986},
};
use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSString, NSURL};

pub(super) fn install() {
    let supported = CapabilitySupport::Supported;
    install_host(Capabilities::new(supported, supported), |url, reply| {
        post_to_ui_thread(move || reply.send(open(&url)));
    });
}

fn open(url: &Url) -> Result<(), DeviceError> {
    let opened = NSURL::URLWithString(&NSString::from_str(&to_rfc3986(url)))
        .is_some_and(|url| NSWorkspace::sharedWorkspace().openURL(&url));
    if opened {
        Ok(())
    } else {
        Err(DeviceError::Unavailable)
    }
}
