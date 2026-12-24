//! The native views of `UiKitView` widgets, after Flutter's
//! `FlutterPlatformViews`.
//!
//! A touch on such a view reaches the engine at once, while a recognizer
//! that never decides keeps it from the view's own recognizers. The gesture
//! arena then lets that recognizer fail, so the view gets the touch, or end,
//! so it does not.

mod recognizers;

use super::{accessibility, defer, push_effect, view, with_shell};
use crate::native_views::GesturePolicy;
use incular_config::TextDirection;
use incular_core::Rect;
use incular_host::{
    NativeViewFactories, NativeViewHost, NativeViewRequest, NativeViewSlot, NativeViews,
};
use incular_platform::{
    PlatformEvent, PlatformOperationError, PlatformOperationErrorKind, PlatformViewCommand,
    PlatformViewHostEvent, PlatformViewId,
};
use objc2::{
    ClassType, DefinedClass, MainThreadOnly, define_class, msg_send,
    rc::{Allocated, Retained},
    runtime::{AnyClass, AnyObject, NSObject, NSObjectProtocol},
    sel,
};
use objc2_foundation::{
    MainThreadMarker, NSObjectNSDelayedPerforming, NSPoint, NSRect, NSSet, NSSize, NSString,
};
use objc2_ui_kit::{
    UIEvent, UIGestureRecognizer, UIGestureRecognizerState, UIResponder,
    UISemanticContentAttribute, UITouch, UIView, UIViewAutoresizing,
};
use recognizers::{DelayingRecognizer, ForwardingRecognizer};
use std::{
    cell::{Cell, RefCell},
    ffi::CString,
};

/// What a factory made, and who gets a gesture both could use.
type Made = (Retained<UIView>, GesturePolicy);

thread_local! {
    static VIEWS: NativeViewHost<UiKitViews> = NativeViewHost::new(UiKitViews::default());
    static FOCUSED: Cell<Option<PlatformViewId>> = const { Cell::new(None) };
}

