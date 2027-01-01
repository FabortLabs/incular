//! A stretch of sound.

use crate::Sound;
use std::{fmt, sync::Arc, time::Duration};

/// How many frames of `sample_rate` last `time`.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a count that fits in memory"
)]
pub(crate) fn frames_in(time: Duration, sample_rate: u32) -> usize {
    (time.as_secs_f64() * f64::from(sample_rate)).round() as usize
}

pub(crate) fn duration_of(frames: u64, sample_rate: u32) -> Duration {
    let rate = u64::from(sample_rate.max(1));
    let nanos = (frames % rate) * 1_000_000_000 / rate;
    Duration::new(frames / rate, u32::try_from(nanos).unwrap_or(0))
}

/// Uncompressed sound: `f32` samples from -1 to 1. With two channels, the left
/// and the right take turns. Clones share the memory.
#[derive(Clone, PartialEq)]
pub struct AudioSamples {
    samples: Arc<[f32]>,
    sample_rate: u32,
    channels: u16,
    start: Duration,
}

impl AudioSamples {
    /// Drops what is left over behind the last whole frame. A rate or a number
    /// of channels of 0 counts as 1.
    #[must_use]
    pub fn new(sample_rate: u32, channels: u16, samples: impl Into<Vec<f32>>) -> Self {
        let channels = channels.max(1);
        let mut samples = samples.into();
        samples.truncate(samples.len() - samples.len() % usize::from(channels));
        Self {
            samples: samples.into(),
            sample_rate: sample_rate.max(1),
            channels,
            start: Duration::ZERO,
        }
    }

    /// From whole numbers of 16 bits, as most files and codecs have them.
    #[must_use]
    pub fn from_i16(sample_rate: u32, channels: u16, samples: &[i16]) -> Self {
        let samples = samples.iter().map(|sample| f32::from(*sample) / 32_768.);
        Self::new(sample_rate, channels, samples.collect::<Vec<_>>())
    }

    pub(crate) const fn starting_at(mut self, start: Duration) -> Self {
        self.start = start;
        self
    }

    #[must_use]
    pub fn samples(&self) -> &[f32] {
        &self.samples
    }

    /// As whole numbers of 16 bits. What is too loud is cut.
    #[must_use]
    #[expect(clippy::cast_possible_truncation, reason = "`as` stops at the limits")]
    pub fn to_i16(&self) -> Vec<i16> {
        let samples = self.samples.iter();
        samples
            .map(|sample| (sample * 32_768.).round() as i16)
            .collect()
    }

    /// Frames in a second. A frame has one sample for each channel.
    #[must_use]
    pub const fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    #[must_use]
    pub const fn channels(&self) -> u16 {
        self.channels
    }

    #[must_use]
    pub fn frame_count(&self) -> usize {
        self.samples.len() / usize::from(self.channels)
    }

    #[must_use]
    pub fn duration(&self) -> Duration {
        duration_of(self.frame_count() as u64, self.sample_rate)
    }

    /// When the first sample was recorded, counted from the start of the
    /// microphone.
    #[must_use]
    pub const fn start(&self) -> Duration {
        self.start
    }

    /// How loud it is on average, from 0 to 1: the root of the mean square.
    #[must_use]
    pub fn level(&self) -> f32 {
        level(&self.samples)
    }

    /// Plays this once, then ends, for [`play`](crate::play). The system plays
    /// at the rate of [`PlayOptions`](crate::PlayOptions), and samples of
    /// another rate are stretched to it.
    ///
    /// ```
    /// # use incular_audio::{self as audio, AudioSamples, Playback};
    /// # use incular_platform::device::DeviceError;
    /// async fn replay(recorded: &AudioSamples) -> Result<Playback, DeviceError> {
    ///     audio::play(recorded.source()).await
    /// }
    /// ```
    pub fn source(&self) -> impl FnMut(&mut Sound<'_>) + Send + use<> {
        let from = self.clone();
        let channels = usize::from(from.channels);
        let frame_count = from.frame_count();
        let mut next = 0_u64;
        move |sound: &mut Sound<'_>| {
            let step = f64::from(from.sample_rate) / f64::from(sound.sample_rate());
            for index in 0..sound.frame_count() {
                #[expect(clippy::cast_precision_loss, reason = "exact for years of sound")]
                let place = next as f64 * step;
                #[expect(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    reason = "the frame before, and how far behind it"
                )]
                let (frame, part) = (place as usize, place.fract() as f32);
                if frame >= frame_count {
                    sound.end(index);
                    return;
                }
                let at = |frame: usize, channel: usize| {
                    let frame = frame.min(frame_count - 1);
                    from.samples[frame * channels + channel]
                };
                let mixed = |channel: usize| {
                    let (this, that) = (at(frame, channel), at(frame + 1, channel));
                    this + (that - this) * part
                };
                let out = sound.frame(index);
                if out.len() == 1 && channels > 1 {
                    #[expect(clippy::cast_precision_loss, reason = "a few channels")]
                    let count = channels as f32;
                    out[0] = (0..channels).map(mixed).sum::<f32>() / count;
                } else {
                    for (channel, sample) in out.iter_mut().enumerate() {
                        *sample = mixed(channel.min(channels - 1));
                    }
                }
                next += 1;
            }
        }
    }
}

pub(crate) fn level(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.;
    }
    #[expect(clippy::cast_precision_loss, reason = "an average")]
    let count = samples.len() as f32;
    let square: f32 = samples.iter().map(|sample| sample * sample).sum();
    (square / count).sqrt().min(1.)
}

impl fmt::Debug for AudioSamples {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AudioSamples")
            .field("duration", &self.duration())
            .field("sample_rate", &self.sample_rate)
            .field("channels", &self.channels)
            .finish_non_exhaustive()
    }
}
