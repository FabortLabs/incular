use super::{
    coder,
    input::Input,
    js::{self, Class, JsChunk, object},
    names,
};
use crate::{
    Packet, VideoCodec,
    bitstream::{is_parameter_set, units},
    pipe::BoxedEngine,
    port::Outlet,
    video::{DecodedVideo, EncodedVideo, Picture},
};
use incular_platform::{PhysicalSize, device::DeviceError};
use incular_video::VideoFrame;
use wasm_bindgen::{JsCast as _, JsValue};

/// For questions without a video.
const USUAL_SIZE: PhysicalSize = PhysicalSize::new(1280, 720);

pub(super) async fn can_decode(codec: VideoCodec) -> bool {
    let name = match codec {
        VideoCodec::H264 => "avc1.64001F",
        VideoCodec::H265 => "hvc1.1.6.L93.B0",
        VideoCodec::Vp8 => "vp8",
        VideoCodec::Vp9 => "vp09.00.31.08",
        VideoCodec::Av1 => "av01.0.05M.08",
    };
    let configs = decoder_configs(name, USUAL_SIZE, true);
    Class::VideoDecoder.choose(configs).await.is_some()
}

pub(super) async fn can_encode(codec: VideoCodec) -> bool {
    let configs = encoder_configs(codec, USUAL_SIZE, 2_000_000, 30);
    Class::VideoEncoder.choose(configs).await.is_some()
}

/// Without a description, H.264 and H.265 are in Annex B form.
fn decoder_configs(name: &str, size: PhysicalSize, is_in_order: bool) -> Vec<JsValue> {
    let names = names::decoded(name).into_iter();
    names
        .map(|name| {
            object([
                ("codec", name.into()),
                ("codedWidth", size.width.into()),
                ("codedHeight", size.height.into()),
                // Only where no picture has to wait for a later one.
                ("optimizeForLatency", is_in_order.into()),
            ])
        })
        .collect()
}

pub(super) async fn decode(
    video: DecodedVideo,
    outlet: Outlet<VideoFrame>,
) -> Result<BoxedEngine<Packet>, DeviceError> {
    let sequence = video.sequence;
    let configs = decoder_configs(&sequence.name, sequence.size, sequence.reordered == 0);
    let config = Class::VideoDecoder.choose(configs).await;
    coder::open(
        Class::VideoDecoder,
        &config.ok_or(DeviceError::Unsupported)?,
        outlet,
        |decoder, times, packet: Packet| {
            let time = times.add(packet.timestamp());
            let chunk = js::chunk("EncodedVideoChunk", packet.data(), time, packet.is_key())?;
            let decoded = decoder.decode(&chunk);
            decoded.map_err(|error| js::failure(&error))
        },
        |frame, times| {
            let frame: web_sys::VideoFrame = frame.unchecked_into();
            let time = times.take(frame.timestamp());
            Ok(VideoFrame::from_browser_frame(frame).with_timestamp(time))
        },
    )
}

fn encoder_configs(
    codec: VideoCodec,
    size: PhysicalSize,
    bitrate: u32,
    frame_rate: u32,
) -> Vec<JsValue> {
    let names = names::encoded(codec, size, frame_rate).into_iter();
    names
        .map(|name| {
            let config = object([
                ("codec", name.into()),
                ("width", size.width.into()),
                ("height", size.height.into()),
                ("bitrate", bitrate.into()),
                ("framerate", frame_rate.into()),
                ("latencyMode", "realtime".into()),
            ]);
            let own = match codec {
                VideoCodec::H264 => Some("avc"),
                VideoCodec::H265 => Some("hevc"),
                VideoCodec::Vp8 | VideoCodec::Vp9 | VideoCodec::Av1 => None,
            };
            if let Some(own) = own {
                js::set(&config, own, &object([("format", "annexb".into())]));
            }
            config
        })
        .collect()
}

pub(super) async fn encode(
    video: EncodedVideo,
    outlet: Outlet<Packet>,
) -> Result<BoxedEngine<Picture>, DeviceError> {
    let EncodedVideo {
        codec,
        size,
        bitrate,
        frame_rate,
        ..
    } = video;
    // It is pushed too, and a camera or a decoder may wait to have it back.
    drop(video.first);
    let configs = encoder_configs(codec, size, bitrate, frame_rate);
    let config = Class::VideoEncoder.choose(configs).await;
    let mut input = Input::new(size);
    let mut headers = Vec::new();
    coder::open(
        Class::VideoEncoder,
        &config.ok_or(DeviceError::Unsupported)?,
        outlet,
        move |encoder, times, picture: Picture| {
            let time = times.add(picture.frame.timestamp());
            let frame = input.bring(&picture.frame, time)?;
            let options = object([("keyFrame", picture.is_key.into())]);
            // It takes a reference of its own.
            let encoded = encoder.encode(&frame.0, &options);
            encoded.map_err(|error| js::failure(&error))
        },
        move |chunk, times| {
            let chunk: JsChunk = chunk.unchecked_into();
            let is_key = js::get(&chunk, "type") == "key";
            let mut data = chunk.bytes()?;
            if is_key && matches!(codec, VideoCodec::H264 | VideoCodec::H265) {
                add_headers(codec, &mut data, &mut headers);
            }
            let time = times.take(js::number(&chunk, "timestamp"));
            Ok(Packet::new(data, time).with_key(is_key))
        },
    )
}

/// Browsers have to put the headers in front of each key frame. Should one do
/// so only at the start, `known` helps out.
fn add_headers(codec: VideoCodec, packet: &mut Vec<u8>, known: &mut Vec<u8>) {
    let mut own = Vec::new();
    for unit in units(packet).filter(|unit| is_parameter_set(codec, unit)) {
        own.extend_from_slice(&[0, 0, 0, 1]);
        own.extend_from_slice(unit);
    }
    if own.is_empty() {
        packet.splice(0..0, known.iter().copied());
    } else {
        *known = own;
    }
}
