//! Hears of clipboard changes.

use incular_platform::{clipboard::report_change, device::DeviceError};
use windows_sys::Win32::{
    Foundation::{GetLastError, HWND, LPARAM, LRESULT, WPARAM},
    System::DataExchange::AddClipboardFormatListener,
    UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, HWND_MESSAGE, RegisterClassExW,
        WM_CLIPBOARDUPDATE, WNDCLASSEXW,
    },
};

pub(super) fn install() {
    incular_desktop::install_device_clipboard(Some(watch));
}

/// Runs on the UI thread, whose event loop dispatches the messages of the
/// window. The window stays until the process ends.
fn watch() -> Result<(), DeviceError> {
    let name: Vec<u16> = "IncularClipboardListener\0".encode_utf16().collect();
    let class = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        style: 0,
        lpfnWndProc: Some(window_procedure),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: 0,
        hIcon: 0,
        hCursor: 0,
        hbrBackground: 0,
        lpszMenuName: std::ptr::null(),
        lpszClassName: name.as_ptr(),
        hIconSm: 0,
    };
    // SAFETY: `class` and `name` outlive the calls, which copy both. A second
    // registration, after a failure below, only fails; the class is there.
    let window = unsafe {
        RegisterClassExW(&class);
        CreateWindowExW(
            0,
            name.as_ptr(),
            std::ptr::null(),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            0,
            0,
            std::ptr::null(),
        )
    };
    // SAFETY: the window was just created on this thread.
    if window != 0 && unsafe { AddClipboardFormatListener(window) } != 0 {
        return Ok(());
    }
    // SAFETY: reads this thread's error.
    let code = unsafe { GetLastError() };
    if window != 0 {
        // SAFETY: as above, and nothing else has it.
        unsafe { DestroyWindow(window) };
    }
    Err(DeviceError::Platform {
        code: code.into(),
        message: "Windows does not report clipboard changes".into(),
    })
}

unsafe extern "system" fn window_procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == WM_CLIPBOARDUPDATE {
        report_change();
        return 0;
    }
    // SAFETY: forwards exactly what Windows passed to this procedure.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}
