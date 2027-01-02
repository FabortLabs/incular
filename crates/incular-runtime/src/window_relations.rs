//! What windows mean to each other: who belongs to whom, which windows a
//! modal dialog blocks, where the keyboard goes, and which tooltips and
//! popups close when the active window changes.

use std::rc::Rc;

use incular_config::WindowSizePolicy;
use incular_core::{InputEvent, Offset, Size};
use incular_platform::{
    PlatformEvent, WindowCommand, WindowId, WindowKind, WindowObservedState, WindowOperation,
    WindowOptions, WindowPlacement,
};
use incular_widgets::{
    Widget, WindowDelegate, WindowHost, WindowOpenError, WindowRegistry as WidgetWindowRegistry,
    WindowScopeData,
};

use crate::{
    Application, WindowError,
    window_commands::NativeWindowCommand,
    window_state::{WindowManager, WindowRegistry},
};

impl WindowRegistry {
    fn parent(&self, id: WindowId) -> Option<WindowId> {
        self.get(id)?.parent
    }

    pub(crate) fn children(&self, parent: WindowId) -> impl Iterator<Item = WindowId> + '_ {
        self.iter_ids()
            .filter(move |&id| self.parent(id) == Some(parent))
    }

    /// Whether `window` is `ancestor` or belongs to it, however indirectly.
    pub(crate) fn belongs_to(&self, window: WindowId, ancestor: WindowId) -> bool {
        let mut current = Some(window);
        while let Some(id) = current {
            if id == ancestor {
                return true;
            }
            current = self.parent(id);
        }
        false
    }

    fn family_root(&self, mut id: WindowId) -> WindowId {
        while let Some(parent) = self.parent(id).filter(|&parent| self.contains(parent)) {
            id = parent;
        }
        id
    }

    /// The window whose activation this one shares: itself, or for a tooltip
    /// or popup the nearest window that is neither.
    pub(crate) fn activation_owner(&self, mut id: WindowId) -> WindowId {
        while self
            .get(id)
            .is_some_and(|record| record.options.kind.is_transient())
            && let Some(parent) = self.parent(id).filter(|&parent| self.contains(parent))
        {
            id = parent;
        }
        id
    }

    /// A dialog on screen that blocks the window it belongs to.
    fn is_modal(&self, id: WindowId) -> bool {
        self.get(id).is_some_and(|record| {
            record.options.kind == WindowKind::Dialog
                && record.options.visible
                && record.parent.is_some()
        })
    }

    fn has_modal(&self, id: WindowId) -> bool {
        self.is_modal(id) || self.children(id).any(|child| self.has_modal(child))
    }

    /// The dialog that currently takes this family's input. Where several
    /// siblings hold dialogs, the most recently opened one wins, as in
    /// Flutter.
    fn active_modal(&self, root: WindowId) -> Option<WindowId> {
        let mut active = self.is_modal(root).then_some(root);
        let mut current = root;
        while let Some(newest) = self
            .children(current)
            .filter(|&child| self.has_modal(child))
            .max_by_key(|child| child.generation())
        {
            if self.is_modal(newest) {
                active = Some(newest);
            }
            current = newest;
        }
        active
    }

    /// The dialog standing between this window and the user, if any.
    pub(crate) fn blocking_dialog(&self, id: WindowId) -> Option<WindowId> {
        let dialog = self.active_modal(self.family_root(id))?;
        (!self.belongs_to(id, dialog)).then_some(dialog)
    }

    /// Where a key pressed in `window` goes: to the newest popup of that
    /// window in which something has focus, or else to the window itself.
    fn keyboard_target(&self, window: WindowId) -> WindowId {
        let owner = self.activation_owner(window);
        self.iter_ids()
            .filter(|&id| {
                self.get(id).is_some_and(|record| {
                    record.options.kind == WindowKind::Popup
                        && record.runtime.focused_element().is_some()
                }) && self.activation_owner(id) == owner
            })
            .max_by_key(|id| id.generation())
            .unwrap_or(owner)
    }
}

