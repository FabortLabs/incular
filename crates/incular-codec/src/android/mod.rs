//! `MediaCodec`, through the NDK. Each stream has a thread that hands buffers to
//! the codec and collects them.

mod audio;
mod codec;
mod runner;
mod video;

use crate::{
    AudioBuffer, AudioCodec, Codec, Packet, VideoCodec,
    audio::EncodedAudio,
    pipe::BoxedEngine,
    port::Outlet,
    sound::Sound,
    video::{DecodedVideo, EncodedVideo, Picture},
    worker,
};
use codec::{Direction, MediaCodec};
use incular_platform::{
    CapabilitySupport,
    device::{DeviceError, DeviceReply},
};
use incular_video::VideoFrame;
use ndk::{media::media_format::MediaFormat, native_window::NativeWindow};
use std::{
    sync::{Mutex, PoisonError},
    thread,
};

pub(crate) fn is_supported() -> CapabilitySupport {
    CapabilitySupport::Supported
}

pub(crate) fn can_decode(codec: Codec, reply: DeviceReply<bool>) {
    look_up(codec, Direction::Decode, reply);
}

pub(crate) fn can_encode(codec: Codec, reply: DeviceReply<bool>) {
    // Some devices do encode FLAC, but `encode_audio` does not.
    if matches!(codec, Codec::Audio(AudioCodec::Mp3 | AudioCodec::Flac)) {
        return reply.send(Ok(false));
    }
    look_up(codec, Direction::Encode, reply);
}

pub(crate) fn decode_video(
    video: DecodedVideo,
    outlet: Outlet<VideoFrame>,
    reply: DeviceReply<BoxedEngine<Packet>>,
) {
    worker::run(outlet, reply, move |outlet| video::decode(&video, outlet));
}

pub(crate) fn encode_video(
    video: EncodedVideo,
    outlet: Outlet<Packet>,
    reply: DeviceReply<BoxedEngine<Picture>>,
) {
    worker::run(outlet, reply, move |outlet| video::encode(&video, outlet));
}

pub(crate) fn decode_audio(
    sound: Sound,
    outlet: Outlet<AudioBuffer>,
    reply: DeviceReply<BoxedEngine<Packet>>,
) {
    worker::run(outlet, reply, move |outlet| audio::decode(&sound, outlet));
}

pub(crate) fn encode_audio(
    sound: EncodedAudio,
    outlet: Outlet<Packet>,
    reply: DeviceReply<BoxedEngine<AudioBuffer>>,
) {
    worker::run(outlet, reply, move |outlet| audio::encode(&sound, outlet));
}

/// Answers whether there is such a codec. The way to know is to make one, which
/// takes a while and is done once.
fn look_up(codec: Codec, direction: Direction, reply: DeviceReply<bool>) {
    /// Only those that exist: one that does not is refused quickly.
    static FOUND: Mutex<Vec<(Codec, Direction)>> = Mutex::new(Vec::new());
    let found = || FOUND.lock().unwrap_or_else(PoisonError::into_inner);
    if found().contains(&(codec, direction)) {
        return reply.send(Ok(true));
    }
    // Without a thread, the dropped reply answers.
    drop(
        thread::Builder::new()
            .name("incular-codec".into())
            .spawn(move || {
                let exists = MediaCodec::preferred(mime(codec), direction).is_some();
                if exists {
                    found().push((codec, direction));
                }
                reply.send(Ok(exists));
            }),
    );
}

/// Starts the codec that Android prefers, which is the one in hardware, or else
/// Android's own, which takes sizes that the hardware refuses.
fn start(
    codec: Codec,
    direction: Direction,
    format: &MediaFormat,
    window: Option<&NativeWindow>,
) -> Result<MediaCodec, DeviceError> {
    let preferred = std::iter::once_with(|| MediaCodec::preferred(mime(codec), direction));
    let own = own_names(codec, direction)
        .iter()
        .map(|name| MediaCodec::named(name));
    let mut refused = None;
    for media in preferred.chain(own).flatten() {
        match media.start(format, window, direction) {
            Ok(()) => return Ok(media),
            Err(error) => {
                refused.get_or_insert(error);
            }
        }
    }
    Err(refused.unwrap_or(DeviceError::Unsupported))
}

const fn mime(codec: Codec) -> &'static str {
    match codec {
        Codec::Video(VideoCodec::H264) => "video/avc",
        Codec::Video(VideoCodec::H265) => "video/hevc",
        Codec::Video(VideoCodec::Vp8) => "video/x-vnd.on2.vp8",
        Codec::Video(VideoCodec::Vp9) => "video/x-vnd.on2.vp9",
        Codec::Video(VideoCodec::Av1) => "video/av01",
        Codec::Audio(AudioCodec::Aac) => "audio/mp4a-latm",
        Codec::Audio(AudioCodec::Opus) => "audio/opus",
        Codec::Audio(AudioCodec::Mp3) => "audio/mpeg",
        Codec::Audio(AudioCodec::Flac) => "audio/flac",
    }
}

/// Android's own codecs in software, from Android 10 on and before. For sound
/// they are the preferred ones already.
const fn own_names(codec: Codec, direction: Direction) -> &'static [&'static str] {
    let Codec::Video(codec) = codec else {
        return &[];
    };
    match (codec, direction) {
        (VideoCodec::H264, Direction::Decode) => {
            &["c2.android.avc.decoder", "OMX.google.h264.decoder"]
        }
        (VideoCodec::H264, Direction::Encode) => {
            &["c2.android.avc.encoder", "OMX.google.h264.encoder"]
        }
        (VideoCodec::H265, Direction::Decode) => {
            &["c2.android.hevc.decoder", "OMX.google.hevc.decoder"]
        }
        (VideoCodec::H265, Direction::Encode) => &["c2.android.hevc.encoder"],
        (VideoCodec::Vp8, Direction::Decode) => {
            &["c2.android.vp8.decoder", "OMX.google.vp8.decoder"]
        }
        (VideoCodec::Vp8, Direction::Encode) => {
            &["c2.android.vp8.encoder", "OMX.google.vp8.encoder"]
        }
        (VideoCodec::Vp9, Direction::Decode) => {
            &["c2.android.vp9.decoder", "OMX.google.vp9.decoder"]
        }
        (VideoCodec::Vp9, Direction::Encode) => {
            &["c2.android.vp9.encoder", "OMX.google.vp9.encoder"]
        }
        (VideoCodec::Av1, Direction::Decode) => {
            &["c2.android.av1-dav1d.decoder", "c2.android.av1.decoder"]
        }
        (VideoCodec::Av1, Direction::Encode) => &["c2.android.av1.encoder"],
    }
}

/// A setting for `MediaFormat`, which counts in `i32`.
fn number(value: impl TryInto<i32>) -> i32 {
    value.try_into().unwrap_or(i32::MAX)
}
