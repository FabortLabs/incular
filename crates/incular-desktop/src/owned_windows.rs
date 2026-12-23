//! Windows that belong to another window: how they attach to it, when they
//! first show, and how a satellite keeps its place beside it.

use std::time::Duration;

use incular_core::{Offset, Rect, time::Instant};
use incular_platform::{
    NativeWindowSystem, PhysicalScreenPosition, PhysicalScreenRect, PhysicalSize,
    PlatformOperationResult, TextInputCommand, WindowId, WindowKind,
};
use winit::{
    dpi::PhysicalPosition,
    window::{Window, WindowId as NativeWindowId},
};

use super::DesktopHost;

/// How long after the host moves a satellite its move events count as the
/// host's own. The window system may report them late, or after its window
/// manager adjusted the position; neither means the user dragged it.
const FOLLOW_SETTLE: Duration = Duration::from_millis(200);

/// A window's place in the family of its parent.
#[derive(Default)]
pub(crate) struct Ownership {
    /// The native window it is attached to.
    parent: Option<NativeWindowId>,
    /// Where a satellite sits relative to its parent, once it was placed.
    offset: Option<Offset>,
    followed_at: Option<Instant>,
}

/// A satellite's outer origin, given its logical offset from its parent's
/// client area. `None` outside the host's coordinate range.
#[must_use]
pub fn satellite_origin(
    parent: PhysicalScreenPosition,
    offset: Offset,
    scale: f64,
) -> Option<PhysicalScreenPosition> {
    let along = |origin: i32, offset: f32| {
        let value = (f64::from(origin) + f64::from(offset) * scale).round();
        (value >= f64::from(i32::MIN) && value <= f64::from(i32::MAX)).then_some(value as i32)
    };
    Some(PhysicalScreenPosition::new(
        along(parent.x, offset.x)?,
        along(parent.y, offset.y)?,
    ))
}

/// The logical offset [`satellite_origin`] would turn back into `child`.
#[must_use]
pub fn satellite_offset(
    parent: PhysicalScreenPosition,
    child: PhysicalScreenPosition,
    scale: f64,
) -> Option<Offset> {
    let along = |parent: i32, child: i32| ((f64::from(child) - f64::from(parent)) / scale) as f32;
    (scale.is_finite() && scale > 0.0)
        .then(|| Offset::new(along(parent.x, child.x), along(parent.y, child.y)))
}

/// The origin that centers a dialog on its parent's frame.
#[must_use]
pub fn centered_origin(parent: PhysicalScreenRect, child: PhysicalSize) -> PhysicalScreenPosition {
    let along = |origin: i32, extent: u32, child: u32| {
        let origin = i64::from(origin) + (i64::from(extent) - i64::from(child)) / 2;
        origin.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
    };
    PhysicalScreenPosition::new(
        along(parent.origin.x, parent.size.width, child.width),
        along(parent.origin.y, parent.size.height, child.height),
    )
}

pub(crate) fn client_origin(window: &Window) -> Option<PhysicalScreenPosition> {
    let position = window.inner_position().ok()?;
    Some(PhysicalScreenPosition::new(position.x, position.y))
}

pub(crate) fn frame_origin(window: &Window) -> Option<PhysicalScreenPosition> {
    let position = window.outer_position().ok()?;
    Some(PhysicalScreenPosition::new(position.x, position.y))
}

pub(crate) fn frame(window: &Window) -> Option<PhysicalScreenRect> {
    let origin = frame_origin(window)?;
    let size = window.outer_size();
    Some(PhysicalScreenRect::new(
        origin.x,
        origin.y,
        size.width,
        size.height,
    ))
}

fn is_minimized(window: &Window) -> bool {
    window.is_minimized().unwrap_or(false)
}

/// The same command for the window that holds the native focus, whose client
/// area is `delta` away from the editor's.
fn moved_text_input(command: TextInputCommand, delta: Offset) -> TextInputCommand {
    let moved = |rect: Rect| Rect::from_origin_size(rect.origin + delta, rect.size);
    match command {
        TextInputCommand::SetClient {
            configuration,
            state,
            caret_rect,
        } => TextInputCommand::SetClient {
            configuration,
            state,
            caret_rect: moved(caret_rect),
        },
        TextInputCommand::SetCaretRect { client, rect } => TextInputCommand::SetCaretRect {
            client,
            rect: moved(rect),
        },
        command => command,
    }
}

impl DesktopHost {
    pub(crate) fn native_window(&self, id: WindowId) -> Option<&Window> {
        let native = self.native_ids.get(&id)?;
        Some(&self.windows.get(native)?.window)
    }