/// Input for whichever widget has focus, as opposed to input at a position.
pub(crate) fn is_keyboard_packet(event: &PlatformEvent) -> bool {
    match event {
        PlatformEvent::Input(input) | PlatformEvent::InputAt { input, .. } => matches!(
            input,
            InputEvent::Key(_) | InputEvent::Text(_) | InputEvent::Ime(_)
        ),
        PlatformEvent::KeyboardInput { .. }
        | PlatformEvent::TextInputAction(_)
        | PlatformEvent::TextEditingState(_)
        | PlatformEvent::RequestExistingTextInputState => true,
        _ => false,
    }
}

/// Input that ends an interaction, which even a blocked window must see so
/// that nothing in it stays pressed or hovered.
pub(crate) fn ends_interaction(event: &PlatformEvent) -> bool {
    use incular_core::PointerPhase;
    match event {
        PlatformEvent::Input(input) | PlatformEvent::InputAt { input, .. } => matches!(
            input,
            InputEvent::Pointer {
                phase: PointerPhase::Cancel | PointerPhase::Exit,
                ..
            } | InputEvent::PointerWithId {
                phase: PointerPhase::Cancel | PointerPhase::Exit,
                ..
            } | InputEvent::PointerWithMetadata {
                phase: PointerPhase::Cancel | PointerPhase::Exit,
                ..
            }
        ),
        _ => false,
    }
}

/// Tooltips and popups to reconsider once the window system has finished
/// moving the focus. It may report the loss and the gain separately.
#[derive(Default)]
pub(crate) struct PendingDismissals {
    focus_moved: bool,
    /// Windows that were resized or deactivated, which closes their tooltips.
    disturbed: Vec<WindowId>,
}

impl Application {
    /// A window and its placement relative to its parent.
    #[doc(hidden)]
    #[must_use]
    pub fn window_placement(&self, id: WindowId) -> Option<(WindowId, WindowPlacement)> {
        let registry = self.registry.borrow();
        let record = registry.get(id)?;
        Some((record.parent?, record.options.placement?))
    }

    /// The window this one closes with.
    #[must_use]
    pub fn window_parent(&self, id: WindowId) -> Option<WindowId> {
        self.registry.borrow().get(id)?.parent
    }

    #[must_use]
    pub fn window_kind(&self, id: WindowId) -> Option<WindowKind> {
        Some(self.registry.borrow().get(id)?.options.kind)
    }

    /// Whether a modal dialog currently takes this window's input.
    #[must_use]
    pub fn is_window_blocked(&self, id: WindowId) -> bool {
        self.registry
            .borrow()
            .get(id)
            .is_some_and(|record| record.blocked)
    }

    /// Whether showing the window now would flash a size its content has
    /// already asked to change.
    #[doc(hidden)]
    #[must_use]
    pub fn window_awaits_resize(&self, id: WindowId) -> bool {
        self.registry
            .borrow()
            .get(id)
            .is_some_and(|record| record.content_sizing.awaits_resize(record.metrics))
    }

    /// The usable area of the display a shrink-wrapped window is on, in its
    /// logical pixels. Before it is placed, that is its parent's display.
    pub(crate) fn shrink_wrap_limit(&self, id: WindowId) -> Option<Size> {
        let registry = self.registry.borrow();
        let record = registry.get(id)?;
        if record.options.size_policy != WindowSizePolicy::ShrinkWrap {
            return None;
        }
        let display_of = |id| {
            registry
                .shared(id)?
                .observed_state
                .read()
                .expect("window observed-state snapshot lock")
                .current_display
        };
        let display = record
            .parent
            .and_then(display_of)
            .or_else(|| display_of(id))?;
        let area = self.display(display)?.physical_work_area?.size;
        let scale = record.metrics.scale_factor;
        Size::maybe_new(
            (f64::from(area.width) / scale) as f32,
            (f64::from(area.height) / scale) as f32,
        )
        .filter(|size| size.width > 0.0 && size.height > 0.0)
    }

    /// The window whose native handle takes text input for this one. A popup
    /// never holds the native focus, so its editor uses its owner's.
    #[doc(hidden)]
    #[must_use]
    pub fn text_input_window(&self, id: WindowId) -> WindowId {
        let registry = self.registry.borrow();
        if registry.get(id).is_some_and(|record| record.native_focused) {
            return id;
        }
        registry.activation_owner(id)
    }