pub(crate) fn register(
    view_type: String,
    policy: GesturePolicy,
    factory: impl Fn(NativeViewRequest<'_>) -> Retained<UIView> + 'static,
) {
    VIEWS.with(|views| {
        views
            .toolkit()
            .factories
            .register(view_type, move |request| (factory(request), policy));
    });
}

pub(super) fn apply(command: &PlatformViewCommand) {
    if let Some(event) = VIEWS.with(|views| views.apply(command)) {
        report(event);
    }
}

fn report(event: PlatformViewHostEvent) {
    with_shell(|shell| {
        shell
            .engine
            .platform_event(PlatformEvent::PlatformView(event));
    });
}

/// Looks for a native view that took the focus, once UIKit is done moving it.
pub(super) fn focus_may_have_moved() {
    push_effect(super::Effect::NativeFocus);
    let _ = defer(|_| ());
}

pub(super) fn report_focus() {
    let focused = VIEWS.with(|views| views.find(|view| has_first_responder(&view.view)));
    if FOCUSED.replace(focused) != focused
        && let Some(id) = focused
    {
        report(PlatformViewHostEvent::Focused(id));
    }
}

fn has_first_responder(view: &UIView) -> bool {
    view.isFirstResponder()
        || view
            .subviews()
            .iter()
            .any(|view| has_first_responder(&view))
}

/// The view for a reader, as the semantic node `node`.
pub(super) fn accessible(id: u64, node: i32) -> Option<Retained<UIView>> {
    let view = VIEWS.with(|views| views.view(PlatformViewId(id)))?.view;
    view.ivars().node.set(Some(node));
    Some(Retained::into_super(view))
}

#[derive(Default)]
struct UiKitViews {
    factories: NativeViewFactories<Made>,
}

/// A view and the frame that clips it.
#[derive(Clone)]
struct Shown {
    clip: Retained<UIView>,
    view: Retained<InterceptingView>,
}

impl NativeViews for UiKitViews {
    type View = Shown;

    fn create(&self, request: NativeViewRequest<'_>) -> Result<Shown, PlatformOperationError> {
        let unavailable = || {
            PlatformOperationError::with_context(
                PlatformOperationErrorKind::Unavailable,
                "there is no scene to show the view in",
            )
        };
        let mtm = MainThreadMarker::new().ok_or_else(unavailable)?;
        let parent = view().ok_or_else(unavailable)?;
        let (embedded, policy) = self.factories.create(request).or_else(|error| {
            let named = view_of_class(request.view_type, mtm);
            named
                .map(|view| (view, GesturePolicy::default()))
                .ok_or(error)
        })?;
        let shown = Shown {
            clip: UIView::new(mtm),
            view: InterceptingView::new(mtm, embedded, policy),
        };
        shown.clip.setClipsToBounds(true);
        shown.clip.setHidden(true);
        shown.clip.addSubview(&shown.view);
        self.set_direction(&shown, request.direction);
        parent.addSubview(&shown.clip);
        Ok(shown)
    }

    fn place(&self, view: &Shown, slot: Option<NativeViewSlot>) {
        view.clip.setHidden(slot.is_none());
        let Some(slot) = slot else { return };
        for (view, rect) in [(&*view.clip, slot.clip), (&**view.view, slot.view)] {
            let frame = ns_rect(rect);
            if view.frame() != frame {
                view.setFrame(frame);
            }
        }
    }

    fn set_direction(&self, view: &Shown, direction: TextDirection) {
        view.view
            .ivars()
            .embedded
            .setSemanticContentAttribute(match direction {
                TextDirection::Ltr => UISemanticContentAttribute::ForceLeftToRight,
                TextDirection::Rtl => UISemanticContentAttribute::ForceRightToLeft,
            });
    }

    fn accept_gesture(&self, view: &Shown) {
        view.view.release_gesture();
    }

    fn reject_gesture(&self, view: &Shown) {
        view.view.block_gesture();
    }

    fn clear_focus(&self, view: &Shown) {
        view.view.endEditing(true);
    }

    fn remove(&self, view: Shown) {
        view.clip.removeFromSuperview();
        FOCUSED.set(None);
    }
}

fn ns_rect(rect: Rect) -> NSRect {
    NSRect::new(
        NSPoint::new(f64::from(rect.origin.x), f64::from(rect.origin.y)),
        NSSize::new(f64::from(rect.size.width), f64::from(rect.size.height)),
    )
}

/// A new view of the UIKit class called `name`, for a type without a factory.
fn view_of_class(name: &str, mtm: MainThreadMarker) -> Option<Retained<UIView>> {
    let class = AnyClass::get(&CString::new(name).ok()?)?;
    let mut ancestor = Some(class);
    while ancestor.is_some_and(|class| class != UIView::class()) {
        ancestor = ancestor.and_then(AnyClass::superclass);
    }
    ancestor?;
    let _ = mtm;
    // SAFETY: the class is a kind of UIView, this is the main thread, and
    // `initWithFrame:` is the designated initializer of every such class.
    unsafe {
        let view: Allocated<UIView> = msg_send![class, alloc];
        msg_send![view, initWithFrame: NSRect::ZERO]
    }
}

struct InterceptingIvars {
    embedded: Retained<UIView>,
    policy: GesturePolicy,
    delaying: RefCell<Option<Retained<DelayingRecognizer>>>,
    forwarding: RefCell<Option<Retained<ForwardingRecognizer>>>,
    /// What a reader knows the view by.
    node: Cell<Option<i32>>,
}

define_class!(
    /// Holds a native view and decides whether it gets a touch.
    #[unsafe(super(UIView, UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IncularInterceptingView"]
    #[ivars = InterceptingIvars]
    struct InterceptingView;

    impl InterceptingView {
        /// A touch on something Incular shows over the view is not the view's.
        #[unsafe(method_id(hitTest:withEvent:))]
        fn hit_test(&self, point: NSPoint, event: Option<&UIEvent>) -> Option<Retained<UIView>> {
            if self.is_touched_at(point) {
                // SAFETY: forwarding to UIView's implementation.
                unsafe { msg_send![super(self), hitTest: point, withEvent: event] }
            } else {
                Some(Retained::into_super(objc2::Message::retain(self)))
            }
        }

        // The recognizers already forward the touches, so they end here
        // instead of reaching the view behind.
        #[unsafe(method(touchesBegan:withEvent:))]
        fn touches_began(&self, _touches: &NSSet<UITouch>, _event: Option<&UIEvent>) {}

        #[unsafe(method(touchesMoved:withEvent:))]
        fn touches_moved(&self, _touches: &NSSet<UITouch>, _event: Option<&UIEvent>) {}

        #[unsafe(method(touchesEnded:withEvent:))]
        fn touches_ended(&self, _touches: &NSSet<UITouch>, _event: Option<&UIEvent>) {}

        #[unsafe(method(touchesCancelled:withEvent:))]
        fn touches_cancelled(&self, _touches: &NSSet<UITouch>, _event: Option<&UIEvent>) {}

        #[unsafe(method_id(accessibilityContainer))]
        fn accessibility_container(&self) -> Option<Retained<AnyObject>> {
            self.ivars().node.get().and_then(accessibility::holder_of)
        }

        #[unsafe(method(renewForwardingRecognizer))]
        fn renew_forwarding_recognizer(&self) {
            self.renew_forwarding();
        }
    }

    unsafe impl NSObjectProtocol for InterceptingView {}
);

impl InterceptingView {
    fn new(
        mtm: MainThreadMarker,
        embedded: Retained<UIView>,
        policy: GesturePolicy,
    ) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(InterceptingIvars {
            embedded,
            policy,
            delaying: RefCell::default(),
            forwarding: RefCell::default(),
            node: Cell::new(None),
        });
        let frame = NSRect::ZERO;
        // SAFETY: `initWithFrame:` is UIView's designated initializer.
        let view: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: frame] };
        view.setMultipleTouchEnabled(true);
        let embedded = &view.ivars().embedded;
        embedded.setFrame(view.bounds());
        embedded.setAutoresizingMask(
            UIViewAutoresizing::FlexibleWidth | UIViewAutoresizing::FlexibleHeight,
        );
        view.addSubview(embedded);
        let forwarding = ForwardingRecognizer::new(mtm);
        if policy != GesturePolicy::Share {
            let delaying = DelayingRecognizer::new(mtm, &forwarding);
            view.addGestureRecognizer(&delaying);
            *view.ivars().delaying.borrow_mut() = Some(delaying);
        }
        view.addGestureRecognizer(&forwarding);
        *view.ivars().forwarding.borrow_mut() = Some(forwarding);
        view
    }

    /// Whether a touch at a point of this view is meant for it. While the
    /// engine is busy nobody can tell, and the arena still decides later.
    fn is_touched_at(&self, point: NSPoint) -> bool {
        view().is_none_or(|view| {
            let point = self.convertPoint_toView(point, Some(&view));
            let scale = view.contentScaleFactor();
            super::SHELL.with(|shell| {
                shell.try_borrow().map_or(true, |shell| {
                    shell.as_ref().is_none_or(|shell| {
                        shell
                            .engine
                            .platform_view_at(point.x * scale, point.y * scale)
                    })
                })
            })
        })
    }

    fn delaying(&self) -> Option<Retained<DelayingRecognizer>> {
        self.ivars().delaying.borrow().clone()
    }

    fn release_gesture(&self) {
        if let Some(delaying) = self.delaying() {
            delaying.setState(UIGestureRecognizerState::Failed);
        }
    }

    fn block_gesture(&self) {
        let Some(delaying) = self.delaying() else {
            return;
        };
        match self.ivars().policy {
            GesturePolicy::Share => {}
            GesturePolicy::Eager => {
                delaying.setState(UIGestureRecognizerState::Ended);
                self.repair_web_view(&delaying);
            }
            GesturePolicy::WaitUntilTouchesEnded => delaying.end_with_touches(),
        }
    }

    /// After a blocked gesture WebKit remembers the old state of the
    /// recognizer that blocked it, and its links stop working. iOS 26.4 fixed
    /// that.
    fn repair_web_view(&self, delaying: &DelayingRecognizer) {
        if !objc2::available!(ios = 18.2) || objc2::available!(ios = 26.4) {
            return;
        }
        let Some(web_view) = AnyClass::get(c"WKWebView") else {
            return;
        };
        let embedded = &self.ivars().embedded;
        if objc2::available!(ios = 26.0) {
            reset_web_views(embedded, web_view, false);
        } else if contains(embedded, web_view) {
            self.removeGestureRecognizer(delaying);
            self.addGestureRecognizer(delaying);
        }
    }

    /// Replaces the forwarding recognizer when it did not reset itself after
    /// a gesture, which happens with a pencil before iOS 26 and would keep it
    /// from later touches.
    fn renew_forwarding(&self) {
        let Some(old) = self.ivars().forwarding.borrow().clone() else {
            return;
        };
        if old.state() == UIGestureRecognizerState::Possible {
            return;
        }
        let new = ForwardingRecognizer::new(self.mtm());
        if let Some(delaying) = self.delaying() {
            delaying.set_forwarding(&new);
        }
        self.removeGestureRecognizer(&old);
        self.addGestureRecognizer(&new);
        *self.ivars().forwarding.borrow_mut() = Some(new);
    }
}

