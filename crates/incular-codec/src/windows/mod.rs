//! Media Foundation. Each stream has a thread, which calls the system's
//! transforms and copies between their memory and ours.

mod audio;
mod sample;
mod transform;
mod video_decoder;
mod video_encoder;

use crate::{
    AudioBuffer, Codec, Packet, VideoCodec,
    audio::EncodedAudio,
    pipe::BoxedEngine,
    port::Outlet,
    sound::Sound,
    video::{DecodedVideo, EncodedVideo, Picture},
    worker,
};
use incular_platform::{
    CapabilitySupport, PhysicalSize,
    device::{DeviceError, DeviceReply},
};
use incular_video::VideoFrame;
use std::thread;
use windows::{
    Win32::Media::MediaFoundation::{
        IMFMediaType, MF_E_INVALIDMEDIATYPE, MF_E_INVALIDTYPE, MF_E_TOPO_CODEC_NOT_FOUND,
        MF_E_UNSUPPORTED_D3D_TYPE, MF_MT_FRAME_SIZE, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE,
        MFCreateMediaType, MFMediaType_Video, MFVideoFormat_AV1, MFVideoFormat_H264,
        MFVideoFormat_HEVC, MFVideoFormat_VP80, MFVideoFormat_VP90,
    },
    core::{Error, GUID, Result},
};

pub(crate) fn is_supported() -> CapabilitySupport {
    CapabilitySupport::Supported
}

pub(crate) fn can_decode(codec: Codec, reply: DeviceReply<bool>) {
    answer(reply, move || match codec {
        Codec::Video(codec) => video_decoder::exists(codec),
        Codec::Audio(codec) => audio::can_decode(codec),
    });
}

pub(crate) fn can_encode(codec: Codec, reply: DeviceReply<bool>) {
    answer(reply, move || match codec {
        Codec::Video(codec) => video_encoder::exists(codec),
        Codec::Audio(codec) => audio::can_encode(codec),
    });
}

/// Setting a transform up for a trial takes too long for the thread of the user
/// interface.
fn answer(reply: DeviceReply<bool>, find: impl FnOnce() -> bool + Send + 'static) {
    // Without a thread, the dropped reply answers.
    drop(
        thread::Builder::new()
            .name("incular-codec".into())
            .spawn(move || reply.send(Ok(find()))),
    );
}

pub(crate) fn decode_video(
    video: DecodedVideo,
    outlet: Outlet<VideoFrame>,
    reply: DeviceReply<BoxedEngine<Packet>>,
) {
    worker::run(outlet, reply, move |outlet| {
        video_decoder::open(&video, &outlet)
    });
}

pub(crate) fn encode_video(
    video: EncodedVideo,
    outlet: Outlet<Packet>,
    reply: DeviceReply<BoxedEngine<Picture>>,
) {
    worker::run(outlet, reply, move |outlet| {
        video_encoder::open(&video, &outlet)
    });
}

pub(crate) fn decode_audio(
    sound: Sound,
    outlet: Outlet<AudioBuffer>,
    reply: DeviceReply<BoxedEngine<Packet>>,
) {
    worker::run(outlet, reply, move |outlet| {
        audio::open_decoder(&sound, &outlet)
    });
}

pub(crate) fn encode_audio(
    sound: EncodedAudio,
    outlet: Outlet<Packet>,
    reply: DeviceReply<BoxedEngine<AudioBuffer>>,
) {
    worker::run(outlet, reply, move |outlet| {
        audio::open_encoder(&sound, &outlet)
    });
}

fn error(error: &Error) -> DeviceError {
    match error.code() {
        // There is a codec, but not for this size, rate or profile.
        MF_E_INVALIDMEDIATYPE
        | MF_E_INVALIDTYPE
        | MF_E_TOPO_CODEC_NOT_FOUND
        | MF_E_UNSUPPORTED_D3D_TYPE => DeviceError::Unsupported,
        code => DeviceError::Platform {
            code: code.0.into(),
            message: error.message(),
        },
    }
}

const fn subtype(codec: VideoCodec) -> GUID {
    match codec {
        VideoCodec::H264 => MFVideoFormat_H264,
        VideoCodec::H265 => MFVideoFormat_HEVC,
        VideoCodec::Vp8 => MFVideoFormat_VP80,
        VideoCodec::Vp9 => MFVideoFormat_VP90,
        VideoCodec::Av1 => MFVideoFormat_AV1,
    }
}

fn video_type(subtype: GUID, size: PhysicalSize) -> Result<IMFMediaType> {
    // SAFETY: calls with live objects and constants of Media Foundation.
    unsafe {
        let kind = MFCreateMediaType()?;
        kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        kind.SetGUID(&MF_MT_SUBTYPE, &subtype)?;
        let sides = u64::from(size.width) << 32 | u64::from(size.height);
        kind.SetUINT64(&MF_MT_FRAME_SIZE, sides)?;
        Ok(kind)
    }
}
