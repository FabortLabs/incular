//! What to capture, and how.

use incular_platform::PhysicalSize;

/// One display of the device.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct DisplayInfo {
    id: String,
    name: String,
    size: PhysicalSize,
}

impl DisplayInfo {
    /// For a [`TestScreen`](crate::TestScreen).
    #[must_use]
    pub fn new(id: impl Into<String>, name: impl Into<String>, size: PhysicalSize) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            size,
        }
    }

    /// Names the display for [`CaptureOptions::display`], for as long as it
    /// stays connected.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }

    /// What to call it in a menu.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Its width and height in pixels.
    #[must_use]
    pub const fn size(&self) -> PhysicalSize {
        self.size
    }
}

/// How [`start_with`](crate::start_with) captures.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaptureOptions {
    pub(crate) display: Option<String>,
    pub(crate) has_pointer: bool,
    pub(crate) frame_rate: u32,
}

impl CaptureOptions {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            display: None,
            has_pointer: true,
            frame_rate: 30,
        }
    }

    /// Captures the display with this [`DisplayInfo::id`] without a dialog,
    /// where [`choose_display`](crate::ScreenCaptureCapabilities::choose_display)
    /// allows that. macOS then wants the
    /// [permission](incular_platform::permissions::Permission::ScreenCapture)
    /// to capture the screen. The answer is
    /// [`Unavailable`](incular_platform::device::DeviceError::Unavailable) if
    /// there is no such display.
    #[must_use]
    pub fn display(mut self, id: impl Into<String>) -> Self {
        self.display = Some(id.into());
        self
    }

    /// Leaves the mouse pointer out of the picture.
    #[must_use]
    pub const fn without_pointer(mut self) -> Self {
        self.has_pointer = false;
        self
    }

    /// The most frames a second to take: 30 by default. A screen on which
    /// nothing moves makes fewer, or none after the first.
    #[must_use]
    pub const fn frame_rate(mut self, frames: u32) -> Self {
        self.frame_rate = if frames == 0 { 1 } else { frames };
        self
    }

    /// The least time between two frames.
    #[cfg(not(target_arch = "wasm32"))]
    #[allow(dead_code, reason = "some systems take the rate itself")]
    pub(crate) fn interval(&self) -> std::time::Duration {
        std::time::Duration::from_secs(1) / self.frame_rate
    }
}

impl Default for CaptureOptions {
    fn default() -> Self {
        Self::new()
    }
}
