//! Winit implements Locked on Win32 as a one-pixel ClipCursor rectangle.
//! Verify the native clip, not merely the request's successful return.
use incular_desktop::{NativeMouseLookEnd, NativeMouseLookStart};
use incular_platform::{PlatformOperationError, PlatformOperationErrorKind};
use raw_window_handle::RawWindowHandle;
use std::cell::Cell;
use windows_sys::Win32::{
    Foundation::RECT,
    UI::WindowsAndMessaging::{ClipCursor, GetClipCursor, GetForegroundWindow},
};
use winit::window::{CursorGrabMode, Window, WindowId};

#[derive(Clone, Default)]
pub(crate) struct MouseLook(Cell<Option<(WindowId, [i32; 4])>>);

fn clip() -> Option<[i32; 4]> {
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: Win32 writes one initialized RECT; no borrowed native handle.
    if unsafe { GetClipCursor(&mut rect) } == 0 {
        return None;
    }
    (rect.right.checked_sub(rect.left) == Some(1) && rect.bottom.checked_sub(rect.top) == Some(1))
        .then_some([rect.left, rect.top, rect.right, rect.bottom])
}

fn foreground(window: &Window) -> bool {
    let RawWindowHandle::Win32(handle) =
        incular_desktop::winit_adapter::raw_window_handles(window).window
    else {
        return false;
    };
    // SAFETY: GetForegroundWindow returns an opaque handle for comparison;
    // no dereference or access to another app.
    window.has_focus() && unsafe { GetForegroundWindow() } == handle.hwnd.get()
}

fn failure(error: winit::error::ExternalError) -> PlatformOperationError {
    match error {
        winit::error::ExternalError::NotSupported(_) => PlatformOperationError::unsupported(),
        _ => PlatformOperationError::with_context(
            PlatformOperationErrorKind::NativeFailure,
            error.to_string(),
        ),
    }
}

impl MouseLook {
    pub(crate) fn begin(
        &self,
        window: &Window,
    ) -> Result<NativeMouseLookStart, PlatformOperationError> {
        window
            .set_cursor_grab(CursorGrabMode::Locked)
            .map_err(failure)?;
        let Some(rect) = clip().filter(|_| foreground(window)) else {
            let _ = window.set_cursor_grab(CursorGrabMode::None);
            return Err(PlatformOperationError::new(
                PlatformOperationErrorKind::RejectedByPlatform,
            ));
        };
        self.0.set(Some((window.id(), rect)));
        Ok(NativeMouseLookStart::Acquired)
    }

    pub(crate) fn active(&self, window: &Window) -> bool {
        self.0.get().is_some_and(|(owner, rect)| {
            owner == window.id() && foreground(window) && clip() == Some(rect)
        })
    }

    pub(crate) fn end(&self, window: &Window) -> NativeMouseLookEnd {
        let Some((_, rect)) = self.0.get().filter(|(owner, _)| *owner == window.id()) else {
            return Ok(());
        };
        self.0.set(None);
        // Winit refreshes OS clipping only for the active HWND. On focus
        // loss its flags can be cleared while the OS clip is still ours.
        let result = window
            .set_cursor_grab(CursorGrabMode::None)
            .map_err(failure);
        if clip() == Some(rect) {
            // SAFETY: null releases the proven unchanged one-pixel clip
            // from this session. Never release a newly changed foreign clip.
            if unsafe { ClipCursor(std::ptr::null()) } == 0 {
                return Err(PlatformOperationError::new(
                    PlatformOperationErrorKind::NativeFailure,
                ));
            }
        }
        result
    }
}
