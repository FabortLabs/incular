//! What keeps people in an open modal: the keyboard, and a screen reader.

use std::rc::Rc;

use incular_semantics::Role;
use incular_widgets::{
    BlockSemantics, FocusScope, FocusScopeNode, OverlayPortal, OverlayPortalController, Semantics,
    SizedBox, TransientDismissPolicy, TransientPresentation, Widget,
};

/// What an open modal calls to ask the application to close it.
pub(crate) type OnOpenChange = Option<Rc<dyn Fn(bool)>>;

/// Asks to close, if anyone listens.
pub(crate) fn close(on_open_change: OnOpenChange) -> impl Fn() {
    move || {
        if let Some(change) = &on_open_change {
            change(false);
        }
    }
}

/// `contents` as one dialog for a screen reader, whose dismiss gesture asks to
/// close it.
pub(crate) fn dialog(
    contents: Widget,
    role: Role,
    label: Option<String>,
    on_open_change: OnOpenChange,
) -> Widget {
    let mut dialog = Semantics::new(contents)
        .role(role)
        .container(true)
        .explicit_child_nodes(true)
        .scopes_route(true);
    if let Some(label) = label {
        dialog = dialog.label(label).names_route(true);
    }
    if on_open_change.is_some() {
        dialog = dialog.on_dismiss(close(on_open_change));
    }
    dialog.into()
}

/// An open `modal` that stays where it is in the page. A screen reader skips
/// what was painted before it. It takes the focus, keeps Tab inside and gives
/// the focus back at its end. Escape and the system's Back ask to close it, and
/// go no further if nobody listens.
pub(crate) fn in_place(modal: Widget, on_open_change: OnOpenChange) -> Widget {
    let modal = Widget::with_mounted_value(
        || {
            let (scope, portal) = (FocusScopeNode::modal(), OverlayPortalController::new());
            scope.request_scope_focus();
            portal.show();
            (scope, portal)
        },
        move |(scope, portal), _| {
            let modal = FocusScope::new(modal.clone()).node(scope.clone());
            // Shows nothing, but is in line with whatever else Back closes.
            OverlayPortal::new(modal)
                .controller(portal.clone())
                .presentation(TransientPresentation::Overlay)
                .overlay_child(SizedBox::shrink())
                .dismiss_policy(TransientDismissPolicy {
                    outside_pointer: false,
                    escape: true,
                    back: true,
                    focus_loss: false,
                    parent_deactivation: false,
                })
                .on_dismiss({
                    let close = close(on_open_change.clone());
                    move |_| close()
                })
                .into()
        },
    );
    BlockSemantics::new(modal).into()
}
