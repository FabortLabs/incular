//! One node as a reader sees it, after Flutter's `SemanticsObject` and its
//! subclasses.

use super::{
    ask, attributed, container_of, focus_item, focus_items, hit_test, ns_rect, perform,
    scroll_view, text_field, view,
};
use crate::accessibility::{ElementAction, ElementKind, ElementTraits, ROOT, ScrollDirection};
use block2::RcBlock;
use objc2::{
    DefinedClass, MainThreadOnly, Message, define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, AnyProtocol, Bool, NSObject, NSObjectProtocol, ProtocolObject, Sel},
};
use objc2_foundation::{MainThreadMarker, NSArray, NSAttributedString, NSPoint, NSRect, NSString};
use objc2_ui_kit::{
    NSObjectUIAccessibility, NSObjectUIAccessibilityAction, NSObjectUIAccessibilityFocus,
    UIAccessibilityConvertFrameToScreenCoordinates, UIAccessibilityCustomAction,
    UIAccessibilityElement, UIAccessibilityScrollDirection, UIAccessibilityTraitAdjustable,
    UIAccessibilityTraitButton, UIAccessibilityTraitHeader, UIAccessibilityTraitImage,
    UIAccessibilityTraitLink, UIAccessibilityTraitNone, UIAccessibilityTraitNotEnabled,
    UIAccessibilityTraitSelected, UIAccessibilityTraitStaticText,
    UIAccessibilityTraitUpdatesFrequently, UIAccessibilityTraits, UICoordinateSpace, UIEvent,
    UIFocusAnimationCoordinator, UIFocusEnvironment, UIFocusItem, UIFocusItemContainer,
    UIFocusUpdateContext, UIResponder, UISwitch, UIView,
};
use std::ptr::NonNull;

