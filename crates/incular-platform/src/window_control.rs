//! Portable window-control values shared by runtime and native adapters.

use crate::{DisplayId, Fullscreen, PhysicalScreenPosition, PhysicalSize};
use incular_core::Size;
use std::{fmt, sync::Arc};

/// Portable z-level hints for a desktop top-level window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum WindowLevel {
    #[default]
    Normal,
    AlwaysOnTop,
}

/// What a top-level window is for, Flutter's window controller classes
/// (`WindowController`, `DialogWindowController`, `TooltipWindowController`,
/// `PopupWindowController` and `SatelliteWindowController`). Hosts style
/// and focus each kind natively.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum WindowKind {
    /// An ordinary application window.
    #[default]
    Regular,
    /// A dialog. With a parent it is modal: the parent and the parent's
    /// other windows take no input until it closes. Without one it is an
    /// ordinary window that cannot be maximized.
    Dialog,
    /// A borderless, non-activating window that floats above its parent.
    /// It never takes keyboard focus, so it never reports activation. It
    /// closes when its parent is resized or deactivated.
    Tooltip,
    /// A borderless transient window such as a menu. The keyboard reaches it
    /// while the window it belongs to is active and something inside it has
    /// focus. It closes when another window becomes active.
    Popup,
    /// A tool window such as a palette. Its placement applies once, when it
    /// is first shown; it then follows its parent, at whatever offset the
    /// user leaves it.
    Satellite,
}

impl WindowKind {
    /// Whether a window of this kind can become the active window.
    #[must_use]
    pub const fn can_activate(self) -> bool {
        !matches!(self, Self::Tooltip)
    }

    /// Whether a window of this kind only exists beside a parent window.
    #[must_use]
    pub const fn needs_parent(self) -> bool {
        matches!(self, Self::Tooltip | Self::Popup | Self::Satellite)
    }

    /// Whether the window belongs to its parent's activation instead of
    /// having its own, as tooltips and popups do.
    #[must_use]
    pub const fn is_transient(self) -> bool {
        matches!(self, Self::Tooltip | Self::Popup)
    }
}

/// Strength of a desktop user-attention request.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum UserAttentionType {
    #[default]
    Informational,
    Critical,
}

/// Validated RGBA8 window-icon pixels.
///
/// The byte storage is shared so cloning `WindowOptions`, requests, and retained
/// state does not duplicate image data. Platform adapters create their native
/// icon object only at the native boundary.
#[derive(Clone, PartialEq, Eq)]
pub struct WindowIcon {
    rgba: Arc<[u8]>,
    width: u32,
    height: u32,
}

impl WindowIcon {
    pub fn from_rgba(
        rgba: impl Into<Vec<u8>>,
        width: u32,
        height: u32,
    ) -> Result<Self, WindowIconError> {
        let rgba = rgba.into();
        if width == 0 || height == 0 {
            return Err(WindowIconError::ZeroDimension);
        }
        let pixels = usize::try_from(width)
            .ok()
            .and_then(|width| {
                usize::try_from(height)
                    .ok()
                    .and_then(|height| width.checked_mul(height))
            })
            .and_then(|pixels| pixels.checked_mul(4))
            .ok_or(WindowIconError::DimensionsOverflow)?;
        if rgba.len() != pixels {
            return Err(WindowIconError::InvalidByteCount {
                expected: pixels,
                actual: rgba.len(),
            });
        }
        Ok(Self {
            rgba: rgba.into(),
            width,
            height,
        })
    }

    #[must_use]
    pub fn rgba(&self) -> &[u8] {
        &self.rgba
    }

    #[must_use]
    pub const fn width(&self) -> u32 {
        self.width
    }

    #[must_use]
    pub const fn height(&self) -> u32 {
        self.height
    }
}

impl fmt::Debug for WindowIcon {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("WindowIcon")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("rgba_bytes", &self.rgba.len())
            .finish()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum WindowIconError {
    #[error("window icon dimensions must be non-zero")]
    ZeroDimension,
    #[error("window icon dimensions overflow addressable memory")]
    DimensionsOverflow,
    #[error("window icon RGBA byte count is {actual}, expected {expected}")]
    InvalidByteCount { expected: usize, actual: usize },
}

/// Validated dynamic logical-size constraints for a native window.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LogicalSizeLimits {
    minimum: Option<Size>,
    maximum: Option<Size>,
}

impl LogicalSizeLimits {
    pub fn new(
        minimum: Option<Size>,
        maximum: Option<Size>,
    ) -> Result<Self, LogicalSizeLimitsError> {
        if minimum.is_some_and(|size| !is_positive_size(size)) {
            return Err(LogicalSizeLimitsError::InvalidMinimum);
        }
        if maximum.is_some_and(|size| !is_positive_size(size)) {
            return Err(LogicalSizeLimitsError::InvalidMaximum);
        }
        if let (Some(minimum), Some(maximum)) = (minimum, maximum)
            && (minimum.width > maximum.width || minimum.height > maximum.height)
        {
            return Err(LogicalSizeLimitsError::MinimumExceedsMaximum);
        }
        Ok(Self { minimum, maximum })
    }

    #[must_use]
    pub const fn minimum(self) -> Option<Size> {
        self.minimum
    }

    #[must_use]
    pub const fn maximum(self) -> Option<Size> {
        self.maximum
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum LogicalSizeLimitsError {
    #[error("minimum logical size must be finite and positive")]
    InvalidMinimum,
    #[error("maximum logical size must be finite and positive")]
    InvalidMaximum,
    #[error("minimum logical size cannot exceed maximum logical size")]
    MinimumExceedsMaximum,
}

/// Application-requested mutable top-level state.
///
/// This is intentionally distinct from [`WindowObservedState`]. A setter only
/// changes requested state; the native backend publishes what the OS actually
/// reports separately.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindowRequestedState {
    pub visible: bool,
    pub minimized: bool,
    pub maximized: bool,
    pub fullscreen: Option<Fullscreen>,
    pub resizable: bool,
    pub decorations: bool,
    pub size_limits: LogicalSizeLimits,
    pub level: WindowLevel,
}

/// Native state that can be queried reliably by the active backend.
///
/// `None` means the backend/session does not expose that observation; it does
/// not mean false.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WindowObservedState {
    pub visible: Option<bool>,
    pub minimized: Option<bool>,
    pub maximized: Option<bool>,
    pub fullscreen: Option<bool>,
    pub resizable: Option<bool>,
    pub decorations: Option<bool>,
    pub outer_position: Option<PhysicalScreenPosition>,
    pub outer_size: Option<PhysicalSize>,
    /// The window's top-left corner in its parent's client area, in logical
    /// pixels. `None` without a parent or where the window system does not
    /// tell positions.
    pub offset_from_parent: Option<incular_core::Offset>,
    /// The same for the top-left corner of the window's own client area,
    /// inside its decorations.
    pub client_offset_from_parent: Option<incular_core::Offset>,
    pub current_display: Option<DisplayId>,
}

const fn is_positive_size(size: Size) -> bool {
    size.width.is_finite() && size.height.is_finite() && size.width > 0.0 && size.height > 0.0
}
