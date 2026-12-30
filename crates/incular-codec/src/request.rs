//! What an application asks of the system, or of a test.

use crate::{
    AudioBuffer, Codec, Packet,
    audio::EncodedAudio,
    pipe::BoxedEngine,
    port::Outlet,
    sound::Sound,
    system,
    video::{DecodedVideo, EncodedVideo, Picture},
};
use incular_platform::device::{DeviceError, DeviceHost, DeviceReply, FakeHost};
use incular_video::VideoFrame;
use std::{fmt, sync::Once};

type Opening<I> = DeviceReply<BoxedEngine<I>>;

/// A question whether there is a codec, or a stream that starts, for a
/// [`fake`].
pub struct CodecRequest(pub(crate) Kind);

pub(crate) enum Kind {
    CanDecode(Codec, DeviceReply<bool>),
    CanEncode(Codec, DeviceReply<bool>),
    DecodeVideo(DecodedVideo, Outlet<VideoFrame>, Opening<Packet>),
    EncodeVideo(EncodedVideo, Outlet<Packet>, Opening<Picture>),
    DecodeAudio(Sound, Outlet<AudioBuffer>, Opening<Packet>),
    EncodeAudio(EncodedAudio, Outlet<Packet>, Opening<AudioBuffer>),
}

impl CodecRequest {
    /// Which codec it is about.
    #[must_use]
    pub fn codec(&self) -> Codec {
        match &self.0 {
            Kind::CanDecode(codec, _) | Kind::CanEncode(codec, _) => *codec,
            Kind::DecodeVideo(video, ..) => video.codec.into(),
            Kind::EncodeVideo(video, ..) => video.codec.into(),
            Kind::DecodeAudio(sound, ..) => sound.codec.into(),
            Kind::EncodeAudio(sound, ..) => sound.codec.into(),
        }
    }

    /// Whether it is about an encoder, and not a decoder.
    #[must_use]
    pub const fn is_encoder(&self) -> bool {
        matches!(
            self.0,
            Kind::CanEncode(..) | Kind::EncodeVideo(..) | Kind::EncodeAudio(..)
        )
    }

    /// Answers with `error`.
    pub fn fail(self, error: DeviceError) {
        match self.0 {
            Kind::CanDecode(_, reply) | Kind::CanEncode(_, reply) => reply.send(Err(error)),
            Kind::DecodeVideo(.., reply) => reply.send(Err(error)),
            Kind::EncodeVideo(.., reply) => reply.send(Err(error)),
            Kind::DecodeAudio(.., reply) => reply.send(Err(error)),
            Kind::EncodeAudio(.., reply) => reply.send(Err(error)),
        }
    }
}

impl fmt::Debug for CodecRequest {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CodecRequest")
            .field("codec", &self.codec())
            .field("is_encoder", &self.is_encoder())
            .finish()
    }
}

pub(crate) static HOST: DeviceHost<CodecRequest> = DeviceHost::new();

/// Lets the system answer, unless a test does.
pub(crate) fn installed() {
    static INSTALLED: Once = Once::new();
    INSTALLED.call_once(|| {
        HOST.install(|request| match request.0 {
            Kind::CanDecode(codec, reply) => system::can_decode(codec, reply),
            Kind::CanEncode(codec, reply) => system::can_encode(codec, reply),
            Kind::DecodeVideo(video, outlet, reply) => system::decode_video(video, outlet, reply),
            Kind::EncodeVideo(video, outlet, reply) => system::encode_video(video, outlet, reply),
            Kind::DecodeAudio(sound, outlet, reply) => system::decode_audio(sound, outlet, reply),
            Kind::EncodeAudio(sound, outlet, reply) => system::encode_audio(sound, outlet, reply),
        });
    });
}

/// Lets `handler` answer in place of the system until the result is dropped, for
/// tests of what goes wrong. A [`TestCodecs`](crate::TestCodecs) is the way to
/// codecs that work.
///
/// ```
/// use incular_codec as codec;
/// use incular_platform::device::DeviceError;
///
/// let _no_codec = codec::fake(|request| request.fail(DeviceError::Unsupported));
/// ```
///
/// See [`DeviceHost::fake`] for tests that run at the same time.
pub fn fake(handler: impl Fn(CodecRequest) + Send + Sync + 'static) -> FakeHost {
    HOST.fake(handler)
}