define_class!(
    #[unsafe(super(UIAccessibilityElement, UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IncularSemanticsElement"]
    #[ivars = i32]
    pub(super) struct Element;

    impl Element {
        #[unsafe(method(isAccessibilityElement))]
        fn is_accessibility_element(&self) -> bool {
            ask(|bridge| bridge.is_element(self.id()))
        }

        #[unsafe(method_id(accessibilityIdentifier))]
        fn identifier(&self) -> Option<Retained<NSString>> {
            ask(|bridge| bridge.identifier(self.id()).map(NSString::from_str))
        }

        #[unsafe(method_id(accessibilityLanguage))]
        fn language(&self) -> Option<Retained<NSString>> {
            ask(|bridge| bridge.language(self.id()).map(NSString::from_str))
        }

        #[unsafe(method_id(accessibilityLabel))]
        fn label(&self) -> Option<Retained<NSString>> {
            self.attributed_label().map(|label| label.string())
        }

        #[unsafe(method_id(accessibilityAttributedLabel))]
        fn attributed_label_of(&self) -> Option<Retained<NSAttributedString>> {
            self.attributed_label()
        }

        #[unsafe(method_id(accessibilityHint))]
        fn hint(&self) -> Option<Retained<NSString>> {
            self.attributed_hint().map(|hint| hint.string())
        }

        #[unsafe(method_id(accessibilityAttributedHint))]
        fn attributed_hint_of(&self) -> Option<Retained<NSAttributedString>> {
            self.attributed_hint()
        }

        #[unsafe(method_id(accessibilityValue))]
        fn value(&self) -> Option<Retained<NSString>> {
            self.attributed_value().map(|value| value.string())
        }

        #[unsafe(method_id(accessibilityAttributedValue))]
        fn attributed_value_of(&self) -> Option<Retained<NSAttributedString>> {
            self.attributed_value()
        }

        #[unsafe(method(accessibilityTraits))]
        fn traits(&self) -> UIAccessibilityTraits {
            if let Some(native) = self.native_switch() {
                return native.accessibilityTraits(self.mtm());
            }
            match text_field::surrogate(self.id()) {
                Some(text) => text_field::traits(&text, self.mtm()),
                None => uikit_traits(ask(|bridge| bridge.traits(self.id()))),
            }
        }

        #[unsafe(method(accessibilityFrame))]
        fn screen_frame(&self) -> NSRect {
            match ask(|bridge| bridge.frame(self.id())).zip(view()) {
                Some((frame, view)) => {
                    UIAccessibilityConvertFrameToScreenCoordinates(ns_rect(frame), &view)
                }
                // SAFETY: forwarding to UIAccessibilityElement.
                None => unsafe { msg_send![super(self), accessibilityFrame] },
            }
        }

        #[unsafe(method_id(accessibilityContainer))]
        fn container(&self) -> Option<Retained<AnyObject>> {
            container_of(self.id()).map(Into::into)
        }

        /// The place in the tree says what holds the element.
        #[unsafe(method(setAccessibilityContainer:))]
        fn set_container(&self, _container: Option<&AnyObject>) {}

        #[unsafe(method_id(accessibilityCustomActions))]
        fn custom_actions(&self) -> Option<Retained<NSArray<UIAccessibilityCustomAction>>> {
            self.named_actions()
        }

        #[unsafe(method(accessibilityRespondsToUserInteraction))]
        fn responds_to_user(&self) -> bool {
            ask(|bridge| bridge.responds_to_user(self.id()))
        }

        #[unsafe(method(accessibilityActivate))]
        fn activate(&self) -> bool {
            match text_field::surrogate(self.id()) {
                // Declining makes VoiceOver tap the field, which moves the
                // caret there too.
                Some(text) => text.accessibilityActivate(self.mtm()),
                None => perform(self.id(), ElementAction::Activate),
            }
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
            scroll_direction(direction)
                .is_some_and(|direction| perform(self.id(), ElementAction::Scroll(direction)))
        }

        #[unsafe(method(accessibilityPerformEscape))]
        fn escape(&self) -> bool {
            perform(self.id(), ElementAction::Escape)
        }

        /// VoiceOver moved to an element that may be scrolled away.
        #[unsafe(method(accessibilityScrollToVisible))]
        fn scroll_to_visible(&self) -> bool {
            perform(self.id(), ElementAction::ShowOnScreen);
            true
        }

        #[unsafe(method(accessibilityScrollToVisibleWithChild:))]
        fn scroll_to_visible_child(&self, child: Option<&AnyObject>) -> bool {
            child
                .and_then(|child| child.downcast_ref::<Self>())
                .is_some_and(|child| {
                    perform(child.id(), ElementAction::ShowOnScreen);
                    true
                })
        }

        #[unsafe(method(accessibilityElementDidBecomeFocused))]
        fn became_focused(&self) {
            if let Some(text) = text_field::surrogate(self.id()) {
                text.accessibilityElementDidBecomeFocused(self.mtm());
            }
            perform(self.id(), ElementAction::GainFocus);
        }

        #[unsafe(method(accessibilityElementDidLoseFocus))]
        fn lost_focus(&self) {
            if let Some(text) = text_field::surrogate(self.id()) {
                text.accessibilityElementDidLoseFocus(self.mtm());
            }
            perform(self.id(), ElementAction::LoseFocus);
        }

        #[unsafe(method(accessibilityElementIsFocused))]
        fn is_focused(&self) -> bool {
            if text_field::is_field(self.id()) {
                ask(|bridge| bridge.has_input_focus(self.id()))
            } else {
                // SAFETY: forwarding to NSObject's implementation.
                unsafe { msg_send![super(self), accessibilityElementIsFocused] }
            }
        }

        /// VoiceOver takes the smallest or the top left element under a
        /// finger, depending on the system. This finds the topmost one.
        #[unsafe(method_id(_accessibilityHitTest:withEvent:))]
        fn hit_test(&self, point: NSPoint, _event: Option<&UIEvent>) -> Option<Retained<AnyObject>> {
            hit_test(point)
        }

        /// The view that edits the field, which `UITextInput` may name.
        #[unsafe(method_id(textInputView))]
        fn text_input_view(&self) -> Option<Retained<AnyObject>> {
            text_field::surrogate(self.id()).map(Into::into)
        }

        /// A field answers `UITextInput` through the view that has its text.
        #[unsafe(method_id(forwardingTargetForSelector:))]
        fn forwarding_target(&self, selector: Sel) -> Option<Retained<AnyObject>> {
            if text_field::edits(selector) {
                text_field::surrogate(self.id()).map(Into::into)
            } else {
                // SAFETY: forwarding to NSObject's implementation.
                unsafe { msg_send![super(self), forwardingTargetForSelector: selector] }
            }
        }
    }

    unsafe impl NSObjectProtocol for Element {
        #[unsafe(method(respondsToSelector:))]
        fn responds_to_selector(&self, selector: Sel) -> bool {
            // SAFETY: forwarding to NSObject's implementation.
            let responds: bool = unsafe { msg_send![super(self), respondsToSelector: selector] };
            responds
                || (text_field::edits(selector)
                    && text_field::surrogate(self.id())
                        .is_some_and(|text| text.respondsToSelector(selector)))
        }

        #[unsafe(method(conformsToProtocol:))]
        fn conforms_to_protocol(&self, protocol: &AnyProtocol) -> bool {
            // SAFETY: forwarding to NSObject's implementation.
            let conforms: bool = unsafe { msg_send![super(self), conformsToProtocol: protocol] };
            conforms || (text_field::is_input(protocol) && text_field::is_field(self.id()))
        }
    }

    unsafe impl UIFocusEnvironment for Element {
        #[unsafe(method_id(preferredFocusEnvironments))]
        fn preferred_focus(&self) -> Retained<NSArray<ProtocolObject<dyn UIFocusEnvironment>>> {
            NSArray::new()
        }

        #[unsafe(method_id(parentFocusEnvironment))]
        fn parent_focus(&self) -> Option<Retained<ProtocolObject<dyn UIFocusEnvironment>>> {
            parent_focus(self.id())
        }

        #[unsafe(method_id(focusItemContainer))]
        fn focus_item_container(
            &self,
        ) -> Option<Retained<ProtocolObject<dyn UIFocusItemContainer>>> {
            Some(ProtocolObject::from_retained(self.retain()))
        }

        #[unsafe(method(setNeedsFocusUpdate))]
        fn needs_focus_update(&self) {}

        #[unsafe(method(updateFocusIfNeeded))]
        fn update_focus(&self) {}

        #[unsafe(method(shouldUpdateFocusInContext:))]
        fn should_update_focus(&self, _context: &UIFocusUpdateContext) -> bool {
            true
        }

        #[unsafe(method(didUpdateFocusInContext:withAnimationCoordinator:))]
        fn did_update_focus(
            &self,
            _context: &UIFocusUpdateContext,
            _coordinator: &UIFocusAnimationCoordinator,
        ) {
        }
    }

    unsafe impl UIFocusItem for Element {
        #[unsafe(method(canBecomeFocused))]
        fn can_become_focused(&self) -> bool {
            ask(|bridge| bridge.takes_key_focus(self.id()))
        }

        /// In the coordinates of the nearest list, or else of the view.
        #[unsafe(method(frame))]
        fn focus_frame(&self) -> NSRect {
            let (frame, scroller) = ask(|bridge| {
                let frame = bridge.frame(self.id());
                (frame, bridge.scroller_around(self.id()))
            });
            let mut frame = frame.map_or(NSRect::ZERO, ns_rect);
            if let Some(scroller) = scroller.and_then(scroll_view) {
                let viewport = scroller.frame().origin;
                let scrolled = scroller.contentOffset();
                frame.origin.x += scrolled.x - viewport.x;
                frame.origin.y += scrolled.y - viewport.y;
            }
            frame
        }
    }

    unsafe impl UIFocusItemContainer for Element {
        #[unsafe(method_id(coordinateSpace))]
        fn coordinate_space(&self) -> Retained<ProtocolObject<dyn UICoordinateSpace>> {
            let scroller = ask(|bridge| bridge.scroller_around(self.id())).and_then(scroll_view);
            let space: Retained<UIView> = match (scroller, view()) {
                (Some(scroller), _) => Retained::into_super(Retained::into_super(scroller)),
                (None, Some(view)) => Retained::into_super(view),
                (None, None) => UIView::new(self.mtm()),
            };
            ProtocolObject::from_retained(space)
        }

        #[unsafe(method_id(focusItemsInRect:))]
        fn focus_items_in_rect(
            &self,
            _rect: NSRect,
        ) -> Retained<NSArray<ProtocolObject<dyn UIFocusItem>>> {
            focus_items(self.id())
        }
    }
);

