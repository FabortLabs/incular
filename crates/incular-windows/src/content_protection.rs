//! Keeps a window out of screenshots, recordings and shared screens.

use crate::owned_windows::hwnd;
use incular_platform::{
    ContentSensitivityBackend, ContentSensitivityCapability, HidingContentSensitivityBackend,
};
use std::sync::Arc;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE, WDA_MONITOR, WDA_NONE,
};
use winit::window::Window;

pub(crate) fn backend(window: &Arc<Window>) -> Box<dyn ContentSensitivityBackend> {
    let window = Arc::downgrade(window);
    Box::new(HidingContentSensitivityBackend::new(
        ContentSensitivityCapability::Supported,
        move |is_hidden| {
            let Some(hwnd) = window.upgrade().and_then(|window| hwnd(&window)) else {
                return false;
            };
            // SAFETY: the handle of a live window, on its thread.
            let set = |affinity| unsafe { SetWindowDisplayAffinity(hwnd, affinity) } != 0;
            if is_hidden {
                // Before Windows 10 2004 the window is black instead of absent.
                set(WDA_EXCLUDEFROMCAPTURE) || set(WDA_MONITOR)
            } else {
                set(WDA_NONE)
            }
        },
    ))
}