/// A recognizer of `view` finished; see [`InterceptingView::renew_forwarding`].
fn renew_after_gesture(view: Option<Retained<UIView>>) {
    if objc2::available!(ios = 26.0) {
        return;
    }
    let intercepting = view.and_then(|view| view.downcast::<InterceptingView>().ok());
    if let Some(view) = intercepting {
        // SAFETY: the view implements the selector, which ignores its
        // argument.
        unsafe {
            view.performSelector_withObject_afterDelay(sel!(renewForwardingRecognizer), None, 0.0);
        }
    }
}

fn contains(view: &UIView, class: &AnyClass) -> bool {
    view.isKindOfClass(class) || view.subviews().iter().any(|view| contains(&view, class))
}

/// Turns the touch recognizers inside web views off and on again.
fn reset_web_views(view: &UIView, web_view: &AnyClass, inside: bool) {
    let inside = inside || view.isKindOfClass(web_view);
    if inside && let Some(recognizers) = view.gestureRecognizers() {
        for recognizer in recognizers
            .iter()
            .filter(|recognizer| is_web_touch(recognizer))
        {
            recognizer.setEnabled(false);
            recognizer.setEnabled(true);
        }
    }
    for view in view.subviews() {
        reset_web_views(&view, web_view, inside);
    }
}

fn is_web_touch(recognizer: &UIGestureRecognizer) -> bool {
    recognizer.isEnabled()
        && NSString::from_class(recognizer.class())
            .to_string()
            .ends_with("TouchEventsGestureRecognizer")
}
