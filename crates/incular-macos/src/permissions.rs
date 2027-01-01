//! The privacy pages of System Settings; the prompts are `incular-host`'s.

use incular_platform::{
    device::{DeviceError, DeviceReply},
    permissions::Permission,
};
use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSString, NSURL};

pub(super) fn open_settings(permission: Permission, reply: DeviceReply<()>) {
    let page = match permission {
        Permission::Camera => "com.apple.preference.security?Privacy_Camera",
        Permission::Microphone => "com.apple.preference.security?Privacy_Microphone",
        Permission::Location => "com.apple.preference.security?Privacy_LocationServices",
        Permission::Bluetooth => "com.apple.preference.security?Privacy_Bluetooth",
        Permission::Notifications => "com.apple.preference.notifications",
        Permission::ScreenCapture => "com.apple.preference.security?Privacy_ScreenCapture",
        _ => return reply.send(Err(DeviceError::Unsupported)),
    };
    let address = NSString::from_str(&format!("x-apple.systempreferences:{page}"));
    let opened = NSURL::URLWithString(&address)
        .is_some_and(|url| NSWorkspace::sharedWorkspace().openURL(&url));
    reply.send(if opened {
        Ok(())
    } else {
        Err(DeviceError::Unavailable)
    });
}
