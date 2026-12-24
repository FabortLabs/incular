//! Native views inside an Incular layout.
//!
//! An `AppKitView` widget names a view type. [`register_view_factory`] says
//! how to make one; without a factory the type may also be the name of an
//! AppKit class, such as `"NSDatePicker"`, that needs nothing but a frame.
//!
//! The views show above everything Incular draws, and AppKit gives them the
//! mouse and the keyboard as it does in any other window.

use incular_config::TextDirection;
use incular_core::Rect;
pub use incular_host::NativeViewRequest;
use incular_host::{NativeViewFactories, NativeViewHost, NativeViewSlot, NativeViews};
use incular_platform::{
    PlatformOperationError, PlatformOperationErrorKind, PlatformViewCommand, PlatformViewHostEvent,
};
use objc2::{
    ClassType, MainThreadOnly, define_class, msg_send,
    rc::{Allocated, Retained},
    runtime::{AnyClass, NSObject, NSObjectProtocol},
};
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSResponder, NSUserInterfaceLayoutDirection, NSView,
};
use objc2_foundation::{MainThreadMarker, NSPoint, NSRect, NSSize};
use std::{cell::RefCell, collections::HashMap, ffi::CString, rc::Rc};
use winit::window::{Window, WindowId};

thread_local! {
    static FACTORIES: NativeViewFactories<Retained<NSView>> = NativeViewFactories::default();
}