impl Element {
    pub(super) fn new(mtm: MainThreadMarker, id: i32, view: &AnyObject) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(id);
        // SAFETY: the designated initializer, which throws without a
        // container. UIKit asks for the real one when it needs it.
        unsafe { msg_send![super(this), initWithAccessibilityContainer: view] }
    }

    fn id(&self) -> i32 {
        *self.ivars()
    }

    fn attributed_label(&self) -> Option<Retained<NSAttributedString>> {
        ask(|bridge| bridge.label(self.id()).map(attributed))
    }

    fn attributed_hint(&self) -> Option<Retained<NSAttributedString>> {
        ask(|bridge| bridge.hint(self.id()).map(attributed))
    }

    fn attributed_value(&self) -> Option<Retained<NSAttributedString>> {
        if let Some(native) = self.native_switch() {
            let value = native.accessibilityValue(self.mtm())?;
            return Some(NSAttributedString::from_nsstring(&value));
        }
        ask(|bridge| bridge.value(self.id()).map(attributed))
    }

    /// A switch in the state of the node, which knows how UIKit words it.
    fn native_switch(&self) -> Option<Retained<UISwitch>> {
        thread_local! {
            static SWITCH: std::cell::OnceCell<Retained<UISwitch>> =
                const { std::cell::OnceCell::new() };
        }
        let (on, enabled) = ask(|bridge| {
            (bridge.kind(self.id()) == Some(ElementKind::Switch))
                .then(|| bridge.switch(self.id()))
                .flatten()
        })?;
        let native = SWITCH.with(|native| native.get_or_init(|| UISwitch::new(self.mtm())).clone());
        native.setOn(on);
        native.setEnabled(enabled);
        Some(native)
    }

    fn named_actions(&self) -> Option<Retained<NSArray<UIAccessibilityCustomAction>>> {
        let id = self.id();
        let actions: Vec<_> = ask(|bridge| bridge.custom_actions(id))
            .into_iter()
            .map(|(action, name)| {
                let run = RcBlock::new(move |_: NonNull<UIAccessibilityCustomAction>| {
                    Bool::new(perform(id, ElementAction::Custom(action)))
                });
                // SAFETY: UIKit copies the block, which owns what it uses.
                unsafe {
                    UIAccessibilityCustomAction::initWithName_actionHandler(
                        self.mtm().alloc(),
                        &NSString::from_str(&name),
                        RcBlock::as_ptr(&run),
                    )
                }
            })
            .collect();
        (!actions.is_empty()).then(|| NSArray::from_retained_slice(&actions))
    }
}

