//! The Metal-backed view that shows the app.

use super::{accessibility, pointers::Pointers, with_shell};
use crate::accessibility::ROOT;
use incular_platform::PhysicalSize;
use objc2::{
    ClassType, DefinedClass, MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{AnyClass, AnyObject, NSObject, NSObjectProtocol, ProtocolObject},
    sel,
};
use objc2_foundation::{MainThreadMarker, NSArray, NSPoint, NSRect, NSSet, NSSize};
use objc2_quartz_core::CAMetalLayer;
use objc2_ui_kit::{
    UICoordinateSpace, UIEvent, UIFocusItem, UIGestureRecognizer, UIGestureRecognizerDelegate,
    UIHoverGestureRecognizer, UIPanGestureRecognizer, UIPinchGestureRecognizer, UIResponder,
    UIScreen, UIScrollView, UIScrollViewDelegate, UITouch, UIView, UIViewAutoresizing,
};
use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, RawWindowHandle,
    UiKitWindowHandle, WindowHandle,
};
use std::{cell::Cell, ptr::NonNull, sync::Arc};

/// The view as a WGPU surface target.
struct UiKitSurface(NonNull<IncularView>);

// SAFETY: WGPU only reads the view pointer to find its `CAMetalLayer` while
// creating the surface on the main thread; the shell keeps the view retained
// for as long as the surface exists.
unsafe impl Send for UiKitSurface {}
// SAFETY: see `Send`.
unsafe impl Sync for UiKitSurface {}

impl HasWindowHandle for UiKitSurface {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let handle = UiKitWindowHandle::new(self.0.cast());
        // SAFETY: the view outlives the returned borrow (see `Send`).
        Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::UiKit(handle)) })
    }
}

impl HasDisplayHandle for UiKitSurface {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Ok(DisplayHandle::uikit())
    }
}

#[derive(Default)]
pub(super) struct ViewIvars {
    pointers: Pointers,
    /// The size waits for a rotation.
    size_held: Cell<bool>,
}

define_class!(
    #[unsafe(super(UIView, UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IncularView"]
    #[ivars = ViewIvars]
    pub(super) struct IncularView;

    impl IncularView {
        #[unsafe(method(layerClass))]
        fn layer_class() -> &'static AnyClass {
            CAMetalLayer::class()
        }

        #[unsafe(method(layoutSubviews))]
        fn layout_subviews(&self) {
            // SAFETY: forwarding to UIView's implementation.
            let _: () = unsafe { msg_send![super(self), layoutSubviews] };
            self.follow_screen_scale();
            self.report_size();
        }

        #[unsafe(method(safeAreaInsetsDidChange))]
        fn safe_area_insets_did_change(&self) {
            // SAFETY: forwarding to UIView's implementation.
            let _: () = unsafe { msg_send![super(self), safeAreaInsetsDidChange] };
            self.report_insets();
        }

        /// Something reads the screen. UIKit does not always say so before.
        #[unsafe(method(isAccessibilityElement))]
        fn is_accessibility_element(&self) -> bool {
            if self.is_shown() {
                accessibility::start();
            }
            false
        }

        #[unsafe(method_id(focusItemsInRect:))]
        fn focus_items_in_rect(
            &self,
            _rect: NSRect,
        ) -> Retained<NSArray<ProtocolObject<dyn UIFocusItem>>> {
            accessibility::focus_items(ROOT)
        }

        #[unsafe(method(rotationIsHalfDone:))]
        fn rotation_is_half_done(&self, _argument: Option<&AnyObject>) {
            self.ivars().size_held.set(false);
            self.report_insets();
            self.report_size();
        }

        #[unsafe(method(touchesBegan:withEvent:))]
        fn touches_began(&self, touches: &NSSet<UITouch>, event: Option<&UIEvent>) {
            self.forward_touches(touches, event, false);
        }

        #[unsafe(method(touchesMoved:withEvent:))]
        fn touches_moved(&self, touches: &NSSet<UITouch>, event: Option<&UIEvent>) {
            self.forward_touches(touches, event, false);
        }

        #[unsafe(method(touchesEnded:withEvent:))]
        fn touches_ended(&self, touches: &NSSet<UITouch>, event: Option<&UIEvent>) {
            self.forward_touches(touches, event, false);
        }

        #[unsafe(method(touchesCancelled:withEvent:))]
        fn touches_cancelled(&self, touches: &NSSet<UITouch>, event: Option<&UIEvent>) {
            self.forward_touches(touches, event, true);
        }

        #[unsafe(method(pointerHovers:))]
        fn pointer_hovers(&self, recognizer: &UIHoverGestureRecognizer) {
            self.ivars().pointers.hover(self, recognizer);
        }

        #[unsafe(method(wheelTurns:))]
        fn wheel_turns(&self, recognizer: &UIPanGestureRecognizer) {
            self.ivars().pointers.wheel(self, recognizer);
        }

        #[unsafe(method(trackpadPans:))]
        fn trackpad_pans(&self, recognizer: &UIPanGestureRecognizer) {
            self.ivars().pointers.trackpad_pan(self, recognizer);
        }

        #[unsafe(method(trackpadPinches:))]
        fn trackpad_pinches(&self, recognizer: &UIPinchGestureRecognizer) {
            self.ivars().pointers.trackpad_pinch(self, recognizer);
        }
    }

    unsafe impl NSObjectProtocol for IncularView {}

    unsafe impl UIScrollViewDelegate for IncularView {
        #[unsafe(method(scrollViewShouldScrollToTop:))]
        fn should_scroll_to_top(&self, _scroll_view: &UIScrollView) -> bool {
            with_shell(|shell| shell.engine.status_bar_tap());
            false
        }
    }

    unsafe impl UIGestureRecognizerDelegate for IncularView {
        #[unsafe(method(gestureRecognizer:shouldRecognizeSimultaneouslyWithGestureRecognizer:))]
        fn recognizes_together(
            &self,
            _recognizer: &UIGestureRecognizer,
            _other: &UIGestureRecognizer,
        ) -> bool {
            true
        }

        #[unsafe(method(gestureRecognizer:shouldReceiveEvent:))]
        fn receives_event(&self, recognizer: &UIGestureRecognizer, event: &UIEvent) -> bool {
            self.ivars().pointers.watch_for_inertia(self, recognizer, event);
            true
        }
    }
);

