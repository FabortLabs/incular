//! WebCodecs. The browser compresses and decompresses on threads of its own and
//! calls back on the page's.

mod audio;
mod coder;
mod input;
mod js;
mod names;
mod video;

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
use js::Class;
use std::future::Future;
use wasm_bindgen_futures::spawn_local;

pub(crate) fn is_supported() -> CapabilitySupport {
    if Class::VideoDecoder.find().is_some() {
        CapabilitySupport::Supported
    } else {
        CapabilitySupport::Unsupported
    }
}

pub(crate) fn can_decode(codec: Codec, reply: DeviceReply<bool>) {
    answer(reply, async move {
        Ok(match codec {
            Codec::Video(codec) => video::can_decode(codec).await,
            Codec::Audio(codec) => audio::can_decode(codec).await,
        })
    });
}

pub(crate) fn can_encode(codec: Codec, reply: DeviceReply<bool>) {
    answer(reply, async move {
        Ok(match codec {
            Codec::Video(codec) => video::can_encode(codec).await,
            Codec::Audio(codec) => audio::can_encode(codec).await,
        })
    });
}

pub(crate) fn decode_video(
    video: DecodedVideo,
    outlet: Outlet<VideoFrame>,
    reply: DeviceReply<BoxedEngine<Packet>>,
) {
    answer(reply, video::decode(video, outlet));
}

pub(crate) fn encode_video(
    video: EncodedVideo,
    outlet: Outlet<Packet>,
    reply: DeviceReply<BoxedEngine<Picture>>,
) {
    answer(reply, video::encode(video, outlet));
}

pub(crate) fn decode_audio(
    sound: Sound,
    outlet: Outlet<AudioBuffer>,
    reply: DeviceReply<BoxedEngine<Packet>>,
) {
    answer(reply, audio::decode(sound, outlet));
}

pub(crate) fn encode_audio(
    sound: EncodedAudio,
    outlet: Outlet<Packet>,
    reply: DeviceReply<BoxedEngine<AudioBuffer>>,
) {
    answer(reply, audio::encode(sound, outlet));
}

/// The browser says only later whether it has a codec.
fn answer<T: 'static>(
    reply: DeviceReply<T>,
    work: impl Future<Output = Result<T, DeviceError>> + 'static,
) {
    spawn_local(async move { reply.send(work.await) });
}
