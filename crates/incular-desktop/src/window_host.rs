//! Native per-window ownership. Raw-handle users precede the retained window.
use crate::{
    environment::DesktopEnvironmentProvider, external_drag::ExternalFileDragState,
    input::WindowInputState, pointer::NativeCursorCoordinator,
};
use accesskit_winit::Adapter as AccessKitAdapter;
use incular_accessibility::{AccessKitProjection, MobileAccessibilityProjection};
use incular_host::HostSurface;
use incular_platform::{NoopContentSensitivityBackend, WindowId};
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
    pub(crate) surface: HostSurface,
    pub(crate) input: WindowInputState,
    pub(crate) native_cursor: NativeCursorCoordinator,
    pub(crate) environment: DesktopEnvironmentProvider,
    pub(crate) external_file_drag: ExternalFileDragState,
    pub(crate) accessibility: NativeAccessibilityState,
    pub(crate) content_sensitivity: NoopContentSensitivityBackend,
    /// Runtime stats of frames queued on the compositor thread, oldest
    /// first, recorded to DevTools as each one settles.
    #[cfg(feature = "devtools")]
    pub(crate) pending_frames: std::collections::VecDeque<incular_runtime::FrameStats>,
    /// Must outlive every field that was created from this window's raw
    /// handles. Struct fields drop in declaration order, so keep it last.
    pub(crate) window: Arc<Window>,
}

impl NativeWindowState {
    /// Whether the platform currently keeps this window's pixels off screen,
    /// so frames wait until it is restored. An occluded window still
    /// presents its first frame, as Flutter's warm-up frame does: a window
    /// opened behind a lock screen or screen saver, or captured by the
    /// window server, must not stay empty until it is uncovered.
    pub(crate) fn presentation_suppressed(&self) -> bool {
        self.window
            .is_minimized()
            .is_some_and(|minimized| minimized)
            || (self.environment.is_occluded() && self.surface.has_presented())
    }
}
