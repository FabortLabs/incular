//! Systems without codecs that Incular knows.

use crate::{
    AudioBuffer, Codec, Packet,
    audio::EncodedAudio,
    pipe::BoxedEngine,
    port::Outlet,
    sound::Sound,
    video::{DecodedVideo, EncodedVideo, Picture},
};
use incular_platform::{
    CapabilitySupport,
    device::{DeviceError, DeviceReply},
};
use incular_video::VideoFrame;

pub(crate) fn is_supported() -> CapabilitySupport {
    CapabilitySupport::Unsupported
}

pub(crate) fn can_decode(_codec: Codec, reply: DeviceReply<bool>) {
    reply.send(Ok(false));
}

pub(crate) fn can_encode(_codec: Codec, reply: DeviceReply<bool>) {
    reply.send(Ok(false));
}

pub(crate) fn decode_video(
    _video: DecodedVideo,
    _outlet: Outlet<VideoFrame>,
    reply: DeviceReply<BoxedEngine<Packet>>,
) {
    reply.send(Err(DeviceError::Unsupported));
}

pub(crate) fn encode_video(
    _video: EncodedVideo,
    _outlet: Outlet<Packet>,
    reply: DeviceReply<BoxedEngine<Picture>>,
) {
    reply.send(Err(DeviceError::Unsupported));
}

pub(crate) fn decode_audio(
    _sound: Sound,
    _outlet: Outlet<AudioBuffer>,
    reply: DeviceReply<BoxedEngine<Packet>>,
) {
    reply.send(Err(DeviceError::Unsupported));
}

pub(crate) fn encode_audio(
    _sound: EncodedAudio,
    _outlet: Outlet<Packet>,
    reply: DeviceReply<BoxedEngine<AudioBuffer>>,
) {
    reply.send(Err(DeviceError::Unsupported));
}
