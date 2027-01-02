//! A window's preferred animation cadence, separate from display capabilities.

/// A validated whole number of frames per second (1..=1000).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FrameRate(u16);

impl FrameRate {
    /// Rejects zero and rates that cannot represent a practical display cadence.
    pub const fn new(hz: u16) -> Result<Self, InvalidFrameRate> {
        if hz == 0 || hz > 1000 {
            Err(InvalidFrameRate)
        } else {
            Ok(Self(hz))
        }
    }

    #[must_use]
    pub const fn hz(self) -> u16 {
        self.0
    }
}

/// A frequency outside the supported 1..=1000 Hz range.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("frame rate must be between 1 and 1000 Hz")]
pub struct InvalidFrameRate;

/// A per-window animation preference. Urgent input, layout, resizing and
/// recovery can present immediately. Idle windows do not tick at this rate.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum FrameRatePreference {
    /// Let the platform choose, preserving its normal cadence.
    #[default]
    Automatic,
    /// Do not schedule continuous animation frames faster than this rate.
    AtMost(FrameRate),
    /// Request this rate from the native display scheduler and cap scheduled
    /// work at it. This is a preference, not a guarantee (hardware, power policy and load may
    /// override it). Hosts without a native rate request return Unsupported.
    Exactly(FrameRate),
}

impl FrameRatePreference {
    /// Whether this preference can be applied by a host with the given
    /// ability to request a native display cadence.
    #[must_use]
    pub const fn supported(self, exact_supported: bool) -> bool {
        !matches!(self, Self::Exactly(_)) || exact_supported
    }
}
