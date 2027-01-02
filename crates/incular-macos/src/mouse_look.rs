//! The documented AppKit local monitor sees mouse delta events in our own
//! active window, excluding tablet subtypes. Winit's CoreGraphics cursor
//! association call returns synchronously; relinquish on focus/close.
use block2::RcBlock;
use incular_desktop::{
    NativeMouseLookEnd, NativeMouseLookEvent, NativeMouseLookSink, NativeMouseLookStart,
};
use incular_platform::{PlatformOperationError, PlatformOperationErrorKind};
use objc2::{MainThreadMarker, rc::Retained, runtime::AnyObject};
use objc2_app_kit::{NSApplication, NSEvent, NSEventMask, NSEventSubtype};
use std::{cell::RefCell, ptr::NonNull, rc::Rc};
use winit::window::{CursorGrabMode, Window, WindowId};

struct Registration {
    owner: WindowId,
    monitor: Retained<AnyObject>,
}
impl Drop for Registration {
    fn drop(&mut self) {
        // SAFETY: this token came from the application-local monitor API
        // and is removed exactly once on AppKit's event-loop thread.
        unsafe { NSEvent::removeMonitor(&self.monitor) };
    }
}

#[derive(Clone, Default)]
pub(crate) struct MouseLook(Rc<RefCell<Option<Registration>>>);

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
        sink: NativeMouseLookSink,
    ) -> Result<NativeMouseLookStart, PlatformOperationError> {
        let main = MainThreadMarker::new().ok_or_else(PlatformOperationError::unavailable)?;
        let native = super::content_view(window)
            .and_then(|v| v.window())
            .ok_or_else(PlatformOperationError::unavailable)?;
        if !native.isKeyWindow()
            || !NSApplication::sharedApplication(main).isActive()
            || self.0.borrow().is_some()
        {
            return Err(PlatformOperationError::new(
                PlatformOperationErrorKind::InvalidState,
            ));
        }
        window
            .set_cursor_grab(CursorGrabMode::Locked)
            .map_err(failure)?;
        let key = native.windowNumber();
        let block = RcBlock::new(move |event: NonNull<NSEvent>| -> *mut NSEvent {
            // SAFETY: AppKit borrows the live NSEvent for this local monitor.
            let event_ref = unsafe { event.as_ref() };
            if event_ref.windowNumber() == key
                && native.isKeyWindow()
                && MainThreadMarker::new()
                    .is_some_and(|main| NSApplication::sharedApplication(main).isActive())
                && !matches!(
                    event_ref.subtype(),
                    NSEventSubtype::TabletPoint | NSEventSubtype::TabletProximity
                )
            {
                // The monitor mask contains only mouse movement/drag
                // events, for which deltaX/deltaY are valid.
                let x = event_ref.deltaX();
                let y = event_ref.deltaY();
                if x != 0.0 || y != 0.0 {
                    sink(NativeMouseLookEvent::Motion {
                        delta_x: x,
                        delta_y: y,
                    });
                }
            }
            // Winit continues its normal native processing; the shared host
            // suppresses only its absolute mouse movement during actual lock.
            event.as_ptr()
        });
        let mask = NSEventMask::MouseMoved
            | NSEventMask::LeftMouseDragged
            | NSEventMask::RightMouseDragged
            | NSEventMask::OtherMouseDragged;
        // SAFETY: returns the borrowed event unmodified, local to our app.
        let monitor =
            unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(mask, &block) };
        let Some(monitor) = monitor else {
            let _ = window.set_cursor_grab(CursorGrabMode::None);
            return Err(PlatformOperationError::unavailable());
        };
        *self.0.borrow_mut() = Some(Registration {
            owner: window.id(),
            monitor,
        });
        Ok(NativeMouseLookStart::Acquired)
    }

    pub(crate) fn active(&self, window: &Window) -> bool {
        self.0
            .borrow()
            .as_ref()
            .is_some_and(|r| r.owner == window.id())
            && window.has_focus()
            && MainThreadMarker::new()
                .is_some_and(|main| NSApplication::sharedApplication(main).isActive())
    }

    pub(crate) fn end(&self, window: &Window) -> NativeMouseLookEnd {
        if self
            .0
            .borrow()
            .as_ref()
            .is_some_and(|r| r.owner == window.id())
        {
            self.0.borrow_mut().take();
            window
                .set_cursor_grab(CursorGrabMode::None)
                .map_err(failure)
        } else {
            Ok(())
        }
    }
}