    /// The window a new or reparented one attaches to. A regular side view
    /// has a parent but stays a window of its own.
    pub(crate) fn native_parent(&self, id: WindowId) -> Option<NativeWindowId> {
        if self.application.window_kind(id)? == WindowKind::Regular {
            return None;
        }
        let parent = self.application.window_parent(id)?;
        self.native_ids.get(&parent).copied()
    }

    /// Attaches a window to its parent, or moves it from the previous one.
    pub(crate) fn attach_to_parent(&mut self, id: WindowId) -> PlatformOperationResult {
        let (Some(system), Some(kind), Some(&native_id)) = (
            self.window_system,
            self.application.window_kind(id),
            self.native_ids.get(&id),
        ) else {
            return Ok(());
        };
        let parent = self.native_parent(id);
        self.detach_from_parent(id);
        let attached = match (
            parent.and_then(|parent| self.windows.get(&parent)),
            self.windows.get(&native_id),
        ) {
            (Some(parent), Some(state)) => {
                self.platform_services
                    .attach_owned(system, &parent.window, &state.window, kind)
            }
            _ => Ok(()),
        };
        if let Some(state) = self.windows.get_mut(&native_id) {
            state.ownership.parent = parent;
        }
        self.remember_satellite_offset(id);
        attached.and(self.style_if_dialog(id))
    }

    /// Gives a dialog the look its parent and its decorations call for.
    pub(crate) fn style_if_dialog(&self, id: WindowId) -> PlatformOperationResult {
        if self.application.window_kind(id) != Some(WindowKind::Dialog) {
            return Ok(());
        }
        let Some(state) = self
            .native_ids
            .get(&id)
            .and_then(|native| self.windows.get(native))
        else {
            return Ok(());
        };
        let parent = state
            .ownership
            .parent
            .and_then(|parent| self.windows.get(&parent))
            .map(|parent| &*parent.window);
        self.platform_services.style_dialog(parent, &state.window)
    }

    pub(crate) fn detach_from_parent(&mut self, id: WindowId) {
        let (Some(system), Some(native_id)) =
            (self.window_system, self.native_ids.get(&id).copied())
        else {
            return;
        };
        // The runtime has forgotten a window by the time it closes. Leaving
        // as a dialog also covers the others: a sheet ends, and hiding a
        // child window takes it from its parent.
        let kind = self
            .application
            .window_kind(id)
            .unwrap_or(WindowKind::Dialog);
        let Some(state) = self.windows.get(&native_id) else {
            return;
        };
        if let Some(parent) = state
            .ownership
            .parent
            .and_then(|parent| self.windows.get(&parent))
        {
            self.platform_services
                .detach_owned(system, &parent.window, &state.window, kind);
        }
        if let Some(state) = self.windows.get_mut(&native_id) {
            state.ownership.parent = None;
        }
    }

    /// Shows or hides a window the way its kind needs: a tooltip or popup
    /// must not take the focus, and a macOS dialog slides from its parent.
    pub(crate) fn set_native_visible(&self, id: WindowId, visible: bool) {
        let Some(state) = self
            .native_ids
            .get(&id)
            .and_then(|native| self.windows.get(native))
        else {
            return;
        };
        let parent = state
            .ownership
            .parent
            .and_then(|parent| self.windows.get(&parent));
        let (Some(system), Some(parent), Some(kind)) =
            (self.window_system, parent, self.application.window_kind(id))
        else {
            state.window.set_visible(visible);
            return;
        };
        if let Err(error) = self.platform_services.set_owned_visible(
            system,
            &parent.window,
            &state.window,
            kind,
            visible,
        ) {
            eprintln!("Incular could not show a window beside its parent: {error}");
        }
    }

    /// Shows a window that waited for its first frame, now or, if its
    /// content still has to size it, with a later frame.
    pub(crate) fn reveal_window(&mut self, id: WindowId, waited_long_enough: bool) {
        let Some(&native_id) = self.native_ids.get(&id) else {
            return;
        };
        let Some(state) = self.windows.get_mut(&native_id) else {
            return;
        };
        if state.reveal_deadline.is_none() || !(state.first_frame_ready || waited_long_enough) {
            return;
        }
        state.first_frame_ready = false;
        if !waited_long_enough && self.application.window_awaits_resize(id) {
            return;
        }
        state.reveal_deadline = None;
        self.place_before_first_show(id);
        self.set_native_visible(id, true);
        self.remember_satellite_offset(id);
        self.publish_window_state(id);
    }

