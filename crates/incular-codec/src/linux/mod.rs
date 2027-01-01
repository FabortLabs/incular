//! GStreamer, which plays the media of most desktops, with whatever encoders
//! and decoders are installed. Without it there are none.

mod decode;
mod encode;
mod gst;
mod pipeline;

use crate::{
    AudioBuffer, Codec, Packet,
    audio::EncodedAudio,
    pipe::BoxedEngine,
    port::Outlet,
    sound::Sound,
    video::{DecodedVideo, EncodedVideo, Picture},
    worker,
};
use decode::{AudioDecoding, VideoDecoding};
use encode::{AudioEncoding, VideoEncoding};
use gst::Gst;
use incular_platform::{
    CapabilitySupport,
    device::{DeviceError, DeviceReply},
};
use incular_video::VideoFrame;
use std::thread;

pub(crate) fn is_supported() -> CapabilitySupport {
    if Gst::is_installed() {
        CapabilitySupport::Supported
    } else {
        CapabilitySupport::Unsupported
    }
}

/// Asks on another thread, since GStreamer may have to look through its
/// plugins first.
fn ask(reply: DeviceReply<bool>, question: impl FnOnce(&Gst) -> bool + Send + 'static) {
    let answer = move || {
        reply.send(match Gst::get() {
            Ok(gst) => Ok(question(gst)),
            Err(DeviceError::Unsupported) => Ok(false),
            Err(error) => Err(error),
        });
    };
    // Without a thread, the dropped reply answers.
    drop(
        thread::Builder::new()
            .name("incular-codec".into())
            .spawn(answer),
    );
}

pub(crate) fn can_decode(codec: Codec, reply: DeviceReply<bool>) {
    ask(reply, move |gst| match codec {
        Codec::Video(codec) => decode::can_decode_video(gst, codec),
        Codec::Audio(codec) => decode::can_decode_audio(gst, codec),
    });
}

pub(crate) fn can_encode(codec: Codec, reply: DeviceReply<bool>) {
    ask(reply, move |gst| match codec {
        Codec::Video(codec) => encode::can_encode_video(gst, codec),
        Codec::Audio(codec) => encode::can_encode_audio(gst, codec),
    });
}

pub(crate) fn decode_video(
    video: DecodedVideo,
    outlet: Outlet<VideoFrame>,
    reply: DeviceReply<BoxedEngine<Packet>>,
) {
    worker::run(outlet, reply, move |outlet| {
        VideoDecoding::open(&video, outlet)
    });
}

pub(crate) fn encode_video(
    video: EncodedVideo,
    outlet: Outlet<Packet>,
    reply: DeviceReply<BoxedEngine<Picture>>,
) {
    worker::run(outlet, reply, move |outlet| {
        VideoEncoding::open(&video, outlet)
    });
}

pub(crate) fn decode_audio(
    sound: Sound,
    outlet: Outlet<AudioBuffer>,
    reply: DeviceReply<BoxedEngine<Packet>>,
) {
    worker::run(outlet, reply, move |outlet| {
        AudioDecoding::open(&sound, outlet)
    });
}

pub(crate) fn encode_audio(
    sound: EncodedAudio,
    outlet: Outlet<Packet>,
    reply: DeviceReply<BoxedEngine<AudioBuffer>>,
) {
    worker::run(outlet, reply, move |outlet| {
        AudioEncoding::open(&sound, outlet)
    });
}
