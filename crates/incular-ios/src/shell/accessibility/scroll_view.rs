//! A list as UIKit knows it, after Flutter's `FlutterSemanticsScrollView`:
//! readers offer to scroll a scroll view whose content is larger than its
//! frame. It draws nothing and takes no touches.

use super::{ask, container_of, element, focus_items, ns_rect, perform, view};
use crate::accessibility::ElementAction;
use objc2::{
    DefinedClass, MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject},
};
use objc2_foundation::{
    MainThreadMarker, NSArray, NSAttributedString, NSInteger, NSPoint, NSRect, NSSize, NSString,
};
use objc2_ui_kit::{
    NSObjectUIAccessibility, UIAccessibilityIsVoiceOverRunning, UIAccessibilityScrollDirection,
    UIEvent, UIFocusEnvironment, UIFocusItem, UIResponder, UIScrollView,
    UIScrollViewContentInsetAdjustmentBehavior, UIScrollViewDelegate, UIView,
};
use std::{cell::Cell, ptr::NonNull};

pub(super) struct ScrollIvars {
    id: i32,
    /// The system scrolls the view, and the app follows.
    scrolled_by_system: Cell<bool>,
}

define_class!(
    #[unsafe(super(UIScrollView, UIView, UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IncularSemanticsScrollView"]
    #[ivars = ScrollIvars]
    pub(super) struct SemanticsScrollView;

    impl SemanticsScrollView {
        #[unsafe(method_id(hitTest:withEvent:))]
        fn hit_test(&self, _point: NSPoint, _event: Option<&UIEvent>) -> Option<Retained<UIView>> {
            None
        }

        #[unsafe(method(isAccessibilityElement))]
        fn is_accessibility_element(&self) -> bool {
            let voice_over = UIAccessibilityIsVoiceOverRunning();
            ask(|bridge| bridge.is_scroller_element(self.id(), voice_over))
        }

        #[unsafe(method_id(accessibilityIdentifier))]
        fn identifier(&self) -> Option<Retained<NSString>> {
            ask(|bridge| bridge.identifier(self.id()).map(NSString::from_str))
        }

        #[unsafe(method_id(accessibilityLabel))]
        fn label(&self) -> Option<Retained<NSString>> {
            element(self.id()).and_then(|element| element.accessibilityLabel())
        }

        #[unsafe(method_id(accessibilityAttributedLabel))]
        fn attributed_label(&self) -> Option<Retained<NSAttributedString>> {
            element(self.id()).and_then(|element| element.accessibilityAttributedLabel(self.mtm()))
        }

        #[unsafe(method_id(accessibilityValue))]
        fn value(&self) -> Option<Retained<NSString>> {
            element(self.id()).and_then(|element| element.accessibilityValue())
        }

        #[unsafe(method_id(accessibilityAttributedValue))]
        fn attributed_value(&self) -> Option<Retained<NSAttributedString>> {
            element(self.id()).and_then(|element| element.accessibilityAttributedValue(self.mtm()))
        }

        #[unsafe(method_id(accessibilityHint))]
        fn hint(&self) -> Option<Retained<NSString>> {
            element(self.id()).and_then(|element| element.accessibilityHint())
        }

        #[unsafe(method_id(accessibilityAttributedHint))]
        fn attributed_hint(&self) -> Option<Retained<NSAttributedString>> {
            element(self.id()).and_then(|element| element.accessibilityAttributedHint(self.mtm()))
        }

        #[unsafe(method_id(accessibilityContainer))]
        fn container(&self) -> Option<Retained<AnyObject>> {
            container_of(self.id()).map(Into::into)
        }

        #[unsafe(method(accessibilityElementCount))]
        fn element_count(&self) -> NSInteger {
            ask(|bridge| NSInteger::try_from(bridge.children(self.id()).len()).unwrap_or(0))
        }

        #[unsafe(method(accessibilityActivate))]
        fn activate(&self) -> bool {
            perform(self.id(), ElementAction::Activate)
        }

        #[unsafe(method(accessibilityIncrement))]
        fn increment(&self) {
            perform(self.id(), ElementAction::Increment);
        }

        #[unsafe(method(accessibilityDecrement))]
        fn decrement(&self) {
            perform(self.id(), ElementAction::Decrement);
        }

        #[unsafe(method(accessibilityScroll:))]
        fn scroll(&self, direction: UIAccessibilityScrollDirection) -> bool {
            super::element::scroll_direction(direction)
                .is_some_and(|direction| perform(self.id(), ElementAction::Scroll(direction)))
        }

        #[unsafe(method(accessibilityPerformEscape))]
        fn escape(&self) -> bool {
            perform(self.id(), ElementAction::Escape)
        }

        #[unsafe(method(accessibilityElementDidBecomeFocused))]
        fn became_focused(&self) {
            perform(self.id(), ElementAction::GainFocus);
        }

        #[unsafe(method(accessibilityElementDidLoseFocus))]
        fn lost_focus(&self) {
            perform(self.id(), ElementAction::LoseFocus);
        }

        /// Full Keyboard Access scrolls to what it moves to.
        #[unsafe(method(setContentOffset:))]
        fn set_content_offset(&self, offset: NSPoint) {
            // SAFETY: forwarding to UIScrollView's implementation.
            let _: () = unsafe { msg_send![super(self), setContentOffset: offset] };
            if self.ivars().scrolled_by_system.get() {
                let NSPoint { x, y } = offset;
                perform(self.id(), ElementAction::ScrollTo { x, y });
            }
        }

        #[unsafe(method(visibleSize))]
        fn visible_size(&self) -> NSSize {
            self.frame().size
        }

        #[unsafe(method(canBecomeFocused))]
        fn can_become_focused(&self) -> bool {
            false
        }

        #[unsafe(method_id(parentFocusEnvironment))]
        fn parent_focus(&self) -> Option<Retained<ProtocolObject<dyn UIFocusEnvironment>>> {
            super::element::parent_focus(self.id())
        }

        #[unsafe(method_id(focusItemsInRect:))]
        fn focus_items_in_rect(
            &self,
            _rect: NSRect,
        ) -> Retained<NSArray<ProtocolObject<dyn UIFocusItem>>> {
            focus_items(self.id())
        }
    }

    unsafe impl NSObjectProtocol for SemanticsScrollView {}

    unsafe impl UIScrollViewDelegate for SemanticsScrollView {
        #[unsafe(method(scrollViewWillEndDragging:withVelocity:targetContentOffset:))]
        fn will_end_dragging(
            &self,
            _scroll_view: &UIScrollView,
            _velocity: NSPoint,
            _target: NonNull<NSPoint>,
        ) {
            self.ivars().scrolled_by_system.set(true);
        }

        #[unsafe(method(scrollViewDidEndDecelerating:))]
        fn did_end_decelerating(&self, _scroll_view: &UIScrollView) {
            self.ivars().scrolled_by_system.set(false);
        }
    }
);