    /// Puts a hidden window where it belongs. Its decorations and content
    /// size may only be known by now, so this repeats what creation tried.
    pub(crate) fn place_before_first_show(&mut self, id: WindowId) {
        if self.application.window_placement(id).is_some() {
            let Some(window) = self
                .native_ids
                .get(&id)
                .and_then(|native| self.windows.get(native))
                .map(|state| state.window.clone())
            else {
                return;
            };
            if let Some(size) = self.place_native_auxiliary(id, &window) {
                self.resize_window(id, size, window.scale_factor());
            }
            return;
        }
        // Flutter centers a dialog on its parent only when the dialog's size
        // is given. Its content-sized ones land wherever the system opens
        // windows, which serves nobody, so those are centered too.
        if self.application.window_kind(id) == Some(WindowKind::Dialog)
            && self.window_system != Some(NativeWindowSystem::Wayland)
            && let Some(window) = self.native_window(id)
            && let Some(parent) = self
                .native_parent(id)
                .and_then(|parent| self.windows.get(&parent))
            && !is_minimized(&parent.window)
            && let Some(parent) = frame(&parent.window)
        {
            let size = window.outer_size();
            let origin = centered_origin(parent, PhysicalSize::new(size.width, size.height));
            window.set_outer_position(PhysicalPosition::new(origin.x, origin.y));
        }
    }

    /// Where a window's outer origin is in its parent's client area.
    pub(crate) fn offset_from_parent(&self, id: WindowId, window: &Window) -> Option<Offset> {
        let parent = self.native_window(self.application.window_parent(id)?)?;
        if self.window_system == Some(NativeWindowSystem::Wayland) || is_minimized(parent) {
            return None;
        }
        satellite_offset(
            client_origin(parent)?,
            frame_origin(window)?,
            parent.scale_factor(),
        )
    }

    fn is_satellite(&self, id: WindowId) -> bool {
        self.application.window_kind(id) == Some(WindowKind::Satellite)
    }

    fn remember_satellite_offset(&mut self, id: WindowId) {
        if !self.is_satellite(id) {
            return;
        }
        let Some(&native_id) = self.native_ids.get(&id) else {
            return;
        };
        let offset = self
            .windows
            .get(&native_id)
            // Until it shows, its placement decides where it goes.
            .filter(|state| state.reveal_deadline.is_none())
            .and_then(|state| self.offset_from_parent(id, &state.window));
        if let (Some(offset), Some(state)) = (offset, self.windows.get_mut(&native_id)) {
            state.ownership.offset = Some(offset);
        }
    }

    /// The user, or the application, may have moved a satellite.
    pub(crate) fn note_satellite_moved(&mut self, id: WindowId) {
        let following = self
            .native_ids
            .get(&id)
            .and_then(|native| self.windows.get(native))
            .and_then(|state| state.ownership.followed_at)
            .is_some_and(|at| Instant::now().saturating_duration_since(at) < FOLLOW_SETTLE);
        if !following {
            self.remember_satellite_offset(id);
        }
    }

    /// Moves a satellite back to its place beside a parent that moved.
    pub(crate) fn follow_parent(&mut self, id: WindowId) {
        let Some(&native_id) = self.native_ids.get(&id) else {
            return;
        };
        let target = self
            .application
            .window_parent(id)
            .and_then(|parent| self.native_window(parent))
            .filter(|parent| !is_minimized(parent))
            .and_then(|parent| Some((client_origin(parent)?, parent.scale_factor())));
        let Some((origin, scale)) = target else {
            return;
        };
        let Some(state) = self.windows.get_mut(&native_id) else {
            return;
        };
        let Some(target) = state
            .ownership
            .offset
            .and_then(|offset| satellite_origin(origin, offset, scale))
        else {
            return;
        };
        // AppKit moves child windows along by itself.
        if frame_origin(&state.window) == Some(target) {
            return;
        }
        state.ownership.followed_at = Some(Instant::now());
        state
            .window
            .set_outer_position(PhysicalPosition::new(target.x, target.y));
    }

    pub(crate) fn apply_text_input_commands(&mut self, id: WindowId) {
        let commands = self.application.take_window_text_input_commands(id);
        if commands.is_empty() {
            return;
        }
        // The keyboard stays with the window a popup belongs to.
        let holder = self.application.text_input_window(id);
        let Some(target) = self.native_window(holder) else {
            return;
        };
        let delta = (holder != id)
            .then(|| {
                let editor = client_origin(self.native_window(id)?)?;
                satellite_offset(client_origin(target)?, editor, target.scale_factor())
            })
            .flatten()
            .unwrap_or(Offset::ZERO);
        for command in commands {
            let command = moved_text_input(command, delta);
            if !self
                .platform_services
                .apply_text_input_command(target, &command)
            {
                crate::winit_adapter::apply_text_input_command(target, &command);
            }
        }
    }
}
