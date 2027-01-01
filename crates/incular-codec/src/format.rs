//! What a stream is compressed with, and how an encoder should do it.

use incular_platform::PhysicalSize;
use std::time::Duration;

/// How video is compressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum VideoCodec {
    /// AVC. Nearly everything plays it.
    H264,
    /// HEVC: about two thirds of the bytes of H.264, on newer devices.
    H265,
    Vp8,
    Vp9,
    /// The fewest bytes, on the newest devices.
    Av1,
}

/// How sound is compressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AudioCodec {
    /// AAC-LC. Nearly everything plays it.
    Aac,
    /// Good at few bytes and short delays, for calls.
    Opus,
    /// Only decoded.
    Mp3,
    /// Loses nothing. Only decoded.
    Flac,
}

/// Any codec, for [`can_decode`](crate::can_decode) and
/// [`can_encode`](crate::can_encode).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Codec {
    Video(VideoCodec),
    Audio(AudioCodec),
}

impl From<VideoCodec> for Codec {
    fn from(codec: VideoCodec) -> Self {
        Self::Video(codec)
    }
}

impl From<AudioCodec> for Codec {
    fn from(codec: AudioCodec) -> Self {
        Self::Audio(codec)
    }
}

/// What [`decode_video`](crate::decode_video) reads. A [`VideoCodec`] alone is
/// enough for streams that carry their own headers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VideoFormat {
    pub(crate) codec: VideoCodec,
    pub(crate) description: Option<Vec<u8>>,
}

impl VideoFormat {
    #[must_use]
    pub const fn new(codec: VideoCodec) -> Self {
        Self {
            codec,
            description: None,
        }
    }

    /// The headers that a file keeps beside its packets: the `avcC` or `hvcC`
    /// box of an MP4, or the `CodecPrivate` of a Matroska track. H.264 and
    /// H.265 packets start with their length then, and otherwise with a start
    /// code (Annex B). The other codecs do not need one.
    #[must_use]
    pub fn description(mut self, bytes: impl Into<Vec<u8>>) -> Self {
        self.description = Some(bytes.into());
        self
    }
}

impl From<VideoCodec> for VideoFormat {
    fn from(codec: VideoCodec) -> Self {
        Self::new(codec)
    }
}

/// What [`decode_audio`](crate::decode_audio) reads. An [`AudioCodec`] alone is
/// enough for streams that carry their own headers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioFormat {
    pub(crate) codec: AudioCodec,
    pub(crate) description: Option<Vec<u8>>,
}

impl AudioFormat {
    #[must_use]
    pub const fn new(codec: AudioCodec) -> Self {
        Self {
            codec,
            description: None,
        }
    }

    /// The headers that a file keeps beside its packets.
    ///
    /// - AAC: the `AudioSpecificConfig`. Without it each packet starts with an
    ///   ADTS header.
    /// - Opus: the `OpusHead`, needed for more than two channels.
    /// - FLAC: the start of the file up to the first frame. Always needed.
    #[must_use]
    pub fn description(mut self, bytes: impl Into<Vec<u8>>) -> Self {
        self.description = Some(bytes.into());
        self
    }
}

impl From<AudioCodec> for AudioFormat {
    fn from(codec: AudioCodec) -> Self {
        Self::new(codec)
    }
}

/// How [`encode_video`](crate::encode_video) compresses. A [`VideoCodec`] alone
/// takes the defaults.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VideoOptions {
    pub(crate) codec: VideoCodec,
    pub(crate) size: Option<PhysicalSize>,
    pub(crate) bitrate: Option<u32>,
    pub(crate) frame_rate: u32,
    pub(crate) key_frame_interval: Duration,
}

impl VideoOptions {
    #[must_use]
    pub const fn new(codec: VideoCodec) -> Self {
        Self {
            codec,
            size: None,
            bitrate: None,
            frame_rate: 30,
            key_frame_interval: Duration::from_secs(2),
        }
    }

    /// The width and height of the video in pixels: those of the first frame by
    /// default. Frames of another size are scaled to fit. An odd last row or
    /// column is cut off.
    #[must_use]
    pub const fn size(mut self, width: u32, height: u32) -> Self {
        self.size = Some(PhysicalSize::new(width, height));
        self
    }

    /// The bits a second to aim for. The default suits the size of the video.
    #[must_use]
    pub const fn bitrate(mut self, bits: u32) -> Self {
        self.bitrate = Some(bits);
        self
    }

    /// How many frames a second to expect: 30 by default. It only helps to
    /// spread the bits; the frames say themselves when they are.
    #[must_use]
    pub const fn frame_rate(mut self, frames: u32) -> Self {
        self.frame_rate = if frames == 0 { 1 } else { frames };
        self
    }

    /// The longest time between two key frames, which are where a viewer can
    /// start: 2 seconds by default.
    #[must_use]
    pub const fn key_frame_interval(mut self, time: Duration) -> Self {
        self.key_frame_interval = time;
        self
    }
}

impl From<VideoCodec> for VideoOptions {
    fn from(codec: VideoCodec) -> Self {
        Self::new(codec)
    }
}

/// How [`encode_audio`](crate::encode_audio) compresses. An [`AudioCodec`] alone
/// takes the defaults.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioOptions {
    pub(crate) codec: AudioCodec,
    pub(crate) bitrate: Option<u32>,
}

impl AudioOptions {
    #[must_use]
    pub const fn new(codec: AudioCodec) -> Self {
        Self {
            codec,
            bitrate: None,
        }
    }

    /// The bits a second to aim for: 64000 a channel by default.
    #[must_use]
    pub const fn bitrate(mut self, bits: u32) -> Self {
        self.bitrate = Some(bits);
        self
    }
}

impl From<AudioCodec> for AudioOptions {
    fn from(codec: AudioCodec) -> Self {
        Self::new(codec)
    }
}
