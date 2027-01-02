use incular_core::{Offset, PointerDeviceKind, PointerPhase, PointerSampleMetadata};

/// Native device details that enrich a Winit pointer sample without changing
/// its logical contact identity or phase. This is used only when an OS adapter
/// can supply semantics Winit intentionally omits (for example Win32 pen kind,
/// tilt, and eraser state).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NativePointerSample {
    /// Backend-local opaque physical-device token when available. This must
    /// never contain a raw native handle. Shared desktop coordination remaps
    /// the token into the same process-local ID namespace used for Winit
    /// devices before a portable [`incular_core::InputEvent`] is emitted.
    /// `None` preserves the stable Winit device ID rather than manufacturing
    /// one.
    pub device: Option<u64>,
    pub kind: PointerDeviceKind,
    pub sample: PointerSampleMetadata,
    /// Native contact state when the device distinguishes hover from contact.
    /// `None` preserves the ordinary Winit touch semantics.
    pub in_contact: Option<bool>,
}

/// Portable metadata attached to one native pointer sample before its physical
/// position is normalized into logical window coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointerMetadata {
    pub pointer: u64,
    pub device: u64,
    pub kind: PointerDeviceKind,
    pub buttons: u32,
    pub button: Option<u32>,
    pub sample: PointerSampleMetadata,
    pub phase: PointerPhase,
}

/// Whether a positioned device enters or leaves hover tracking.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoverDeviceChange {
    Added,
    Removed,
}

/// Flutter-style device presence with an authoritative logical position.
/// This is not a native window enter/leave (which may have no position).
/// Hosts cancel any active contacts before removing the device.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HoverDeviceEvent {
    pub pointer: u64,
    pub device: u64,
    pub kind: PointerDeviceKind,
    pub position: Offset,
    pub change: HoverDeviceChange,
}

/// Native cursor grab policy for one window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum CursorGrabMode {
    /// Release any pointer confinement or lock owned by the window.
    #[default]
    None,
    /// Keep the pointer inside the window while preserving absolute motion.
    Confined,
    /// Lock the pointer for relative-motion style interaction.
    Locked,
}

/// Relative mouse motion while the host owns a confirmed pointer lock.
///
/// Deltas are raw native relative-motion units (+X right, +Y down), not
/// absolute positions or logical pixels. Device acceleration/resolution and
/// browser movement units can differ; applications choose their sensitivity.
/// A zero device ID means the backend cannot identify a distinct device.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RelativeMouseMotionEvent {
    pub device: u64,
    pub delta_x: f64,
    pub delta_y: f64,
}

impl RelativeMouseMotionEvent {
    /// Reject non-finite motion and empty packets at the input boundary.
    #[must_use]
    pub fn new(device: u64, delta_x: f64, delta_y: f64) -> Option<Self> {
        (delta_x.is_finite() && delta_y.is_finite() && (delta_x != 0.0 || delta_y != 0.0))
            .then_some(Self {
                device,
                delta_x,
                delta_y,
            })
    }
}

/// Finite logical cursor position relative to a window's client area.
///
/// The validated wrapper prevents NaN/infinity from reaching native APIs whose
/// integer/physical conversion behavior is platform-dependent.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LogicalWindowPosition {
    x: f64,
    y: f64,
}

impl LogicalWindowPosition {
    pub fn new(x: f64, y: f64) -> Result<Self, LogicalWindowPositionError> {
        if !x.is_finite() || !y.is_finite() {
            return Err(LogicalWindowPositionError);
        }
        Ok(Self { x, y })
    }

    #[must_use]
    pub const fn x(self) -> f64 {
        self.x
    }

    #[must_use]
    pub const fn y(self) -> f64 {
        self.y
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[error("logical window position must contain finite coordinates")]
pub struct LogicalWindowPositionError;