/// Makes the views of `AppKitView` widgets with `view_type` with `factory`
/// from now on. Call it on the main thread, before `incular::run` for
/// example.
pub fn register_view_factory(
    view_type: impl Into<String>,
    factory: impl Fn(NativeViewRequest<'_>) -> Retained<NSView> + 'static,
) {
    FACTORIES.with(|factories| factories.register(view_type, factory));
}

/// The native views of every window.
#[derive(Clone, Default)]
pub(crate) struct WindowViews(Rc<RefCell<HashMap<WindowId, Rc<NativeViewHost<AppKitViews>>>>>);

impl WindowViews {
    pub(crate) fn apply(
        &self,
        window: &Window,
        command: &PlatformViewCommand,
    ) -> Option<PlatformViewHostEvent> {
        let known = self.0.borrow().get(&window.id()).cloned();
        let host = match known {
            Some(host) => host,
            None => {
                let content = crate::content_view(window)?;
                let layer = AppKitViews::new(&content)?;
                let host = Rc::new(NativeViewHost::new(layer));
                self.0.borrow_mut().insert(window.id(), host.clone());
                host
            }
        };
        host.apply(command)
    }

    pub(crate) fn window_destroyed(&self, window: &Window) {
        let host = self.0.borrow_mut().remove(&window.id());
        if let Some(host) = host {
            host.clear();
            host.toolkit().layer.removeFromSuperview();
        }
    }
}

/// The layer of one window that holds its views.
struct AppKitViews {
    layer: Retained<ClippingView>,
}

/// A view and the frame that clips it.
#[derive(Clone)]
struct Shown {
    clip: Retained<ClippingView>,
    view: Retained<NSView>,
}

impl AppKitViews {
    fn new(content: &NSView) -> Option<Self> {
        let layer = ClippingView::new(MainThreadMarker::new()?);
        layer.setFrame(content.bounds());
        layer.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        layer.setWantsLayer(true);
        // Incular draws into a layer that AppKit does not know, so its order
        // has to be said.
        if let Some(layer) = layer.layer() {
            layer.setZPosition(1.0);
        }
        content.addSubview(&layer);
        Some(Self { layer })
    }
}

impl NativeViews for AppKitViews {
    type View = Shown;

    fn create(&self, request: NativeViewRequest<'_>) -> Result<Shown, PlatformOperationError> {
        let mtm = MainThreadMarker::new().ok_or_else(|| {
            PlatformOperationError::with_context(
                PlatformOperationErrorKind::InvalidState,
                "native views are made on the main thread",
            )
        })?;
        let view = FACTORIES
            .with(|factories| factories.create(request))
            .or_else(|error| view_of_class(request.view_type, mtm).ok_or(error))?;
        let clip = ClippingView::new(mtm);
        clip.setHidden(true);
        clip.addSubview(&view);
        let shown = Shown { clip, view };
        self.set_direction(&shown, request.direction);
        self.layer.addSubview(&shown.clip);
        Ok(shown)
    }

    fn place(&self, view: &Shown, slot: Option<NativeViewSlot>) {
        view.clip.setHidden(slot.is_none());
        let Some(slot) = slot else { return };
        for (view, rect) in [(&**view.clip, slot.clip), (&*view.view, slot.view)] {
            let frame = ns_rect(rect);
            if view.frame() != frame {
                view.setFrame(frame);
            }
        }
    }

    fn set_direction(&self, view: &Shown, direction: TextDirection) {
        view.view.setUserInterfaceLayoutDirection(match direction {
            TextDirection::Ltr => NSUserInterfaceLayoutDirection::LeftToRight,
            TextDirection::Rtl => NSUserInterfaceLayoutDirection::RightToLeft,
        });
    }

    // AppKit gave the view its events already; there is nothing to hold back
    // or to hand over. Flutter's macOS embedder leaves both out too.
    fn accept_gesture(&self, _view: &Shown) {}

    fn reject_gesture(&self, _view: &Shown) {}

    /// Gives the keyboard back to Incular's own view.
    fn clear_focus(&self, view: &Shown) {
        let Some(window) = view.view.window() else {
            return;
        };
        let focused = window
            .firstResponder()
            .and_then(|responder| responder.downcast::<NSView>().ok())
            .is_some_and(|focused| focused.isDescendantOf(&view.clip));
        // SAFETY: the superview is retained by its view hierarchy.
        if focused && let Some(content) = unsafe { self.layer.superview() } {
            window.makeFirstResponder(Some(&content));
        }
    }

    fn remove(&self, view: Shown) {
        self.clear_focus(&view);
        view.clip.removeFromSuperview();
    }
}

fn ns_rect(rect: Rect) -> NSRect {
    NSRect::new(
        NSPoint::new(f64::from(rect.origin.x), f64::from(rect.origin.y)),
        NSSize::new(f64::from(rect.size.width), f64::from(rect.size.height)),
    )
}

/// A new view of the AppKit class called `name`, for a type without a
/// factory.
fn view_of_class(name: &str, _mtm: MainThreadMarker) -> Option<Retained<NSView>> {
    let class = AnyClass::get(&CString::new(name).ok()?)?;
    let mut ancestor = Some(class);
    while ancestor.is_some_and(|class| class != NSView::class()) {
        ancestor = ancestor.and_then(AnyClass::superclass);
    }
    ancestor?;
    // SAFETY: the class is a kind of NSView, this is the main thread, and
    // `initWithFrame:` is the designated initializer of every such class.
    unsafe {
        let view: Allocated<NSView> = msg_send![class, alloc];
        msg_send![view, initWithFrame: NSRect::ZERO]
    }
}

define_class!(
    /// Clips what it holds and is not there itself: a click beside its views
    /// goes to what is behind. Like Incular it counts from the top.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IncularClippingView"]
    struct ClippingView;

    impl ClippingView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method_id(hitTest:))]
        fn hit_test(&self, point: NSPoint) -> Option<Retained<NSView>> {
            // SAFETY: forwarding to NSView's implementation.
            let hit: Option<Retained<NSView>> = unsafe { msg_send![super(self), hitTest: point] };
            hit.filter(|hit| !std::ptr::addr_eq(&**hit, self))
        }
    }

    unsafe impl NSObjectProtocol for ClippingView {}
);

impl ClippingView {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(());
        // SAFETY: `initWithFrame:` is NSView's designated initializer.
        let view: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
        view.setClipsToBounds(true);
        view
    }
}