impl SemanticsScrollView {
    pub(super) fn new(mtm: MainThreadMarker, id: i32) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(ScrollIvars {
            id,
            scrolled_by_system: Cell::new(false),
        });
        // SAFETY: `initWithFrame:` is UIView's designated initializer.
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
        this.setShowsHorizontalScrollIndicator(false);
        this.setShowsVerticalScrollIndicator(false);
        this.setContentInsetAdjustmentBehavior(UIScrollViewContentInsetAdjustmentBehavior::Never);
        // UIKit reports status bar taps only while one view asks for them.
        this.setScrollsToTop(false);
        // SAFETY: the delegate is a weak reference to the view itself.
        unsafe { this.setDelegate(Some(ProtocolObject::from_ref(&*this))) };
        this
    }

    fn id(&self) -> i32 {
        self.ivars().id
    }

    /// Follows the list's place, extent and offset.
    pub(super) fn update(&self) {
        let Some((view, scroll)) = view().zip(ask(|bridge| bridge.scroll_geometry(self.id())))
        else {
            return;
        };
        if self.superview().is_none_or(|parent| *parent != **view) {
            view.addSubview(self);
        }
        self.setFrame(ns_rect(scroll.frame));
        let [width, height] = scroll.content;
        self.setContentSize(NSSize::new(width, height));
        if !self.ivars().scrolled_by_system.get() {
            let [x, y] = scroll.offset;
            self.setContentOffset_animated(NSPoint::new(x, y), false);
        }
    }
}
