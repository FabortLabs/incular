use super::winit_adapter::mouse_button_mask;
use incular_core::PointerPhase;
use incular_platform::NativePointerSample;
use incular_widgets::MouseCursor;
use std::collections::HashMap;
use winit::{
    event::{DeviceId, ElementState, MouseButton},
    window::CursorIcon,
};

/// Stable process-local IDs for Winit pointer devices. Zero remains reserved
/// for adapters that do not expose native device identity.
#[derive(Default)]
pub(crate) struct PointerDeviceRegistry {
    ids: HashMap<DeviceId, u64>,
    native_ids: HashMap<u64, u64>,
    next: u64,
}

fn next_public_id(next: &mut u64) -> u64 {
    *next = next
        .checked_add(1)
        .expect("pointer device id space exhausted");
    *next
}

impl PointerDeviceRegistry {
    pub(crate) fn id(&mut self, device: DeviceId) -> u64 {
        *self
            .ids
            .entry(device)
            .or_insert_with(|| next_public_id(&mut self.next))
    }

    /// Resolves a backend-local opaque device token into the same public ID
    /// namespace as Winit devices. Keeping separate source maps prevents a
    /// native token such as `1` from aliasing Winit's first allocated device.
    fn native_id(&mut self, device: u64) -> u64 {
        *self
            .native_ids
            .entry(device)
            .or_insert_with(|| next_public_id(&mut self.next))
    }

    /// A native pen session receives a unique process-local identifier,
    /// without retaining every browser pointer ID ever observed.
    pub(crate) fn allocate_native_pen_session(&mut self) -> u64 {
        next_public_id(&mut self.next)
    }

    /// Resolves the fallback Winit device and, when present, the OS adapter's
    /// richer device token in one step. Native sample metadata remains intact;
    /// only its backend-local identity is rewritten to the portable process
    /// namespace.
    pub(crate) fn resolve_native_sample(
        &mut self,
        fallback: DeviceId,
        mut native: Option<NativePointerSample>,
    ) -> (u64, Option<NativePointerSample>) {
        let fallback = self.id(fallback);
        if let Some(sample) = native.as_mut()
            && let Some(device) = sample.device
        {
            sample.device = Some(self.native_id(device));
        }
        (fallback, native)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct MouseButtonTransition {
    pub(crate) phase: PointerPhase,
    pub(crate) button: u32,
    pub(crate) buttons: u32,
}

#[derive(Default)]
pub(crate) struct MouseButtonState {
    pressed: u32,
}

impl MouseButtonState {
    #[must_use]
    pub(crate) const fn pressed(&self) -> u32 {
        self.pressed
    }

    /// Clears every pressed button after native focus/capture loss and returns
    /// whether a pointer sequence was active. Callers use this to synthesize
    /// one retained Cancel before clearing hover with Exit.
    pub(crate) fn cancel(&mut self) -> bool {
        let active = self.pressed != 0;
        self.pressed = 0;
        active
    }

    /// Applies one native button transition. Buttons outside Incular's portable
    /// mask capacity are ignored rather than aliased to an existing button.
    pub(crate) fn transition(
        &mut self,
        state: ElementState,
        button: MouseButton,
    ) -> Option<MouseButtonTransition> {
        let button = mouse_button_mask(button)?;
        let phase = match state {
            ElementState::Pressed => {
                self.pressed |= button;
                PointerPhase::Down
            }
            ElementState::Released => {
                self.pressed &= !button;
                PointerPhase::Up
            }
        };
        Some(MouseButtonTransition {
            phase,
            button,
            buttons: self.pressed,
        })
    }
}

#[derive(Default)]
pub(crate) struct NativeCursorCoordinator {
    applied: Option<MouseCursor>,
    /// The application hid the cursor for the whole window.
    hidden: bool,
}

impl NativeCursorCoordinator {
    /// Returns a native cursor only when switching to a managed cursor.
    /// Remember uncontrolled transitions even though they issue no native
    /// request: the next managed region must take control back.
    pub(crate) fn update(&mut self, cursor: MouseCursor) -> Option<CursorIcon> {
        let cursor = if cursor == MouseCursor::Defer {
            MouseCursor::Basic
        } else {
            cursor
        };
        if self.applied == Some(cursor) {
            return None;
        }
        self.applied = Some(cursor);
        native_cursor_icon(cursor)
    }

    /// The application shows or hides the cursor of the whole window.
    pub(crate) fn set_visible(&mut self, visible: bool) {
        self.hidden = !visible;
    }

    /// Whether neither the application nor the region under the mouse hides
    /// the cursor.
    pub(crate) fn is_visible(&self) -> bool {
        !self.hidden && self.applied != Some(MouseCursor::Hidden)
    }
}

#[must_use]
pub(crate) const fn native_cursor_icon(cursor: MouseCursor) -> Option<CursorIcon> {
    Some(match cursor {
        MouseCursor::Uncontrolled | MouseCursor::Hidden => return None,
        // Winit has no counterpart of macOS's disappearing item cursor.
        MouseCursor::Defer | MouseCursor::Basic | MouseCursor::Disappearing => CursorIcon::Default,
        MouseCursor::Click => CursorIcon::Pointer,
        MouseCursor::NotAllowed => CursorIcon::NotAllowed,
        MouseCursor::Wait => CursorIcon::Wait,
        MouseCursor::Progress => CursorIcon::Progress,
        MouseCursor::ContextMenu => CursorIcon::ContextMenu,
        MouseCursor::Help => CursorIcon::Help,
        MouseCursor::Text => CursorIcon::Text,
        MouseCursor::VerticalText => CursorIcon::VerticalText,
        MouseCursor::Cell => CursorIcon::Cell,
        MouseCursor::Crosshair => CursorIcon::Crosshair,
        MouseCursor::Move => CursorIcon::Move,
        MouseCursor::Grab => CursorIcon::Grab,
        MouseCursor::Grabbing => CursorIcon::Grabbing,
        MouseCursor::NoDrop => CursorIcon::NoDrop,
        MouseCursor::Alias => CursorIcon::Alias,
        MouseCursor::Copy => CursorIcon::Copy,
        MouseCursor::AllScroll => CursorIcon::AllScroll,
        MouseCursor::ResizeHorizontal => CursorIcon::EwResize,
        MouseCursor::ResizeVertical => CursorIcon::NsResize,
        MouseCursor::ResizeUpLeftDownRight => CursorIcon::NwseResize,
        MouseCursor::ResizeUpRightDownLeft => CursorIcon::NeswResize,
        MouseCursor::ResizeUp => CursorIcon::NResize,
        MouseCursor::ResizeDown => CursorIcon::SResize,
        MouseCursor::ResizeLeft => CursorIcon::WResize,
        MouseCursor::ResizeRight => CursorIcon::EResize,
        MouseCursor::ResizeUpLeft => CursorIcon::NwResize,
        MouseCursor::ResizeUpRight => CursorIcon::NeResize,
        MouseCursor::ResizeDownLeft => CursorIcon::SwResize,
        MouseCursor::ResizeDownRight => CursorIcon::SeResize,
        MouseCursor::ResizeColumn => CursorIcon::ColResize,
        MouseCursor::ResizeRow => CursorIcon::RowResize,
        MouseCursor::ZoomIn => CursorIcon::ZoomIn,
        MouseCursor::ZoomOut => CursorIcon::ZoomOut,
    })
}
