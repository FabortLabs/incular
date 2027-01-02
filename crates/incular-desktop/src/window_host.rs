//! Native per-window ownership. Raw-handle users precede the retained window.
use crate::{
    environment::DesktopEnvironmentProvider, external_drag::ExternalFileDragState,
    input::WindowInputState, pointer::NativeCursorCoordinator,
};
use accesskit_winit::Adapter as AccessKitAdapter;
use incular_accessibility::{AccessKitProjection, MobileAccessibilityProjection};
use incular_host::HostSurface;
use incular_platform::WindowId;
use incular_runtime::{Application, SemanticsHandle};
use std::sync::Arc;
use winit::window::Window;
/// One AccessKit adapter/projection pair belongs to exactly one native window.
/// The projection is pure retained-tree state; `Adapter` owns the OS bridge.
pub(crate) struct NativeAccessibilityState {
    pub(crate) adapter: AccessKitAdapter,
    pub(crate) projection: AccessKitProjection,
    pub(crate) active: bool,
    pub(crate) service: ServiceAccessibility,
}

/// The platform service (e.g. a browser page) and AccessKit are independent
/// consumers of the same retained semantics. One must not deactivate the
/// tree on behalf of the other.
#[derive(Default)]
pub(crate) struct ServiceAccessibility {
    projection: MobileAccessibilityProjection,
    demand: Option<SemanticsHandle>,
}

impl ServiceAccessibility {
    /// Returns true only when a new consumer needs its initial snapshot.
    pub(crate) fn activate(&mut self, application: &mut Application, id: WindowId) -> bool {
        if self.demand.is_some() {
            return false;
        }
        let Some(demand) = application.ensure_semantics(id) else {
            return false;
        };
        self.projection.activate();
        self.demand = Some(demand);
        true
    }

    pub(crate) fn projection(&mut self) -> Option<&mut MobileAccessibilityProjection> {
        self.demand.as_ref().map(|_| &mut self.projection)
    }
}
pub(crate) struct NativeWindowState {
    /// Requested visibility, even on platforms without a visibility query.
    pub(crate) presentation_visible: bool,
    /// Whether the runtime knows how far popups may reach from this window.
    /// Asking the system takes several calls, so after the first frame only
    /// a move, a resize or a change of the displays asks again.
    pub(crate) transient_bounds_published: bool,
    pub(crate) surface: HostSurface,
    /// When this window, out of sight, gives back its GPU caches.
    pub(crate) hidden_trim: incular_host::HiddenTrim,
    pub(crate) frame_pacer: incular_host::FramePacer,
    /// The error of the last frame, when it failed; it is reported once.
    pub(crate) last_frame_error: Option<String>,
    /// With `background_color`, what the next renderer needs to know if this
    /// one's GPU device is lost.
    pub(crate) transparency_mode: incular_config::TransparencyMode,
    pub(crate) background_color: incular_core::Color,
    /// What this window last showed beside popups in windows of their own;
    /// empty while it has none.
    pub(crate) scene_beside_popups: incular_rendering::DisplayList,
    pub(crate) input: WindowInputState,
    pub(crate) native_cursor: NativeCursorCoordinator,
    pub(crate) environment: DesktopEnvironmentProvider,
    pub(crate) external_file_drag: ExternalFileDragState,
    pub(crate) accessibility: NativeAccessibilityState,
    pub(crate) protection: crate::content_protection::ContentProtection,
    /// Runtime stats of frames queued on the compositor thread, oldest
    /// first, recorded to DevTools as each one settles.
    #[cfg(feature = "devtools")]
    pub(crate) pending_frames: std::collections::VecDeque<incular_runtime::FrameStats>,
    /// Set while a window that should be visible stays hidden until its
    /// first frame, as Flutter's Windows and Linux runners do; the deadline
    /// shows it anyway if that frame never comes.
    pub(crate) reveal_deadline: Option<incular_core::time::Instant>,
    /// A frame reached the surface since the host last tried to show it.
    pub(crate) first_frame_ready: bool,
    /// The window system reported a change that the window itself only
    /// answers for once the event is over.
    pub(crate) state_outdated: bool,
    pub(crate) ownership: crate::owned_windows::Ownership,
    /// Must outlive every field that was created from this window's raw
    /// handles. Struct fields drop in declaration order, so keep it last.
    pub(crate) window: Arc<Window>,
}
