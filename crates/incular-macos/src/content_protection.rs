//! Keeps a window out of screenshots, recordings and shared screens, as far as
//! macOS goes along with it.

use crate::appkit_window;
use incular_platform::{
    ContentSensitivityBackend, ContentSensitivityCapability, HidingContentSensitivityBackend,
    WINDOW_SHARING_CHANGED,
};
use objc2_app_kit::NSWindowSharingType;
use objc2_foundation::{NSNotificationCenter, NSString};
use std::sync::Arc;
use winit::window::Window;

pub(crate) fn backend(window: &Arc<Window>) -> Box<dyn ContentSensitivityBackend> {
    // ScreenCaptureKit shows such windows again since then, and Apple has no
    // other way to hide them.
    let capability = if objc2::available!(macos = 15.4) {
        ContentSensitivityCapability::Unknown
    } else {
        ContentSensitivityCapability::Supported
    };
    let window = Arc::downgrade(window);
    Box::new(HidingContentSensitivityBackend::new(
        capability,
        move |is_hidden| {
            let Some(window) = window.upgrade().and_then(|window| appkit_window(&window)) else {
                return false;
            };
            window.setSharingType(if is_hidden {
                NSWindowSharingType::None
            } else {
                NSWindowSharingType::ReadOnly
            });
            // SAFETY: a name of our own, and no object.
            unsafe {
                NSNotificationCenter::defaultCenter()
                    .postNotificationName_object(&NSString::from_str(WINDOW_SHARING_CHANGED), None);
            }
            true
        },
    ))
}
