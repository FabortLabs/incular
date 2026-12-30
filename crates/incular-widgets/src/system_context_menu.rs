//! Flutter's `SystemContextMenu`: a text field's context-menu builder can
//! return this widget to present the platform's own editing menu (iOS)
//! instead of drawing a toolbar.

use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
};

use incular_platform::SystemContextMenuItemRequest;

use crate::{
    SizedBox, TextContextMenu, Widget, context_menu::TextContextMenuState, tree::RetainedState,
};

/// What a mounted [`SystemContextMenu`] asks the runtime to show for its
/// text field.
#[doc(hidden)]
#[derive(Clone, PartialEq)]
pub struct SystemContextMenuRequest {
    /// Identifies the mounted widget, so a remount is a new request.
    pub mount: u64,
    /// The requested items; `None` uses the editor's default items, and an
    /// empty list mounts without showing a menu.
    pub items: Option<Vec<SystemContextMenuItemRequest>>,
}

/// Presents the platform's native text editing menu for the field whose
/// context-menu builder returned it, while it is mounted.
///
/// The runtime shows the menu at the field's selection once the widget
/// mounts, moves it as the selection changes, and hides it when the widget
/// unmounts (when the field's toolbar is hidden). A dismissal by the
/// platform hides the field's toolbar, which unmounts this widget. It
/// paints nothing itself. Platforms without a native menu
/// (`MediaQuery::supports_showing_system_context_menu` is false) show
/// nothing; check that capability and fall back to a drawn toolbar.
#[derive(Clone)]
pub struct SystemContextMenu {
    owner: Weak<TextContextMenuState>,
    items: Option<Vec<SystemContextMenuItemRequest>>,
}

impl SystemContextMenu {
    /// The native menu for the field presenting `menu`, with the editor's
    /// default items (Flutter `SystemContextMenu.editableText`).
    #[must_use]
    pub fn editable_text(menu: &TextContextMenu) -> Self {
        Self {
            owner: menu.owner(),
            items: None,
        }
    }

    /// Shows exactly these items, in order. Look Up, Search Web and Share
    /// requests without a title get the field's localized label. An empty
    /// list mounts the widget without showing a native menu.
    #[must_use]
    pub fn items(
        mut self,
        items: impl IntoIterator<Item = impl Into<SystemContextMenuItemRequest>>,
    ) -> Self {
        self.items = Some(items.into_iter().map(Into::into).collect());
        self
    }
}

struct MountedSystemContextMenu {
    mount: u64,
    owner: RefCell<Weak<TextContextMenuState>>,
}

impl RetainedState for MountedSystemContextMenu {
    const DISPOSE_ON_UNMOUNT: bool = true;

    fn dispose(&self) {
        if let Some(owner) = self.owner.take().upgrade() {
            owner.withdraw_system_context_menu(self.mount);
        }
    }

    fn rebind_revision(&self, _revision: Rc<Cell<u64>>) {}
}

thread_local! {
    static NEXT_MOUNT: Cell<u64> = const { Cell::new(1) };
}

impl From<SystemContextMenu> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(menu: SystemContextMenu) -> Self {
        Widget::mount_scoped_builder(
            |_| MountedSystemContextMenu {
                mount: NEXT_MOUNT.with(|next| next.replace(next.get().wrapping_add(1))),
                owner: RefCell::default(),
            },
            move |state, _| {
                let previous = state.owner.replace(menu.owner.clone());
                if !previous.ptr_eq(&menu.owner)
                    && let Some(previous) = previous.upgrade()
                {
                    previous.withdraw_system_context_menu(state.mount);
                }
                if let Some(owner) = menu.owner.upgrade() {
                    owner.request_system_context_menu(SystemContextMenuRequest {
                        mount: state.mount,
                        items: menu.items.clone(),
                    });
                }
                SizedBox::shrink().into()
            },
        )
    }
}
