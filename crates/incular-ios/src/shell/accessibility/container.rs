//! Holds an element and the ones inside it, after Flutter's
//! `SemanticsObjectContainer`: UIKit does not look inside an element.

use super::{ask, container, hit_test, native, perform, view};
use crate::accessibility::{ContainerItem, ElementAction, ROOT};
use objc2::{
    DefinedClass, MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, NSObject, NSObjectProtocol},
};
use objc2_foundation::{MainThreadMarker, NSInteger, NSNotFound, NSPoint, NSRect};
use objc2_ui_kit::{UIAccessibilityElement, UIAccessibilityScrollDirection, UIEvent, UIResponder};

define_class!(
    #[unsafe(super(UIAccessibilityElement, UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IncularSemanticsContainer"]
    #[ivars = i32]
    pub(super) struct Container;

    impl Container {
        #[unsafe(method(isAccessibilityElement))]
        fn is_accessibility_element(&self) -> bool {
            false
        }

        #[unsafe(method(accessibilityElementCount))]
        fn element_count(&self) -> NSInteger {
            NSInteger::try_from(self.items().len()).unwrap_or(0)
        }

        #[unsafe(method_id(accessibilityElementAtIndex:))]
        fn element_at_index(&self, index: NSInteger) -> Option<Retained<AnyObject>> {
            usize::try_from(index)
                .ok()
                .and_then(|index| self.items().get(index).copied())
                .and_then(object_of)
        }

        #[unsafe(method(indexOfAccessibilityElement:))]
        fn index_of_element(&self, element: &AnyObject) -> NSInteger {
            self.items()
                .into_iter()
                .position(|item| {
                    object_of(item).is_some_and(|object| std::ptr::eq(&*object, element))
                })
                .and_then(|index| NSInteger::try_from(index).ok())
                .unwrap_or(NSNotFound)
        }

        /// Voice Control hides the names of elements that lie outside their
        /// container, which overlays do, so this one covers the screen.
        #[unsafe(method(accessibilityFrame))]
        fn frame(&self) -> NSRect {
            view()
                .and_then(|view| view.screen_bounds())
                .unwrap_or(NSRect::ZERO)
        }

        #[unsafe(method_id(accessibilityContainer))]
        fn container(&self) -> Option<Retained<AnyObject>> {
            let id = *self.ivars();
            if id == ROOT {
                view().map(Into::into)
            } else {
                ask(|bridge| bridge.parent(id))
                    .and_then(container)
                    .map(Into::into)
            }
        }

        /// The place in the tree says what holds the container.
        #[unsafe(method(setAccessibilityContainer:))]
        fn set_container(&self, _container: Option<&AnyObject>) {}

        #[unsafe(method(accessibilityScroll:))]
        fn scroll(&self, direction: UIAccessibilityScrollDirection) -> bool {
            super::element::scroll_direction(direction)
                .is_some_and(|direction| perform(*self.ivars(), ElementAction::Scroll(direction)))
        }

        #[unsafe(method_id(_accessibilityHitTest:withEvent:))]
        fn hit_test(&self, point: NSPoint, _event: Option<&UIEvent>) -> Option<Retained<AnyObject>> {
            hit_test(point)
        }
    }

    unsafe impl NSObjectProtocol for Container {}
);

impl Container {
    pub(super) fn new(mtm: MainThreadMarker, id: i32, view: &AnyObject) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(id);
        // SAFETY: the designated initializer, which throws without a
        // container. UIKit asks for the real one when it needs it.
        unsafe { msg_send![super(this), initWithAccessibilityContainer: view] }
    }

    fn items(&self) -> Vec<ContainerItem> {
        ask(|bridge| bridge.items(*self.ivars()))
    }
}

fn object_of(item: ContainerItem) -> Option<Retained<AnyObject>> {
    match item {
        ContainerItem::Element(id) => native(id),
        ContainerItem::Container(id) => container(id).map(Into::into),
    }
}