impl IncularView {
    pub(super) fn new(mtm: MainThreadMarker, frame: NSRect) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(ViewIvars::default());
        // SAFETY: `initWithFrame:` is UIView's designated initializer.
        let view: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: frame] };
        view.setMultipleTouchEnabled(true);
        view.listen_for_status_bar_taps(mtm);
        view.ivars().pointers.install(&view);
        super::text_input::accept_pencil(&view, mtm);
        super::cursor::install(&view, mtm);
        view
    }

    /// UIKit reports a tap on the status bar only to a scroll view that is
    /// away from its top, so this adds one of no height that never scrolls.
    fn listen_for_status_bar_taps(&self, mtm: MainThreadMarker) {
        const AWAY: f64 = 2.0;
        let scroll_view = UIScrollView::new(mtm);
        scroll_view.setAutoresizingMask(UIViewAutoresizing::FlexibleWidth);
        scroll_view.setFrame(NSRect::new(
            NSPoint::new(0.0, 0.0),
            NSSize::new(self.bounds().size.width, 0.0),
        ));
        scroll_view.setContentSize(NSSize::new(AWAY, AWAY));
        scroll_view.setContentOffset(NSPoint::new(AWAY, AWAY));
        // SAFETY: the delegate is a weak reference, and this view owns the
        // scroll view it answers for.
        unsafe { scroll_view.setDelegate(Some(ProtocolObject::from_ref(self))) };
        self.addSubview(&scroll_view);
    }

    /// Gives touches on this view, or on a native view in it, to the engine.
    pub(super) fn forward_touches(
        &self,
        touches: &NSSet<UITouch>,
        event: Option<&UIEvent>,
        cancelled: bool,
    ) {
        self.ivars()
            .pointers
            .touches(self, touches, event, cancelled);
    }

    fn screen(&self) -> Option<Retained<UIScreen>> {
        Some(self.window()?.windowScene()?.screen())
    }

    pub(super) fn screen_bounds(&self) -> Option<NSRect> {
        Some(self.screen()?.bounds())
    }

    pub(super) fn frame_on_screen(&self) -> NSRect {
        let bounds = self.bounds();
        self.screen().map_or(bounds, |screen| {
            let space = screen.coordinateSpace();
            UICoordinateSpace::convertRect_toCoordinateSpace(&**self, bounds, &space)
        })
    }

    /// Keeps the current size for `seconds`, until a rotation is half done.
    pub(super) fn hold_size_for(&self, seconds: f64) {
        self.ivars().size_held.set(true);
        // SAFETY: the selector takes one object argument, which may be nil,
        // and the run loop retains the view until then.
        unsafe {
            let _: () = msg_send![
                self,
                performSelector: sel!(rotationIsHalfDone:),
                withObject: std::ptr::null::<AnyObject>(),
                afterDelay: seconds
            ];
        }
    }

    /// Whether the application is shown in this view.
    fn is_shown(&self) -> bool {
        super::view().is_some_and(|view| std::ptr::eq(&*view, self))
    }

    /// UIKit leaves a view that has a Metal layer at one pixel per point,
    /// which would show the app stretched and blurred.
    fn follow_screen_scale(&self) {
        if let Some(screen) = self.screen() {
            let scale = screen.scale();
            if self.contentScaleFactor() != scale {
                self.setContentScaleFactor(scale);
            }
        }
    }

    fn report_insets(&self) {
        if self.ivars().size_held.get() || !self.is_shown() {
            return;
        }
        let insets = self.safeAreaInsets();
        with_shell(|shell| {
            shell.update_environment(|environment| {
                environment.view_padding = incular_config::EdgeInsets {
                    left: insets.left as f32,
                    top: insets.top as f32,
                    right: insets.right as f32,
                    bottom: insets.bottom as f32,
                };
            });
        });
    }

    fn report_size(&self) {
        if self.ivars().size_held.get() || !self.is_shown() {
            return;
        }
        let bounds = self.bounds();
        let scale = self.contentScaleFactor();
        let size = PhysicalSize::new(
            (bounds.size.width * scale).round().max(0.0) as u32,
            (bounds.size.height * scale).round().max(0.0) as u32,
        );
        let pointer = NonNull::from(self);
        with_shell(|shell| {
            if shell.surface_bound {
                shell.engine.surface_changed(size, scale);
            } else if size.width > 0 && size.height > 0 {
                shell.surface_bound = true;
                let target =
                    incular_wgpu::WindowSurfaceTarget::new(Arc::new(UiKitSurface(pointer)));
                shell.engine.surface_created(target, size, scale);
            }
        });
    }
}
