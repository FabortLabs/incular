//! The app's page in the Settings app; the prompts are `incular-host`'s.

use incular_platform::{device::DeviceReply, permissions::Permission};
use objc2_ui_kit::UIApplicationOpenSettingsURLString;

/// iOS has one page for all of an app's permissions.
pub(super) fn open_settings(_permission: Permission, reply: DeviceReply<()>) {
    // SAFETY: a constant string of UIKit.
    let address = unsafe { UIApplicationOpenSettingsURLString };
    super::links::open(address, reply);
}
