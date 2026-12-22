//! Hearing about display and preference changes.
//!
//! Windows sends these broadcasts straight to the window procedure of every
//! top-level window. They never pass through the message queue, so an event
//! loop's message hook does not see them, and a message-only window is not
//! sent them. This owns a hidden top-level window that is.

use std::sync::OnceLock;
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, GWLP_USERDATA, GetWindowLongPtrW,
        RegisterClassExW, SetWindowLongPtrW, WM_DEVICECHANGE, WM_DISPLAYCHANGE, WM_DPICHANGED,
        WM_SETTINGCHANGE, WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SettingsChange {
    /// A display was added, removed, moved, resized or rescaled.
    Displays,
    /// A system preference, the work area or an input device changed.
    Preferences,
}

type Callback = Box<dyn Fn(SettingsChange)>;

/// A hidden window reporting changes until dropped. It is created, called
/// back and dropped on the thread running the event loop.
pub(crate) struct SettingsListener {
    window: HWND,
    /// Owned by this value; the window procedure borrows it.
    callback: *mut Callback,
}

// SAFETY: the callback only runs on the thread that created the window, and
// `Drop` leaves both alone on any other thread.
unsafe impl Send for SettingsListener {}

impl SettingsListener {
    /// `None` when Windows refuses the window.
    pub(crate) fn new(callback: impl Fn(SettingsChange) + Send + Sync + 'static) -> Option<Self> {
        let class = window_class()?;
        // SAFETY: the class is registered and stays so; no pointer passed
        // here outlives the call.
        let window = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class as usize as *const u16,
                std::ptr::null(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                std::ptr::null(),
            )
        };
        if window == 0 {
            return None;
        }
        let callback = Box::into_raw(Box::new(Box::new(callback) as Callback));
        // SAFETY: the window was just created on this thread. `callback`
        // stays allocated until the window is destroyed.
        unsafe { SetWindowLongPtrW(window, GWLP_USERDATA, callback as isize) };
        Some(Self { window, callback })
    }
}

impl Drop for SettingsListener {
    fn drop(&mut self) {
        // SAFETY: only the creating thread can destroy the window. On any
        // other the call fails and the callback is leaked rather than freed
        // under a window that can still be sent messages.
        if unsafe { DestroyWindow(self.window) } != 0 {
            // SAFETY: allocated by `new`, and nothing else can reach it now.
            drop(unsafe { Box::from_raw(self.callback) });
        }
    }
}

/// The listener's window class, registered once per process.
fn window_class() -> Option<u16> {
    static CLASS: OnceLock<u16> = OnceLock::new();
    let class = *CLASS.get_or_init(|| {
        let name: Vec<u16> = "IncularSettingsListener\0".encode_utf16().collect();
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
        // SAFETY: `class` and the name it points to live through the call,
        // which copies both.
        unsafe { RegisterClassExW(&class) }
    });
    (class != 0).then_some(class)
}

unsafe extern "system" fn window_procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let change = match message {
        WM_DISPLAYCHANGE | WM_DPICHANGED => Some(SettingsChange::Displays),
        WM_SETTINGCHANGE | WM_DEVICECHANGE => Some(SettingsChange::Preferences),
        _ => None,
    };
    if let Some(change) = change {
        // SAFETY: the value is null or the callback `SettingsListener::new`
        // stored, which outlives the window.
        let callback =
            unsafe { (GetWindowLongPtrW(window, GWLP_USERDATA) as *const Callback).as_ref() };
        if let Some(callback) = callback {
            callback(change);
        }
    }
    // SAFETY: forwards exactly what Windows passed to this procedure.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}
