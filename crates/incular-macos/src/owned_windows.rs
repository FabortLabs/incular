//! AppKit sheets for dialogs, and child windows for satellites, tooltips
//! and popups.

use std::{cell::RefCell, collections::HashSet};

use incular_desktop::DesktopPlatformServices;
use incular_platform::{
    NativeWindowSystem, PlatformOperationError, PlatformOperationResult, WindowKind,
};
use objc2::rc::Retained;
use objc2_app_kit::{NSWindow, NSWindowCollectionBehavior, NSWindowOrderingMode};
use objc2_foundation::NSOperationQueue;
use winit::window::{Window, WindowAttributes, WindowButtons};

use crate::{MacosDesktopPlatformServices, appkit_window};

thread_local! {
    /// Dialogs about to slide from their parent, by window address. One that
    /// closes first is taken out.
    static OPENING_SHEETS: RefCell<HashSet<usize>> = RefCell::default();
}

fn address(window: &NSWindow) -> usize {
    std::ptr::from_ref(window) as usize
}

pub(crate) fn configure(
    services: &MacosDesktopPlatformServices,
    system: NativeWindowSystem,
    parent: Option<&Window>,
    kind: WindowKind,
    attributes: WindowAttributes,
) -> WindowAttributes {
    match (incular_desktop::transient_role(kind), parent, kind) {
        (Some(role), Some(parent), _) => {
            services.configure_transient_attributes(system, parent, role, attributes)
        }
        (_, _, WindowKind::Dialog) => attributes.with_enabled_buttons(WindowButtons::CLOSE),
        (_, _, WindowKind::Satellite) => {
            attributes.with_enabled_buttons(WindowButtons::CLOSE | WindowButtons::MAXIMIZE)
        }
        _ => attributes,
    }
}

pub(crate) fn attach(
    services: &MacosDesktopPlatformServices,
    system: NativeWindowSystem,
    parent: &Window,
    child: &Window,
    kind: WindowKind,
) -> PlatformOperationResult {
    let (Some(parent_window), Some(window)) = (appkit_window(parent), appkit_window(child)) else {
        return Err(PlatformOperationError::unavailable());
    };
    match kind {
        WindowKind::Dialog => {
            window.setCollectionBehavior(NSWindowCollectionBehavior::FullScreenAuxiliary);
        }
        // AppKit shows a child window with its parent, so a hidden satellite
        // joins it when it shows.
        WindowKind::Satellite if window.isVisible() => add_child(&parent_window, &window),
        WindowKind::Satellite => {}
        _ => {
            if let Some(role) = incular_desktop::transient_role(kind)
                && window.isVisible()
            {
                return services.attach_transient(system, parent, child, role);
            }
        }
    }
    Ok(())
}

fn add_child(parent: &NSWindow, child: &NSWindow) {
    // SAFETY: both windows are retained by live Winit windows on the main
    // thread, and the relationship ends before either is dropped.
    unsafe { parent.addChildWindow_ordered(child, NSWindowOrderingMode::Above) };
}

pub(crate) fn set_visible(
    parent: &Window,
    child: &Window,
    kind: WindowKind,
    visible: bool,
) -> PlatformOperationResult {
    let (Some(parent), Some(window)) = (appkit_window(parent), appkit_window(child)) else {
        return Err(PlatformOperationError::unavailable());
    };
    match (kind, visible) {
        (WindowKind::Dialog, true) => open_sheet(parent, window),
        (WindowKind::Dialog, false) => close_sheet(&parent, &window),
        (WindowKind::Satellite, true) => {
            child.set_visible(true);
            add_child(&parent, &window);
        }
        // A tooltip or popup joins its parent without becoming key.
        (_, true) => add_child(&parent, &window),
        // Ordering a child window out also takes it from its parent.
        (_, false) => window.orderOut(None),
    }
    Ok(())
}

/// Slides the dialog out of its parent. AppKit runs a nested event loop for
/// the animation, so that starts from the main queue instead of from inside
/// the event being handled now, as in Flutter's runner.
fn open_sheet(parent: Retained<NSWindow>, sheet: Retained<NSWindow>) {
    OPENING_SHEETS.with_borrow_mut(|opening| opening.insert(address(&sheet)));
    let block = block2::RcBlock::new(move || {
        let opening = OPENING_SHEETS.with_borrow_mut(|opening| opening.remove(&address(&sheet)));
        // The application may show a dialog that is open already.
        if opening && !sheet.isSheet() {
            parent.beginCriticalSheet_completionHandler(&sheet, None);
        }
    });
    // SAFETY: the block holds main-thread objects, and this is the main
    // thread queueing it for the main thread.
    unsafe { NSOperationQueue::mainQueue().addOperationWithBlock(&block) };
}

fn close_sheet(parent: &NSWindow, sheet: &NSWindow) {
    OPENING_SHEETS.with_borrow_mut(|opening| opening.remove(&address(sheet)));
    if sheet.isSheet() {
        parent.endSheet(sheet);
    }
    sheet.orderOut(None);
}

pub(crate) fn detach(parent: &Window, child: &Window, kind: WindowKind) {
    let (Some(parent), Some(window)) = (appkit_window(parent), appkit_window(child)) else {
        return;
    };
    if kind == WindowKind::Dialog {
        close_sheet(&parent, &window);
    } else {
        parent.removeChildWindow(&window);
    }
}
