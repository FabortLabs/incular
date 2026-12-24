//! The two recognizers of a native view, after Flutter's
//! `FlutterDelayingGestureRecognizer` and `ForwardingGestureRecognizer`.

use super::{super::view, renew_after_gesture};
use objc2::{
    DefinedClass, MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{NSObject, NSObjectProtocol, ProtocolObject},
};
use objc2_foundation::{MainThreadMarker, NSSet};
use objc2_ui_kit::{
    UIEvent, UIGestureRecognizer, UIGestureRecognizerDelegate, UIGestureRecognizerState, UITouch,
};
use std::cell::{Cell, RefCell};

#[derive(Default)]
pub(super) struct DelayingIvars {
    forwarding: RefCell<Option<Retained<ForwardingRecognizer>>>,
    ends_with_touches: Cell<bool>,
    /// The fingers left before anybody decided.
    touches_ended: Cell<bool>,
}

define_class!(
    /// Makes the view's own recognizers wait for it.
    #[unsafe(super(UIGestureRecognizer, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IncularDelayingRecognizer"]
    #[ivars = DelayingIvars]
    pub(super) struct DelayingRecognizer;

    impl DelayingRecognizer {
        #[unsafe(method(touchesBegan:withEvent:))]
        fn touches_began(&self, touches: &NSSet<UITouch>, event: Option<&UIEvent>) {
            self.ivars().touches_ended.set(false);
            // SAFETY: forwarding to UIGestureRecognizer's implementation.
            let _: () = unsafe { msg_send![super(self), touchesBegan: touches, withEvent: event] };
        }

        #[unsafe(method(touchesEnded:withEvent:))]
        fn touches_ended(&self, touches: &NSSet<UITouch>, event: Option<&UIEvent>) {
            if self.ivars().ends_with_touches.take() {
                self.setState(UIGestureRecognizerState::Ended);
            } else {
                self.ivars().touches_ended.set(true);
            }
            // SAFETY: forwarding to UIGestureRecognizer's implementation.
            let _: () = unsafe { msg_send![super(self), touchesEnded: touches, withEvent: event] };
        }

        #[unsafe(method(touchesCancelled:withEvent:))]
        fn touches_cancelled(&self, _touches: &NSSet<UITouch>, _event: Option<&UIEvent>) {
            self.setState(UIGestureRecognizerState::Failed);
        }
    }

    unsafe impl NSObjectProtocol for DelayingRecognizer {}

    unsafe impl UIGestureRecognizerDelegate for DelayingRecognizer {
        /// Every other recognizer waits, except the one that forwards.
        #[unsafe(method(gestureRecognizer:shouldBeRequiredToFailByGestureRecognizer:))]
        fn holds_back(&self, _this: &UIGestureRecognizer, other: &UIGestureRecognizer) -> bool {
            !self.is_same(other)
                && !self
                    .ivars()
                    .forwarding
                    .borrow()
                    .as_ref()
                    .is_some_and(|forwarding| std::ptr::addr_eq(&**forwarding, other))
        }

        #[unsafe(method(gestureRecognizer:shouldRequireFailureOfGestureRecognizer:))]
        fn waits_for(&self, _this: &UIGestureRecognizer, other: &UIGestureRecognizer) -> bool {
            self.is_same(other)
        }
    }
);

impl DelayingRecognizer {
    pub(super) fn new(mtm: MainThreadMarker, forwarding: &ForwardingRecognizer) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(DelayingIvars::default());
        // SAFETY: NSObject's initializer, which UIGestureRecognizer supports.
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        this.setDelaysTouchesBegan(true);
        this.setDelaysTouchesEnded(true);
        this.setDelegate(Some(ProtocolObject::from_ref(&*this)));
        this.set_forwarding(forwarding);
        this
    }

    pub(super) fn set_forwarding(&self, forwarding: &ForwardingRecognizer) {
        *self.ivars().forwarding.borrow_mut() = Some(objc2::Message::retain(forwarding));
    }

    /// Blocks the gesture when the fingers leave, or now when they did.
    pub(super) fn end_with_touches(&self) {
        if self.ivars().touches_ended.get() {
            self.setState(UIGestureRecognizerState::Ended);
        } else {
            self.ivars().ends_with_touches.set(true);
        }
    }

    fn is_same(&self, other: &UIGestureRecognizer) -> bool {
        std::ptr::addr_eq(self, other)
    }
}

define_class!(
    /// Gives every touch to the engine, whoever wins it.
    #[unsafe(super(UIGestureRecognizer, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IncularForwardingRecognizer"]
    #[ivars = Cell<usize>]
    pub(super) struct ForwardingRecognizer;

    impl ForwardingRecognizer {
        #[unsafe(method(touchesBegan:withEvent:))]
        fn touches_began(&self, touches: &NSSet<UITouch>, event: Option<&UIEvent>) {
            self.forward(touches, event, false);
            self.ivars().set(self.ivars().get() + touches.len());
        }

        #[unsafe(method(touchesMoved:withEvent:))]
        fn touches_moved(&self, touches: &NSSet<UITouch>, event: Option<&UIEvent>) {
            self.forward(touches, event, false);
        }

        #[unsafe(method(touchesEnded:withEvent:))]
        fn touches_ended(&self, touches: &NSSet<UITouch>, event: Option<&UIEvent>) {
            self.forward(touches, event, false);
            self.finish(touches.len());
        }

        /// The touches of a view that is removed say that they rest.
        #[unsafe(method(touchesCancelled:withEvent:))]
        fn touches_cancelled(&self, touches: &NSSet<UITouch>, event: Option<&UIEvent>) {
            self.forward(touches, event, true);
            self.finish(touches.len());
        }
    }

    unsafe impl NSObjectProtocol for ForwardingRecognizer {}

    unsafe impl UIGestureRecognizerDelegate for ForwardingRecognizer {
        #[unsafe(method(gestureRecognizer:shouldRecognizeSimultaneouslyWithGestureRecognizer:))]
        fn recognizes_together(
            &self,
            _this: &UIGestureRecognizer,
            _other: &UIGestureRecognizer,
        ) -> bool {
            true
        }
    }
);

impl ForwardingRecognizer {
    pub(super) fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(Cell::new(0));
        // SAFETY: NSObject's initializer, which UIGestureRecognizer supports.
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        this.setDelegate(Some(ProtocolObject::from_ref(&*this)));
        this
    }

    fn forward(&self, touches: &NSSet<UITouch>, event: Option<&UIEvent>, cancelled: bool) {
        if let Some(view) = view() {
            view.forward_touches(touches, event, cancelled);
        }
    }

    /// The gesture is over once every finger that touched has left.
    fn finish(&self, touches: usize) {
        let left = self.ivars().get().saturating_sub(touches);
        self.ivars().set(left);
        if left == 0 {
            self.setState(UIGestureRecognizerState::Failed);
            renew_after_gesture(self.view());
        }
    }
}
