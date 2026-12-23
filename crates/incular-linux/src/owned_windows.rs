//! X11 hints that tie a dialog or satellite to its parent. Tooltips and
//! popups bypass the window manager, which the shared host already sets up.

use std::ffi::{CStr, c_int, c_ulong};

use incular_platform::{PlatformOperationError, PlatformOperationResult, WindowKind};
use raw_window_handle::{RawDisplayHandle, RawWindowHandle};
use winit::window::Window;
use x11_dl::xlib::{
    Display, False, PropModeReplace, USPosition, XA_ATOM, XA_WM_TRANSIENT_FOR, XSizeHints, Xlib,
};

fn x11(window: &Window) -> Option<(*mut Display, c_ulong)> {
    let handles = incular_desktop::winit_adapter::raw_window_handles(window);
    let RawWindowHandle::Xlib(window) = handles.window else {
        return None;
    };
    let Some(RawDisplayHandle::Xlib(display)) = handles.display else {
        return None;
    };
    Some((display.display?.as_ptr().cast(), window.window))
}

/// Asks the window manager to leave a window where it is put before it first
/// shows, instead of finding a place for it.
///
/// # Safety
///
/// `window` must be a live window on the live connection `display`.
unsafe fn keep_position(xlib: &Xlib, display: *mut Display, window: c_ulong) {
    // SAFETY: the structure is plain numbers, for which zero means unset.
    let mut hints: XSizeHints = unsafe { std::mem::zeroed() };
    let mut supplied = 0;
    // SAFETY: the caller vouches for the handles, and Xlib copies the hints
    // before the calls return.
    unsafe {
        (xlib.XGetWMNormalHints)(display, window, &mut hints, &mut supplied);
        hints.flags |= USPosition;
        (xlib.XSetWMNormalHints)(display, window, &mut hints);
    }
}

/// Keeps the window above its parent and out of the taskbar. A dialog is
/// also marked modal, which has to happen before it is first shown.
pub(crate) fn attach(
    xlib: &Xlib,
    parent: &Window,
    child: &Window,
    kind: WindowKind,
) -> PlatformOperationResult {
    let (Some((display, window)), Some((_, parent))) = (x11(child), x11(parent)) else {
        return Err(PlatformOperationError::unavailable());
    };
    let atom = |name: &CStr| {
        // SAFETY: the display is Winit's live connection and the name is
        // null-terminated.
        unsafe { (xlib.XInternAtom)(display, name.as_ptr(), False) }
    };
    // SAFETY: the connection and both windows belong to live Winit windows
    // of this thread. Xlib copies the atoms before the call returns.
    unsafe {
        (xlib.XSetTransientForHint)(display, window, parent);
        keep_position(xlib, display, window);
        if kind == WindowKind::Dialog && child.is_visible() != Some(true) {
            let states = [
                atom(c"_NET_WM_STATE_MODAL"),
                atom(c"_NET_WM_STATE_SKIP_TASKBAR"),
            ];
            (xlib.XChangeProperty)(
                display,
                window,
                atom(c"_NET_WM_STATE"),
                XA_ATOM,
                32,
                PropModeReplace,
                states.as_ptr().cast(),
                states.len() as c_int,
            );
        }
        (xlib.XFlush)(display);
    }
    Ok(())
}

pub(crate) fn detach(xlib: &Xlib, child: &Window) {
    if let Some((display, window)) = x11(child) {
        // SAFETY: the connection and window belong to a live Winit window.
        unsafe { (xlib.XDeleteProperty)(display, window, XA_WM_TRANSIENT_FOR) };
    }
}
