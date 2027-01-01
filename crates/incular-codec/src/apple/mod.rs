//! VideoToolbox and AudioToolbox, for iPhones, iPads and Macs.

mod audio_decoder;
mod audio_encoder;
mod converter;
#[cfg(target_os = "ios")]
mod turner;
mod video_decoder;
mod video_encoder;
mod video_format;

use crate::{
    AudioBuffer, Codec, Packet, VideoCodec,
    audio::EncodedAudio,
    pipe::BoxedEngine,
    port::Outlet,
    sound::Sound,
    video::{DecodedVideo, EncodedVideo, Picture},
    worker,
};
use audio_decoder::SoundDecoder;
use audio_encoder::SoundEncoder;
use incular_platform::{
    CapabilitySupport,
    device::{DeviceError, DeviceReply},
};
use incular_video::VideoFrame;
use objc2_core_foundation::{CFRetained, Type};
use objc2_core_media::{CMTime, CMTimeFlags};
use objc2_video_toolbox::{
    kVTCouldNotFindVideoDecoderErr, kVTCouldNotFindVideoEncoderErr,
    kVTVideoDecoderNotAvailableNowErr, kVTVideoDecoderUnsupportedDataFormatErr,
    kVTVideoEncoderNotAvailableNowErr,
};
use std::{ptr::NonNull, thread, time::Duration};
use video_decoder::Decoder;
use video_encoder::Encoder;

/// What all of Apple's C functions answer; 0 is success.
type Status = i32;

pub(crate) fn is_supported() -> CapabilitySupport {
    CapabilitySupport::Supported
}

pub(crate) fn can_decode(codec: Codec, reply: DeviceReply<bool>) {
    elsewhere(reply, move || match codec {
        // Every system that Incular runs on has both, at least on the CPU.
        Codec::Video(VideoCodec::H264 | VideoCodec::H265) => true,
        Codec::Video(VideoCodec::Vp8) => false,
        Codec::Video(VideoCodec::Vp9) => video_decoder::has_vp9(),
        Codec::Video(VideoCodec::Av1) => video_decoder::has_av1(),
        Codec::Audio(codec) => converter::can_decode(codec),
    });
}

pub(crate) fn can_encode(codec: Codec, reply: DeviceReply<bool>) {
    elsewhere(reply, move || match codec {
        Codec::Video(codec) => video_encoder::can_encode(codec),
        Codec::Audio(codec) => converter::can_encode(codec),
    });
}

/// Starting a codec to see whether there is one takes a moment.
fn elsewhere(reply: DeviceReply<bool>, ask: impl FnOnce() -> bool + Send + 'static) {
    // Without a thread, the dropped reply answers.
    drop(
        thread::Builder::new()
            .name("incular-codec".into())
            .spawn(move || reply.send(Ok(ask()))),
    );
}

pub(crate) fn decode_video(
    video: DecodedVideo,
    outlet: Outlet<VideoFrame>,
    reply: DeviceReply<BoxedEngine<Packet>>,
) {
    worker::run(outlet, reply, move |outlet| Decoder::open(&video, outlet));
}

pub(crate) fn encode_video(
    video: EncodedVideo,
    outlet: Outlet<Packet>,
    reply: DeviceReply<BoxedEngine<Picture>>,
) {
    worker::run(outlet, reply, move |outlet| Encoder::open(&video, outlet));
}

pub(crate) fn decode_audio(
    sound: Sound,
    outlet: Outlet<AudioBuffer>,
    reply: DeviceReply<BoxedEngine<Packet>>,
) {
    worker::run(outlet, reply, move |outlet| {
        SoundDecoder::open(sound, outlet)
    });
}

pub(crate) fn encode_audio(
    sound: EncodedAudio,
    outlet: Outlet<Packet>,
    reply: DeviceReply<BoxedEngine<AudioBuffer>>,
) {
    worker::run(outlet, reply, move |outlet| {
        SoundEncoder::open(&sound, outlet)
    });
}

/// `what` failed, unless `status` is 0.
fn check(status: Status, what: &str) -> Result<(), DeviceError> {
    #[expect(non_upper_case_globals, reason = "Apple's names")]
    Err(match status {
        0 => return Ok(()),
        kVTCouldNotFindVideoDecoderErr
        | kVTCouldNotFindVideoEncoderErr
        | kVTVideoDecoderUnsupportedDataFormatErr => DeviceError::Unsupported,
        kVTVideoDecoderNotAvailableNowErr | kVTVideoEncoderNotAvailableNowErr => {
            DeviceError::Unavailable
        }
        _ => DeviceError::Platform {
            code: status.into(),
            message: what.into(),
        },
    })
}

/// Takes what a `Create` function made.
///
/// # Safety
///
/// `made` is null, or an object that the caller owns one reference of.
unsafe fn created<T: Type>(
    status: Status,
    made: *mut T,
    what: &str,
) -> Result<CFRetained<T>, DeviceError> {
    check(status, what)?;
    let made = NonNull::new(made).ok_or_else(|| crate::failure(what))?;
    // SAFETY: the caller's reference moves here.
    Ok(unsafe { CFRetained::from_raw(made) })
}

/// In nanoseconds, which bring every timestamp back unchanged.
fn to_time(timestamp: Duration) -> CMTime {
    CMTime {
        value: i64::try_from(timestamp.as_nanos()).unwrap_or(i64::MAX),
        timescale: 1_000_000_000,
        flags: CMTimeFlags::Valid,
        epoch: 0,
    }
}

fn from_time(time: CMTime) -> Duration {
    let (value, scale) = (time.value, time.timescale);
    let (Ok(value), Ok(scale @ 1..)) = (u128::try_from(value), u128::try_from(scale)) else {
        return Duration::ZERO;
    };
    Duration::from_nanos(u64::try_from(value * 1_000_000_000 / scale).unwrap_or(u64::MAX))
}

/// No time at all.
const NO_TIME: CMTime = CMTime {
    value: 0,
    timescale: 0,
    flags: CMTimeFlags(0),
    epoch: 0,
};
