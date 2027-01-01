//! The pointer of a mouse or trackpad on an iPad, which follows the cursor
//! the app asks for as far as [`PointerShape`] goes.

use crate::pointer_shape::PointerShape;
use objc2::{
    MainThreadOnly, define_class, msg_send,
    rc::{Allocated, Retained},
    runtime::{NSObject, NSObjectProtocol, ProtocolObject},
};
use objc2_foundation::MainThreadMarker;
use objc2_ui_kit::{
    UIAxis, UIInteraction, UIPointerInteraction, UIPointerInteractionDelegate, UIPointerRegion,
    UIPointerShape, UIPointerStyle, UIView,
};
use std::cell::{Cell, OnceCell, RefCell};

thread_local! {
    static SHAPE: Cell<PointerShape> = const { Cell::new(PointerShape::System) };
    /// Serves every view. An interaction holds its delegate weakly.
    static DELEGATE: OnceCell<Retained<PointerDelegate>> = const { OnceCell::new() };
    static INTERACTIONS: RefCell<Vec<Retained<UIPointerInteraction>>> =
        const { RefCell::new(Vec::new()) };
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IncularPointerDelegate"]
    struct PointerDelegate;

    unsafe impl NSObjectProtocol for PointerDelegate {}

    unsafe impl UIPointerInteractionDelegate for PointerDelegate {
        #[unsafe(method_id(pointerInteraction:styleForRegion:))]
        fn style_for_region(
            &self,
            _interaction: &UIPointerInteraction,
            _region: &UIPointerRegion,
        ) -> Option<Retained<UIPointerStyle>> {
            Some(style(SHAPE.get(), self.mtm()))
        }
    }
);

impl PointerDelegate {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this: Allocated<Self> = mtm.alloc();
        // SAFETY: `init` is NSObject's designated initializer.
        unsafe { msg_send![super(this.set_ivars(())), init] }
    }
}

fn style(shape: PointerShape, mtm: MainThreadMarker) -> Retained<UIPointerStyle> {
    /// About a line of body text. The app does not say how tall its text is.
    const BEAM_LENGTH: f64 = 20.0;
    let beam = |axis| {
        let shape = UIPointerShape::beamWithPreferredLength_axis(BEAM_LENGTH, axis, mtm);
        UIPointerStyle::styleWithShape_constrainedAxes(&shape, UIAxis::Neither)
    };
    match shape {
        PointerShape::System => UIPointerStyle::systemPointerStyle(mtm),
        PointerShape::Hidden => UIPointerStyle::hiddenPointerStyle(mtm),
        PointerShape::TextBeam => beam(UIAxis::Vertical),
        PointerShape::VerticalTextBeam => beam(UIAxis::Horizontal),
    }
}

/// Has the pointer over `view` follow the app's cursor. Native views in it
/// that have a pointer of their own keep that.
pub(super) fn install(view: &UIView, mtm: MainThreadMarker) {
    let interaction = DELEGATE.with(|delegate| {
        let delegate = delegate.get_or_init(|| PointerDelegate::new(mtm));
        UIPointerInteraction::initWithDelegate(
            mtm.alloc(),
            Some(ProtocolObject::from_ref(&**delegate)),
        )
    });
    view.addInteraction(ProtocolObject::from_ref(&*interaction));
    INTERACTIONS.with_borrow_mut(|interactions| {
        // The views of closed scenes are gone.
        interactions.retain(|known| known.view().is_some());
        interactions.push(interaction);
    });
}

pub(super) fn show(shape: PointerShape) {
    if SHAPE.replace(shape) == shape {
        return;
    }
    // UIKit asks for the style again, which reads nothing but the shape.
    INTERACTIONS.with_borrow(|interactions| {
        for interaction in interactions {
            interaction.invalidate();
        }
    });
}
