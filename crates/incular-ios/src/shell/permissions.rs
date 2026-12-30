//! The app's page in the Settings app; the prompts are `incular-host`'s.

use block2::RcBlock;
use incular_platform::{
    device::{DeviceError, DeviceReply},
    permissions::Permission,
};
use objc2::runtime::Bool;
use objc2_foundation::{MainThreadMarker, NSDictionary, NSURL};
use objc2_ui_kit::{UIApplication, UIApplicationOpenSettingsURLString};
use std::cell::Cell;

/// iOS has one page for all of an app's permissions.
pub(super) fn open_settings(_permission: Permission, reply: DeviceReply<()>) {
    // SAFETY: a constant string of UIKit.
    let address = unsafe { UIApplicationOpenSettingsURLString };
    let (Some(mtm), Some(url)) = (MainThreadMarker::new(), NSURL::URLWithString(address)) else {
        return reply.send(Err(DeviceError::Unavailable));
    };
    let reply = Cell::new(Some(reply));
    let done = RcBlock::new(move |opened: Bool| {
        if let Some(reply) = reply.take() {
            reply.send(if opened.as_bool() {
                Ok(())
            } else {
                Err(DeviceError::Unavailable)
            });
        }
    });
    // SAFETY: the options are empty, and UIKit calls the block once.
    unsafe {
        UIApplication::sharedApplication(mtm).openURL_options_completionHandler(
            &url,
            &NSDictionary::new(),
            Some(&done),
        );
    }
}