/// The element around `id` for Full Keyboard Access, or the view.
pub(super) fn parent_focus(id: i32) -> Option<Retained<ProtocolObject<dyn UIFocusEnvironment>>> {
    let parent = ask(|bridge| bridge.parent(id))?;
    if parent != ROOT
        && let Some(parent) = focus_item(parent)
    {
        let parent: &ProtocolObject<dyn UIFocusEnvironment> = ProtocolObject::from_ref(&*parent);
        return Some(parent.retain());
    }
    let view: Retained<UIView> = Retained::into_super(view()?);
    Some(ProtocolObject::from_retained(view))
}

pub(super) fn scroll_direction(
    direction: UIAccessibilityScrollDirection,
) -> Option<ScrollDirection> {
    Some(match direction {
        UIAccessibilityScrollDirection::Right => ScrollDirection::Right,
        UIAccessibilityScrollDirection::Left => ScrollDirection::Left,
        UIAccessibilityScrollDirection::Up => ScrollDirection::Up,
        UIAccessibilityScrollDirection::Down => ScrollDirection::Down,
        UIAccessibilityScrollDirection::Next => ScrollDirection::Next,
        UIAccessibilityScrollDirection::Previous => ScrollDirection::Previous,
        _ => return None,
    })
}

fn uikit_traits(traits: ElementTraits) -> UIAccessibilityTraits {
    // SAFETY: constants UIKit defines.
    unsafe {
        [
            (ElementTraits::BUTTON, UIAccessibilityTraitButton),
            (ElementTraits::LINK, UIAccessibilityTraitLink),
            (ElementTraits::IMAGE, UIAccessibilityTraitImage),
            (ElementTraits::SELECTED, UIAccessibilityTraitSelected),
            (ElementTraits::STATIC_TEXT, UIAccessibilityTraitStaticText),
            (ElementTraits::NOT_ENABLED, UIAccessibilityTraitNotEnabled),
            (
                ElementTraits::UPDATES_FREQUENTLY,
                UIAccessibilityTraitUpdatesFrequently,
            ),
            (ElementTraits::ADJUSTABLE, UIAccessibilityTraitAdjustable),
            (ElementTraits::HEADER, UIAccessibilityTraitHeader),
        ]
        .into_iter()
        .filter(|(ours, _)| traits.contains(*ours))
        .fold(UIAccessibilityTraitNone, |all, (_, uikit)| all | uikit)
    }
}
