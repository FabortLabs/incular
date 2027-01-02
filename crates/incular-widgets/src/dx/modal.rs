//! The one place that lays a dialog or a sheet over the window.

use std::{cell::RefCell, rc::Rc};

use crate::{
    Color, FocusScope, FocusScopeNode, ModalBarrier, OverlayPortal, Positioned, Stack,
    TransientDismissPolicy, TransientDismissReason, TransientPresentation, Widget,
    navigation_scopes::next_portal_show,
};

/// What [`Modal::over`] shows above its page.
#[doc(hidden)]
pub struct Modal {
    pub content: Widget,
    pub barrier_color: Color,
    /// Whether a press on the barrier closes it.
    pub barrier_dismissible: bool,
    /// Whether Escape closes it. Back always does, as in Flutter.
    pub escape_dismissible: bool,
    pub close: Rc<dyn Fn()>,
}

impl Modal {
    /// `page`, with `modal` over the whole window while there is one.
    ///
    /// The page keeps its elements and state either way. The modal is drawn
    /// inside the window on every platform, never in a popup window, takes
    /// the keyboard focus and gives it back when it goes. Of several modals
    /// the one opened last is on top.
    #[must_use]
    pub fn over(page: Widget, modal: Option<Self>) -> Widget {
        let modal = modal.map(Rc::new);
        Widget::with_mounted_value(
            || RefCell::new(None),
            move |shown: &RefCell<Option<Shown>>, _| {
                let portal = OverlayPortal::new(page.clone());
                let Some(modal) = &modal else {
                    shown.replace(None);
                    return portal.show(false).into();
                };
                let mut shown = shown.borrow_mut();
                let shown = shown.get_or_insert_with(Shown::now);
                modal
                    .portal(portal, &shown.focus)
                    .into_shown(shown.order)
                    .block_semantics()
            },
        )
    }

    fn portal(&self, portal: OverlayPortal, focus: &FocusScopeNode) -> OverlayPortal {
        let mut barrier = ModalBarrier::new()
            .color(self.barrier_color)
            .dismissible(self.barrier_dismissible)
            .semantics_label("Dismiss");
        if self.barrier_dismissible {
            let close = self.close.clone();
            barrier = barrier.on_dismiss(move || close());
        }
        let content = FocusScope::new(self.content.clone()).node(focus.clone());
        let layers: Widget = Positioned::fill(Stack::new([
            Widget::from(Positioned::fill(barrier)),
            Positioned::fill(content).into(),
        ]))
        .into();
        let (close, escape) = (self.close.clone(), self.escape_dismissible);
        portal
            .presentation(TransientPresentation::Overlay)
            .overlay_child(layers)
            .dismiss_policy(TransientDismissPolicy {
                outside_pointer: false,
                escape: true,
                back: true,
                focus_loss: false,
                parent_deactivation: false,
            })
            .on_dismiss(move |reason| {
                // Taken even when the modal stays, so that nothing below it
                // closes instead.
                if escape || reason != TransientDismissReason::Escape {
                    close();
                }
            })
    }
}

/// One showing of a modal, from its opening to its closing.
struct Shown {
    order: u64,
    focus: FocusScopeNode,
}

impl Shown {
    /// Asks for the focus once. A control inside with its own autofocus gets
    /// it instead.
    fn now() -> Self {
        let focus = FocusScopeNode::modal();
        focus.request_scope_focus();
        Self {
            order: next_portal_show(),
            focus,
        }
    }
}
