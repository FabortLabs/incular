//! Writing with Apple Pencil (Scribble) in fields that have no focus yet,
//! after `FlutterTextInputPlugin`'s `UIIndirectScribbleInteraction`. The
//! field with the focus is its [`InputView`](super::InputView)'s own.

use super::{super::run_engine, active_view, ns_rect};
use block2::DynBlock;
use incular_core::{Offset, Rect, Size, time::Instant};
use incular_platform::HandwritingEvent;
use objc2::{
    DefinedClass, MainThreadOnly, define_class, msg_send,
    rc::{Allocated, Retained},
    runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject},
};
use objc2_foundation::{MainThreadMarker, NSArray, NSPoint, NSRect, NSString};
use objc2_ui_kit::{
    NSWritingDirection, UIIndirectScribbleInteraction, UIIndirectScribbleInteractionDelegate,
    UIResponder, UITextPlaceholder, UITextSelectionRect, UIView,
};
use std::{cell::RefCell, collections::HashMap, ptr::NonNull};

pub(crate) struct SelectionIvars {
    rect: NSRect,
    is_first: bool,
}

define_class!(
    /// Where a selected character is.
    #[unsafe(super(UITextSelectionRect, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IncularTextSelectionRect"]
    #[ivars = SelectionIvars]
    pub(crate) struct SelectionRect;

    impl SelectionRect {
        #[unsafe(method(rect))]
        fn rect(&self) -> NSRect {
            self.ivars().rect
        }

        #[unsafe(method(writingDirection))]
        fn writing_direction(&self) -> NSWritingDirection {
            NSWritingDirection::Natural
        }

        #[unsafe(method(containsStart))]
        fn contains_start(&self) -> bool {
            self.ivars().is_first
        }

        #[unsafe(method(containsEnd))]
        fn contains_end(&self) -> bool {
            false
        }

        #[unsafe(method(isVertical))]
        fn is_vertical(&self) -> bool {
            false
        }
    }

    unsafe impl NSObjectProtocol for SelectionRect {}
);

impl SelectionRect {
    pub(super) fn uikit(
        mtm: MainThreadMarker,
        rect: Rect,
        is_first: bool,
    ) -> Retained<UITextSelectionRect> {
        let this = mtm.alloc::<Self>().set_ivars(SelectionIvars {
            rect: ns_rect(rect),
            is_first,
        });
        // SAFETY: `init` is NSObject's designated initializer.
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        Retained::into_super(this)
    }
}

define_class!(
    /// Room for a line to write. PencilKit asks for ever more of it unless it
    /// has no rects.
    #[unsafe(super(UITextPlaceholder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IncularTextPlaceholder"]
    pub(crate) struct Placeholder;

    impl Placeholder {
        #[unsafe(method_id(rects))]
        fn rects(&self) -> Retained<NSArray<UITextSelectionRect>> {
            NSArray::new()
        }
    }

    unsafe impl NSObjectProtocol for Placeholder {}
);

impl Placeholder {
    pub(super) fn uikit(mtm: MainThreadMarker) -> Retained<UITextPlaceholder> {
        let this: Allocated<Self> = mtm.alloc();
        // SAFETY: `init` is NSObject's designated initializer.
        let this: Retained<Self> = unsafe { msg_send![super(this.set_ivars(())), init] };
        Retained::into_super(this)
    }
}

/// How far the pencil is with giving the focus to a field.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum PencilFocus {
    #[default]
    None,
    Pending,
    Given,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IncularScribbleDelegate"]
    #[ivars = RefCell<HashMap<String, NSRect>>]
    pub(super) struct ScribbleDelegate;

    unsafe impl NSObjectProtocol for ScribbleDelegate {}

    unsafe impl UIIndirectScribbleInteractionDelegate for ScribbleDelegate {
        #[unsafe(method(indirectScribbleInteraction:requestElementsInRect:completion:))]
        fn request_elements(
            &self,
            _interaction: &UIIndirectScribbleInteraction,
            area: NSRect,
            completion: &DynBlock<dyn Fn(NonNull<NSArray<AnyObject>>)>,
        ) {
            let area = Rect::from_origin_size(
                offset(area.origin),
                Size::new(area.size.width as f32, area.size.height as f32),
            );
            let fields = run_engine(|shell| shell.engine.handwriting_targets(area));
            let mut known = self.ivars().borrow_mut();
            let ids: Vec<Retained<AnyObject>> = fields
                .unwrap_or_default()
                .into_iter()
                .map(|(id, bounds)| {
                    let name = NSString::from_str(&id);
                    known.insert(id, ns_rect(bounds));
                    name.into()
                })
                .collect();
            drop(known);
            let ids = NSArray::from_retained_slice(&ids);
            completion.call((NonNull::from(&*ids),));
        }

        #[unsafe(method(indirectScribbleInteraction:isElementFocused:))]
        fn is_element_focused(
            &self,
            _interaction: &UIIndirectScribbleInteraction,
            _element: &AnyObject,
        ) -> bool {
            active_view().is_some_and(|view| view.pencil_focus() == PencilFocus::Given)
        }

        #[unsafe(method(indirectScribbleInteraction:frameForElement:))]
        fn frame_for_element(
            &self,
            _interaction: &UIIndirectScribbleInteraction,
            element: &AnyObject,
        ) -> NSRect {
            let frame = name(element).and_then(|name| self.ivars().borrow().get(&name).copied());
            frame.unwrap_or(NSRect::ZERO)
        }

        #[unsafe(method(indirectScribbleInteraction:focusElementIfNeeded:referencePoint:completion:))]
        fn focus_element(
            &self,
            _interaction: &UIIndirectScribbleInteraction,
            element: &AnyObject,
            point: NSPoint,
            completion: &DynBlock<dyn Fn(*mut UIResponder)>,
        ) {
            if let Some(view) = active_view() {
                view.set_pencil_focus(PencilFocus::Pending);
            }
            if let Some(target) = name(element) {
                super::super::with_shell(|shell| {
                    shell.engine.handwriting(HandwritingEvent::Focus {
                        target,
                        position: offset(point),
                    });
                    // The field takes its input view with the next frame,
                    // and the pencil writes into that view.
                    shell.engine.frame(Instant::now());
                });
            }
            let view = active_view();
            if let Some(view) = &view {
                view.set_pencil_focus(PencilFocus::Given);
            }
            let responder = view.map_or(std::ptr::null_mut(), |view| {
                let responder: &UIResponder = &view;
                std::ptr::from_ref(responder).cast_mut()
            });
            completion.call((responder,));
        }

        #[unsafe(method(indirectScribbleInteraction:shouldDelayFocusForElement:))]
        fn should_delay_focus(
            &self,
            _interaction: &UIIndirectScribbleInteraction,
            _element: &AnyObject,
        ) -> bool {
            false
        }
    }
);

fn name(element: &AnyObject) -> Option<String> {
    element.downcast_ref::<NSString>().map(ToString::to_string)
}

fn offset(point: NSPoint) -> Offset {
    Offset::new(point.x as f32, point.y as f32)
}

impl ScribbleDelegate {
    /// Lets the pencil write in the fields of `view`. UIKit does not retain
    /// the delegate.
    pub(super) fn install(view: &UIView, mtm: MainThreadMarker) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(RefCell::default());
        // SAFETY: `init` is NSObject's designated initializer.
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        let interaction = UIIndirectScribbleInteraction::initWithDelegate(
            mtm.alloc(),
            ProtocolObject::from_ref(&*this),
        );
        view.addInteraction(ProtocolObject::from_ref(&*interaction));
        this
    }
}
