//! Win32 owner relationships for dialogs, satellites, tooltips and popups.

use incular_config::TransientRole;
use incular_desktop::DesktopPlatformServices;
use incular_platform::{
    NativeWindowSystem, PlatformOperationError, PlatformOperationErrorKind,
    PlatformOperationResult, WindowKind,
};
use raw_window_handle::RawWindowHandle;
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    UI::{
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{
            GWL_EXSTYLE, GWL_STYLE, GWLP_HWNDPARENT, GetWindowLongPtrW, SC_CLOSE, STYLESTRUCT,
            SW_HIDE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
            SetWindowLongPtrW, SetWindowPos, ShowWindow, WM_NCDESTROY, WM_STYLECHANGING,
            WM_SYSCOMMAND, WS_EX_DLGMODALFRAME, WS_EX_TOOLWINDOW, WS_SYSMENU,
        },
    },
};
use winit::{
    platform::windows::{WindowAttributesExtWindows, WindowExtWindows},
    window::{Window, WindowAttributes, WindowButtons},
};

use crate::WindowsDesktopPlatformServices;

const DIALOG_SUBCLASS: usize = 0x494E_4344;
/// The dialog has an owner.
const OWNED: usize = 1;
/// The dialog's owner is a tool window, so the dialog is one too.
const TOOL_WINDOW: usize = 2;
/// The dialog has a title bar. Winit counts the dialog frame into the size of
/// a window without one, though nothing draws it there.
const DECORATED: usize = 4;

pub(crate) fn hwnd(window: &Window) -> Option<HWND> {
    match incular_desktop::winit_adapter::raw_window_handles(window).window {
        RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
        _ => None,
    }
}

pub(crate) fn configure(
    services: &WindowsDesktopPlatformServices,
    system: NativeWindowSystem,
    parent: Option<&Window>,
    kind: WindowKind,
    attributes: WindowAttributes,
) -> WindowAttributes {
    if let (Some(role), Some(parent)) = (incular_desktop::transient_role(kind), parent) {
        return services.configure_transient_attributes(system, parent, role, attributes);
    }
    let owner = parent.and_then(hwnd);
    let buttons = match kind {
        WindowKind::Dialog if owner.is_some() => WindowButtons::empty(),
        WindowKind::Dialog => WindowButtons::CLOSE | WindowButtons::MINIMIZE,
        WindowKind::Satellite if attributes.resizable => {
            WindowButtons::CLOSE | WindowButtons::MAXIMIZE
        }
        WindowKind::Satellite => WindowButtons::CLOSE,
        _ => return attributes,
    };
    let attributes = attributes.with_enabled_buttons(buttons);
    match owner {
        Some(owner) => attributes.with_owner_window(owner).with_skip_taskbar(true),
        None => attributes,
    }
}

/// Styles a dialog until this is called again. Winit rewrites a window's
/// styles from its own flags whenever one changes, so the dialog's are put
/// back on the way.
pub(crate) fn style_dialog(parent: Option<&Window>, dialog: &Window) -> PlatformOperationResult {
    let decorated = dialog.is_decorated();
    let Some(dialog) = hwnd(dialog) else {
        return Err(PlatformOperationError::unavailable());
    };
    let mut traits = if decorated { DECORATED } else { 0 };
    if let Some(owner) = parent.and_then(hwnd) {
        traits |= OWNED;
        // SAFETY: the owner is a live window of this thread.
        let style = unsafe { GetWindowLongPtrW(owner, GWL_EXSTYLE) };
        if style as u32 & WS_EX_TOOLWINDOW != 0 {
            traits |= TOOL_WINDOW;
        }
    }
    // SAFETY: the dialog is a live window of this thread, and the procedure
    // removes itself when the window is destroyed. Its reference data is a
    // plain number. Writing the styles back sends them through it once.
    unsafe {
        if SetWindowSubclass(dialog, Some(dialog_procedure), DIALOG_SUBCLASS, traits) == 0 {
            return Err(PlatformOperationError::with_context(
                PlatformOperationErrorKind::NativeFailure,
                "Win32 could not style the dialog",
            ));
        }
        for index in [GWL_STYLE, GWL_EXSTYLE] {
            SetWindowLongPtrW(dialog, index, GetWindowLongPtrW(dialog, index));
        }
        SetWindowPos(
            dialog,
            0,
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER,
        );
    }
    Ok(())
}

unsafe extern "system" fn dialog_procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    traits: usize,
) -> LRESULT {
    match message {
        WM_STYLECHANGING => {
            // SAFETY: Windows passes a STYLESTRUCT that lives, and may be
            // changed, for the length of this message.
            let styles = unsafe { &mut *(lparam as *mut STYLESTRUCT) };
            // The index is a negative number in the low half of `wparam`.
            if wparam as i32 == GWL_EXSTYLE {
                if traits & DECORATED != 0 {
                    styles.styleNew |= WS_EX_DLGMODALFRAME;
                } else {
                    styles.styleNew &= !WS_EX_DLGMODALFRAME;
                }
                if traits & TOOL_WINDOW != 0 {
                    styles.styleNew |= WS_EX_TOOLWINDOW;
                }
            } else if wparam as i32 == GWL_STYLE && traits & OWNED != 0 {
                styles.styleNew &= !WS_SYSMENU;
            }
        }
        // Alt+F4 does not close an owned dialog, which has no close button.
        WM_SYSCOMMAND if traits & OWNED != 0 && wparam as u32 & 0xFFF0 == SC_CLOSE => return 0,
        WM_NCDESTROY => {
            // SAFETY: removes exactly the subclass this procedure serves.
            unsafe { RemoveWindowSubclass(window, Some(dialog_procedure), DIALOG_SUBCLASS) };
        }
        _ => {}
    }
    // SAFETY: forwards this very message along the subclass chain.
    unsafe { DefSubclassProc(window, message, wparam, lparam) }
}

pub(crate) fn attach(
    services: &WindowsDesktopPlatformServices,
    system: NativeWindowSystem,
    parent: &Window,
    child: &Window,
    kind: WindowKind,
) -> PlatformOperationResult {
    let (Some(owner), Some(window)) = (hwnd(parent), hwnd(child)) else {
        return Err(PlatformOperationError::unavailable());
    };
    // SAFETY: both windows are alive on this thread. For a top-level window
    // GWLP_HWNDPARENT is its owner.
    unsafe { SetWindowLongPtrW(window, GWLP_HWNDPARENT, owner) };
    match incular_desktop::transient_role(kind) {
        Some(role) => services.attach_transient(system, parent, child, role),
        None => Ok(()),
    }
}

pub(crate) fn set_visible(
    services: &WindowsDesktopPlatformServices,
    system: NativeWindowSystem,
    child: &Window,
    role: Option<TransientRole>,
    visible: bool,
) -> PlatformOperationResult {
    match role {
        Some(role) if visible => services.show_transient(system, child, role),
        Some(_) => {
            // Winit does not know this window is showing, so it would not
            // hide it.
            if let Some(window) = hwnd(child) {
                // SAFETY: the window is alive on this thread.
                unsafe { ShowWindow(window, SW_HIDE) };
            }
            Ok(())
        }
        None => {
            child.set_visible(visible);
            Ok(())
        }
    }
}

pub(crate) fn set_enabled(window: &Window, enabled: bool) {
    window.set_enable(enabled);
}