    /// Decides what happens when the user asks to close this window, or when
    /// it is gone. Returns `false` if it is gone already.
    pub fn set_window_delegate(&self, id: WindowId, delegate: WindowDelegate) -> bool {
        set_delegate(&self.registry.borrow(), id, delegate)
    }

    /// The runtime editor/keyboard target of a native owner, including popups.
    #[doc(hidden)]
    pub fn keyboard_target(&self, window: WindowId) -> WindowId {
        self.registry.borrow().keyboard_target(window)
    }

    /// Works out which windows a dialog blocks and which popups are active,
    /// and tells the ones that changed.
    pub(crate) fn settle_window_relations(&mut self) {
        if !self.manager.relations_changed.replace(false) {
            return;
        }
        let changes: Vec<_> = {
            let registry = self.registry.borrow();
            registry
                .iter_ids()
                .filter_map(|id| {
                    let record = registry.get(id)?;
                    let blocked = registry.blocking_dialog(id).is_some();
                    let owner = registry.activation_owner(id);
                    let active = owner != id
                        && registry
                            .get(owner)
                            .is_some_and(|owner| owner.native_focused);
                    (record.blocked != blocked || record.inherits_activation != active)
                        .then_some((id, blocked, active))
                })
                .collect()
        };
        for (id, blocked, active) in changes {
            let toggled = self.with_window_mut(id, |record| {
                record.publish_inherited_activation(id, active);
                std::mem::replace(&mut record.blocked, blocked) != blocked
            });
            if toggled == Some(true) {
                self.push_window_operation(id, WindowOperation::SetEnabled(!blocked));
            }
        }
    }

    pub(crate) fn push_window_operation(&self, id: WindowId, operation: WindowOperation) {
        self.native_commands
            .borrow_mut()
            .push_back(NativeWindowCommand::Operate(WindowCommand::new(
                id, operation,
            )));
    }

    /// Adjusts an operation to what the window is, as Flutter's controllers
    /// do. Returns the window it applies to, or `None` if it means nothing
    /// for this kind of window.
    pub(crate) fn resolve_window_operation(
        &self,
        id: WindowId,
        operation: &WindowOperation,
    ) -> Option<WindowId> {
        let registry = self.registry.borrow();
        let Some(record) = registry.get(id) else {
            // The caller counts and reports commands for windows that closed.
            return Some(id);
        };
        let kind = record.options.kind;
        match operation {
            WindowOperation::RequestFocus => {
                if kind == WindowKind::Tooltip {
                    return None;
                }
                let owner = registry.activation_owner(id);
                Some(registry.blocking_dialog(owner).unwrap_or(owner))
            }
            // A dialog or tool window goes where its parent goes.
            WindowOperation::SetMinimized(_)
                if kind != WindowKind::Regular && record.parent.is_some() =>
            {
                None
            }
            WindowOperation::SetParent(parent) => (kind == WindowKind::Satellite
                && registry.contains(*parent)
                && !registry.belongs_to(*parent, id))
            .then_some(id),
            WindowOperation::SetPlacement(_) => kind.is_transient().then_some(id),
            _ => Some(id),
        }
    }

    /// Follows a change of the native focus.
    pub(crate) fn note_window_focus(&mut self, id: WindowId, focused: bool) {
        self.dismissals.focus_moved = true;
        self.manager.relations_changed.set(true);
        if !focused {
            self.dismissals.disturbed.push(id);
            return;
        }
        // The task switcher can reach a blocked window. Hand its activation
        // to the dialog in the way.
        let dialog = self.registry.borrow().blocking_dialog(id);
        if let Some(dialog) = dialog {
            self.push_window_operation(dialog, WindowOperation::RequestFocus);
        }
    }

    pub(crate) fn note_window_resized(&mut self, id: WindowId) {
        self.dismissals.disturbed.push(id);
    }

