//! What goes in and out besides frames: compressed packets and sound.

use incular_platform::device::DeviceError;
use std::{fmt, sync::Arc, time::Duration};

/// One compressed frame, or a short piece of compressed sound. Clones share the
/// bytes.
#[derive(Clone, PartialEq, Eq)]
pub struct Packet {
    data: Arc<[u8]>,
    timestamp: Duration,
    is_key: bool,
}

impl Packet {
    /// A packet as it came from a file or the network, for a decoder.
    /// `timestamp` is when to show it, which the decoded frame gets.
    #[must_use]
    pub fn new(data: impl Into<Arc<[u8]>>, timestamp: Duration) -> Self {
        Self {
            data: data.into(),
            timestamp,
            is_key: false,
        }
    }

    pub(crate) const fn with_key(mut self, is_key: bool) -> Self {
        self.is_key = is_key;
        self
    }

    pub(crate) fn with_data(mut self, data: impl Into<Arc<[u8]>>) -> Self {
        self.data = data.into();
        self
    }

    /// The bytes. See [`encode_video`](crate::encode_video) and
    /// [`encode_audio`](crate::encode_audio) for their form.
    #[must_use]
    pub fn data(&self) -> &[u8] {
        &self.data
    }

    #[must_use]
    pub const fn timestamp(&self) -> Duration {
        self.timestamp
    }

    /// Whether a viewer can start here. Encoders tell; it is `false` for a
    /// packet of your own, and decoders find out for themselves.
    #[must_use]
    pub const fn is_key(&self) -> bool {
        self.is_key
    }
}

impl fmt::Debug for Packet {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Packet")
            .field("bytes", &self.data.len())
            .field("timestamp", &self.timestamp)
            .field("is_key", &self.is_key)
            .finish()
    }
}

/// A piece of sound: samples from -1 to 1, those of all channels for one moment
/// next to each other.
#[derive(Clone, PartialEq)]
pub struct AudioBuffer {
    samples: Vec<f32>,
    sample_rate: u32,
    channels: u16,
    timestamp: Duration,
}

impl AudioBuffer {
    /// `None` if there is no channel or no sample rate, or if some channel has
    /// more samples than another.
    #[must_use]
    pub fn new(samples: impl Into<Vec<f32>>, sample_rate: u32, channels: u16) -> Option<Self> {
        let samples = samples.into();
        let is_whole =
            channels > 0 && sample_rate > 0 && samples.len().is_multiple_of(channels.into());
        is_whole.then_some(Self {
            samples,
            sample_rate,
            channels,
            timestamp: Duration::ZERO,
        })
    }

    /// When it is to be heard.
    #[must_use]
    pub const fn with_timestamp(mut self, timestamp: Duration) -> Self {
        self.timestamp = timestamp;
        self
    }

    #[must_use]
    pub fn samples(&self) -> &[f32] {
        &self.samples
    }

    #[must_use]
    pub fn into_samples(self) -> Vec<f32> {
        self.samples
    }

    /// Samples a second in each channel.
    #[must_use]
    pub const fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    #[must_use]
    pub const fn channels(&self) -> u16 {
        self.channels
    }

    #[must_use]
    pub const fn timestamp(&self) -> Duration {
        self.timestamp
    }

    /// How long it lasts.
    #[must_use]
    pub fn duration(&self) -> Duration {
        let moments = self.samples.len() as u64 / u64::from(self.channels);
        Duration::from_nanos(moments * 1_000_000_000 / u64::from(self.sample_rate))
    }
}

impl fmt::Debug for AudioBuffer {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AudioBuffer")
            .field("samples", &self.samples.len())
            .field("sample_rate", &self.sample_rate)
            .field("channels", &self.channels)
            .field("timestamp", &self.timestamp)
            .finish()
    }
}

/// What the items of a stream may be: a `T`, or a `Result` with one, as
/// [`DeviceEvents`](incular_platform::device::DeviceEvents) and the streams of
/// this module have it. An error ends the work and comes out at the other end.
pub trait Feed<T> {
    /// # Errors
    ///
    /// The stream it came from failed.
    fn feed(self) -> Result<T, DeviceError>;
}

impl<T> Feed<T> for T {
    fn feed(self) -> Result<T, DeviceError> {
        Ok(self)
    }
}

impl<T> Feed<T> for Result<T, DeviceError> {
    fn feed(self) -> Self {
        self
    }
}
