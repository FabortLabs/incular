//! The video and audio encoders and decoders of the system, with the same calls
//! on every platform.
//!
//! All four are streams that read another stream, so they plug into each other
//! and into whatever else has frames, packets or sound:
//!
//! | | reads | gives |
//! | --- | --- | --- |
//! | [`decode_video`] | [`Packet`]s | [`VideoFrame`](incular_video::VideoFrame)s |
//! | [`encode_video`] | [`VideoFrame`](incular_video::VideoFrame)s | [`Packet`]s |
//! | [`decode_audio`] | [`Packet`]s | [`AudioBuffer`]s |
//! | [`encode_audio`] | [`AudioBuffer`]s | [`Packet`]s |
//!
//! ```
//! use incular_codec::{self as codec, VideoCodec};
//! use incular_platform::device::{DeviceError, DeviceEvents};
//! use incular_video::VideoFrame;
//!
//! /// The camera's `frames()` as an H.264 file that players open.
//! async fn film(frames: DeviceEvents<VideoFrame>) -> Result<Vec<u8>, DeviceError> {
//!     let mut packets = codec::encode_video(VideoCodec::H264, frames);
//!     let mut file = Vec::new();
//!     while let Some(packet) = packets.try_next().await? {
//!         file.extend_from_slice(packet.data());
//!     }
//!     Ok(file)
//! }
//! ```
//!
//! A stream does its work while it is read: it takes no more from its input than
//! the codec has room for, and dropping it stops everything. It needs no context
//! and may be read on any thread.
//!
//! Which codecs there are depends on the system and the device, so ask
//! [`can_decode`] and [`can_encode`]. A test installs [`TestCodecs`] in their
//! place.
//!
//! To play a file or an address, use the video player instead. It needs none of
//! this.

mod audio;
mod bitstream;
mod format;
mod packet;
#[allow(dead_code, reason = "browsers convert frames themselves")]
mod picture;
mod pipe;
mod port;
mod request;
mod sound;
mod stream;
#[cfg_attr(target_os = "android", path = "android/mod.rs")]
#[cfg_attr(any(target_os = "ios", target_os = "macos"), path = "apple/mod.rs")]
#[cfg_attr(target_os = "linux", path = "linux/mod.rs")]
#[cfg_attr(target_os = "windows", path = "windows/mod.rs")]
#[cfg_attr(target_arch = "wasm32", path = "web/mod.rs")]
#[cfg_attr(
    not(any(
        target_os = "android",
        target_os = "ios",
        target_os = "macos",
        target_os = "linux",
        target_os = "windows",
        target_arch = "wasm32"
    )),
    path = "unsupported.rs"
)]
mod system;
mod test_codecs;
mod video;
#[cfg(any(
    target_os = "android",
    target_os = "ios",
    target_os = "linux",
    target_os = "macos",
    target_os = "windows"
))]
mod worker;

#[cfg(test)]
#[path = "../tests/unit/mod.rs"]
mod tests;

pub use audio::{AudioDecoder, AudioEncoder, decode_audio, encode_audio};
pub use format::{
    AudioCodec, AudioFormat, AudioOptions, Codec, VideoCodec, VideoFormat, VideoOptions,
};
pub use packet::{AudioBuffer, Feed, Packet};
pub use request::{CodecRequest, fake};
pub use stream::{FromIter, from_iter};
pub use test_codecs::TestCodecs;
pub use video::{VideoDecoder, VideoEncoder, decode_video, encode_video};

use incular_platform::{
    CapabilitySupport,
    device::{DeviceError, DeviceFuture},
};
use request::{HOST, Kind, installed};

/// Whether this platform has codecs at all. A browser without WebCodecs does
/// not. Asks nothing of the device; [`can_decode`] and [`can_encode`] do.
#[must_use]
pub fn capabilities() -> CodecCapabilities {
    CodecCapabilities {
        codecs: system::is_supported(),
    }
}

/// What the platform can do, whichever codecs this device has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct CodecCapabilities {
    /// Encoding and decoding, of video and of sound.
    pub codecs: CapabilitySupport,
}

/// Whether the system can decode `codec`, a [`VideoCodec`] or an
/// [`AudioCodec`], for a usual size and sample rate. A very large video, or an
/// unusual profile, may still end with [`DeviceError::Unsupported`].
pub fn can_decode(codec: impl Into<Codec>) -> DeviceFuture<bool> {
    installed();
    HOST.ask(|reply| CodecRequest(Kind::CanDecode(codec.into(), reply)))
}

/// Whether the system can encode `codec`, a [`VideoCodec`] or an
/// [`AudioCodec`], for a usual size and sample rate. A very large video, or an
/// unusual sample rate, may still end with [`DeviceError::Unsupported`].
pub fn can_encode(codec: impl Into<Codec>) -> DeviceFuture<bool> {
    installed();
    HOST.ask(|reply| CodecRequest(Kind::CanEncode(codec.into(), reply)))
}

/// An error that the system has no number for.
pub(crate) fn failure(message: impl Into<String>) -> DeviceError {
    DeviceError::Platform {
        code: 0,
        message: message.into(),
    }
}