    /// Closes the tooltips and popups that the last focus and size changes
    /// leave behind. A host calls this once it has delivered all pending
    /// events. Windows a `ViewAnchor` shows are its own to remove.
    pub fn settle_window_focus(&mut self) {
        let pending = std::mem::take(&mut self.dismissals);
        if !pending.focus_moved && pending.disturbed.is_empty() {
            return;
        }
        let closing: Vec<_> = {
            let registry = self.registry.borrow();
            let active = registry
                .iter_ids()
                .find(|&id| registry.get(id).is_some_and(|record| record.native_focused));
            registry
                .iter_ids()
                .filter(|&id| {
                    let Some(record) = registry.get(id) else {
                        return false;
                    };
                    let Some(parent) = record.parent else {
                        return false;
                    };
                    if record.runtime.shows_anchored_view() {
                        return false;
                    }
                    match record.options.kind {
                        WindowKind::Tooltip => pending.disturbed.contains(&parent),
                        WindowKind::Popup => {
                            pending.focus_moved
                                && !active.is_some_and(|active| {
                                    active == registry.activation_owner(id)
                                        || registry.belongs_to(active, id)
                                })
                        }
                        _ => false,
                    }
                })
                .collect()
        };
        for id in closing {
            // A popup closes together with the one it came from.
            if self.contains_window(id) {
                self.close_window(id);
            }
        }
    }
}

fn set_delegate(registry: &WindowRegistry, window: WindowId, delegate: WindowDelegate) -> bool {
    let Some(shared) = registry.shared(window) else {
        return false;
    };
    // The replaced delegate's callbacks may own anything, so they are
    // dropped only once the slot is free again.
    let _replaced = shared.delegate.replace(delegate);
    true
}

impl WindowManager {
    pub(crate) fn set_window_delegate(&self, window: WindowId, delegate: WindowDelegate) -> bool {
        self.registry
            .upgrade()
            .is_some_and(|registry| set_delegate(&registry.borrow(), window, delegate))
    }
}

struct ApplicationWindows(WindowManager);

/// The windows a mounted widget can open.
pub(crate) fn window_registry(manager: Option<&WindowManager>) -> Option<WidgetWindowRegistry> {
    Some(WidgetWindowRegistry::from_host(Rc::new(
        ApplicationWindows(manager?.clone()),
    )))
}

impl WindowHost for ApplicationWindows {
    fn open(
        &self,
        options: WindowOptions,
        content: Widget,
        delegate: WindowDelegate,
    ) -> Result<WindowId, WindowOpenError> {
        let window = self
            .0
            .open_window(options, content)
            .map_err(|error| match error {
                WindowError::Options(error) => WindowOpenError::Options(error),
                WindowError::UnknownParent(parent) => WindowOpenError::UnknownParent(parent),
                WindowError::UnsupportedKind(kind) => WindowOpenError::Unsupported(kind),
                error => WindowOpenError::Failed(error.to_string()),
            })?;
        self.set_delegate(window.id(), delegate);
        Ok(window.id())
    }

    fn set_delegate(&self, window: WindowId, delegate: WindowDelegate) -> bool {
        self.0.set_window_delegate(window, delegate)
    }

    fn operate(&self, window: WindowId, operation: WindowOperation) -> bool {
        self.0.send_window_operation(window, operation)
    }

    fn windows(&self) -> Vec<WindowId> {
        self.0
            .registry
            .upgrade()
            .map_or_else(Vec::new, |registry| registry.borrow().reserved_ids())
    }

    fn window(&self, window: WindowId) -> Option<WindowScopeData> {
        let registry = self.0.registry.upgrade()?;
        let registry = registry.borrow();
        let scope = registry.shared(window)?.scope.borrow().clone();
        Some(scope)
    }

    fn offset_from_parent(&self, window: WindowId) -> Option<Offset> {
        self.observed(window)?.offset_from_parent
    }

    fn client_offset_from_parent(&self, window: WindowId) -> Option<Offset> {
        self.observed(window)?.client_offset_from_parent
    }
}

impl ApplicationWindows {
    fn observed(&self, window: WindowId) -> Option<WindowObservedState> {
        let registry = self.0.registry.upgrade()?;
        let registry = registry.borrow();
        let state = registry
            .shared(window)?
            .observed_state
            .read()
            .expect("window observed-state snapshot lock");
        Some(*state)
    }
}
