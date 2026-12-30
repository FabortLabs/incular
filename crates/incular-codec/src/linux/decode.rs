//! Decoders: every one that the system has, those that use hardware first.

use super::{
    gst::{self, Buffer, Gst, MappedPicture, Media, NO_TIME, Object, Sample},
    pipeline::{Codec, Input, Job, Recipe},
};
use crate::{
    AudioBuffer, AudioCodec, Packet, VideoCodec, failure, port::Outlet, sound::Sound,
    video::DecodedVideo, worker::Work,
};
use incular_platform::{PhysicalSize, device::DeviceError};
use incular_video::{
    FramePlanes, PixelLayout, PixelPlane, VideoFrame, YuvColor, YuvLayout, YuvMatrix, YuvRange,
};
use std::{ffi::CStr, fmt::Write as _, sync::Arc, time::Duration};

/// What the frames can have, by the names of GStreamer. It converts the rest.
const PICTURES: &CStr = c"video/x-raw,format={NV12,I420,P010_10LE,Y42B,Y444,NV21,YUY2,UYVY}";
const SOUND: &CStr = c"audio/x-raw,format=F32LE,layout=interleaved";

/// A packet on loan to GStreamer.
struct Lent(Packet);

impl AsRef<[u8]> for Lent {
    fn as_ref(&self) -> &[u8] {
        self.0.data()
    }
}

/// Nanoseconds, as GStreamer counts time.
pub(super) fn nanoseconds(time: Duration) -> u64 {
    u64::try_from(time.as_nanos()).unwrap_or(NO_TIME - 1)
}

const fn video_caps(codec: VideoCodec) -> &'static str {
    match codec {
        VideoCodec::H264 => "video/x-h264,stream-format=byte-stream,alignment=au",
        VideoCodec::H265 => "video/x-h265,stream-format=byte-stream,alignment=au",
        VideoCodec::Vp8 => "video/x-vp8,codec-alpha=(boolean)false",
        VideoCodec::Vp9 => "video/x-vp9,codec-alpha=(boolean)false,alignment=super-frame",
        VideoCodec::Av1 => "video/x-av1,stream-format=obu-stream,alignment=tu",
    }
}

/// What reads the headers for decoders that do not.
const fn parser(codec: VideoCodec) -> Option<&'static str> {
    match codec {
        VideoCodec::H264 => Some("h264parse"),
        VideoCodec::H265 => Some("h265parse"),
        VideoCodec::Vp8 => None,
        VideoCodec::Vp9 => Some("vp9parse"),
        VideoCodec::Av1 => Some("av1parse"),
    }
}

pub(super) fn can_decode_video(gst: &Gst, codec: VideoCodec) -> bool {
    gst.has("videoconvert") && !gst.decoders(Media::Video, video_caps(codec)).is_empty()
}

pub(super) struct VideoDecoding(Codec<VideoFrame>);

impl VideoDecoding {
    pub(super) fn open(
        video: &DecodedVideo,
        outlet: Outlet<VideoFrame>,
    ) -> Result<Self, DeviceError> {
        let gst = Gst::get()?;
        let caps = video_caps(video.codec);
        let parser = parser(video.codec)
            .filter(|parser| gst.has(parser))
            .map_or(String::new(), |parser| format!("{parser} ! "));
        // Decoding many frames at once is faster, but each comes later. Live
        // video has no frames out of order, and must not wait.
        let settings = if video.sequence.reordered == 0 {
            [(c"thread-type", "slice"), (c"max-frame-delay", "1")].as_slice()
        } else {
            &[]
        };
        let recipes = gst.decoders(Media::Video, caps).into_iter();
        let recipes = recipes.map(|decoder| Recipe {
            elements: format!("{parser}{decoder} name=codec ! videoconvert n-threads=0"),
            settings: settings
                .iter()
                .map(|(name, value)| (*name, (*value).to_owned()))
                .collect(),
            is_deaf: false,
        });
        let PhysicalSize { width, height } = video.sequence.size;
        let job = Job {
            gst,
            outlet,
            input_caps: format!("{caps},width={width},height={height}"),
            output_caps: PICTURES,
            convert: Arc::new(frame),
        };
        Codec::open(job, recipes.collect()).map(Self)
    }
}

impl Work<Packet> for VideoDecoding {
    fn push(&mut self, packet: Packet) -> Result<(), DeviceError> {
        let (time, is_key) = (nanoseconds(packet.timestamp()), packet.is_key());
        self.0.push(Input {
            buffer: Buffer::new(self.0.gst(), Lent(packet), time, is_key),
            forces_key: false,
        })
    }

    fn finish(&mut self) -> Result<(), DeviceError> {
        self.0.finish()
    }

    fn poll(&mut self) -> Result<Option<Duration>, DeviceError> {
        self.0.poll()
    }
}

struct Mapped {
    picture: MappedPicture,
    layout: YuvLayout,
    size: PhysicalSize,
}

impl FramePlanes for Mapped {
    fn plane(&self, index: usize) -> PixelPlane<'_> {
        let frame = &self.picture.frame;
        let stride = u32::try_from(frame.info.strides[index]).unwrap_or(0);
        let (row, rows) = PixelLayout::from(self.layout).plane_shape(self.size, index);
        let length = stride as usize * (rows - 1) + row;
        // SAFETY: GStreamer checked while mapping that the plane has all its
        // rows, and they stay until `picture` is dropped.
        let data = unsafe { std::slice::from_raw_parts(frame.data[index], length) };
        PixelPlane { data, stride }
    }
}

fn layout(format: &str) -> Option<YuvLayout> {
    Some(match format {
        "NV12" => YuvLayout::Nv12,
        "NV21" => YuvLayout::Nv21,
        "I420" => YuvLayout::I420,
        "Y42B" => YuvLayout::I422,
        "Y444" => YuvLayout::I444,
        "P010_10LE" => YuvLayout::P010,
        "YUY2" => YuvLayout::Yuy2,
        "UYVY" => YuvLayout::Uyvy,
        _ => return None,
    })
}

fn frame(sample: &Sample, codec_input: Object) -> Result<Option<VideoFrame>, DeviceError> {
    let unreadable = || failure("a picture of GStreamer cannot be read");
    let layout = sample.text(c"format", layout).ok_or_else(unreadable)?;
    let picture = sample.map_picture().ok_or_else(unreadable)?;
    let info = &picture.frame.info;
    let side = |length: std::ffi::c_int| u32::try_from(length).unwrap_or(0);
    let size = PhysicalSize::new(side(info.width), side(info.height));
    // GStreamer guesses the colors from the size if the video does not name
    // them, which the caps in front of the decoder show. Frames have a default
    // of their own.
    // SAFETY: the pad of a pipeline that runs.
    let is_named = unsafe { gst::pad_has(sample.gst, codec_input, c"colorimetry") };
    let color = is_named.then(|| color(info.matrix, info.range)).flatten();
    let planes = Mapped {
        picture,
        layout,
        size,
    };
    let frame = VideoFrame::from_planes(layout, size, planes).map_err(|_| unreadable())?;
    let frame = frame.with_timestamp(sample.time().unwrap_or_default());
    Ok(Some(match color {
        Some(color) => frame.with_color(color),
        None => frame,
    }))
}

/// From a `GstVideoColorMatrix` and a `GstVideoColorRange`.
const fn color(matrix: i32, range: i32) -> Option<YuvColor> {
    let matrix = match matrix {
        3 | 5 => YuvMatrix::Bt709,
        2 | 4 => YuvMatrix::Bt601,
        6 => YuvMatrix::Bt2020,
        _ => return None,
    };
    let range = if range == 1 {
        YuvRange::Full
    } else {
        YuvRange::Limited
    };
    Some(YuvColor { matrix, range })
}

const fn audio_kind(codec: AudioCodec) -> &'static str {
    match codec {
        AudioCodec::Aac => "audio/mpeg,mpegversion=4,stream-format=raw",
        AudioCodec::Opus => "audio/x-opus",
        AudioCodec::Mp3 => "audio/mpeg,mpegversion=1,layer=3",
        AudioCodec::Flac => "audio/x-flac",
    }
}

pub(super) fn can_decode_audio(gst: &Gst, codec: AudioCodec) -> bool {
    gst.has("audioconvert") && !gst.decoders(Media::Audio, audio_kind(codec)).is_empty()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut text, byte| {
        let _ = write!(text, "{byte:02x}");
        text
    })
}

/// The caps of a stream, with the headers where its decoders look for them.
fn audio_caps(sound: &Sound) -> Result<String, DeviceError> {
    let Sound {
        codec,
        sample_rate,
        channels,
        description,
    } = sound;
    let header = description.as_deref().unwrap_or_default();
    let kind = audio_kind(*codec);
    let mut caps = format!("{kind},rate={sample_rate},channels={channels}");
    match codec {
        AudioCodec::Aac => caps += &format!(",framed=true,codec_data=(buffer){}", hex(header)),
        AudioCodec::Mp3 => caps += ",parsed=true",
        AudioCodec::Opus => caps += &opus_caps(header),
        AudioCodec::Flac => {
            // As Ogg has it, where the headers are packets too. Only the first
            // block matters, which has to say that it is the last.
            let info = header
                .get(5..42)
                .ok_or_else(|| failure("the description of the FLAC is too short"))?;
            caps += &format!(
                ",framed=true,streamheader=(buffer)<7f464c414301000000664c614380{}>",
                hex(info)
            );
        }
    }
    Ok(caps)
}

/// The order of the channels, RFC 7845 section 5.1.1.
fn opus_caps(head: &[u8]) -> String {
    let channels = head.get(9).copied().unwrap_or(2);
    let family = head.get(18).copied().unwrap_or(0);
    let caps = format!(",channel-mapping-family={family}");
    let mapping = head.get(21..21 + usize::from(channels));
    let (Some(mapping), false) = (mapping, family == 0) else {
        return caps;
    };
    let places: Vec<String> = mapping.iter().map(u8::to_string).collect();
    format!(
        "{caps},stream-count={},coupled-count={},channel-mapping=(int)<{}>",
        head[19],
        head[20],
        places.join(",")
    )
}

pub(super) struct AudioDecoding {
    codec: Codec<AudioBuffer>,
    last: Option<Duration>,
}

impl AudioDecoding {
    pub(super) fn open(sound: &Sound, outlet: Outlet<AudioBuffer>) -> Result<Self, DeviceError> {
        let gst = Gst::get()?;
        let job = Job {
            gst,
            outlet,
            input_caps: audio_caps(sound)?,
            output_caps: SOUND,
            convert: Arc::new(buffer),
        };
        let decoders = gst.decoders(Media::Audio, audio_kind(sound.codec));
        let recipes = decoders.into_iter().map(|decoder| Recipe {
            elements: format!("{decoder} name=codec ! audioconvert"),
            settings: Vec::new(),
            is_deaf: false,
        });
        Ok(Self {
            codec: Codec::open(job, recipes.collect())?,
            last: None,
        })
    }
}

impl Work<Packet> for AudioDecoding {
    fn push(&mut self, packet: Packet) -> Result<(), DeviceError> {
        // Several pieces from one packet have its time. The decoder counts on
        // for those without one.
        let time = Some(packet.timestamp());
        let is_new = std::mem::replace(&mut self.last, time) != time;
        let time = if is_new {
            nanoseconds(packet.timestamp())
        } else {
            NO_TIME
        };
        self.codec.push(Input {
            buffer: Buffer::new(self.codec.gst(), Lent(packet), time, true),
            forces_key: false,
        })
    }

    fn finish(&mut self) -> Result<(), DeviceError> {
        self.codec.finish()
    }

    fn poll(&mut self) -> Result<Option<Duration>, DeviceError> {
        self.codec.poll()
    }
}

fn buffer(sample: &Sample, _codec_input: Object) -> Result<Option<AudioBuffer>, DeviceError> {
    let unreadable = || failure("a sound of GStreamer cannot be read");
    let rate = sample.number(c"rate").ok_or_else(unreadable)?;
    let channels = sample.number(c"channels").ok_or_else(unreadable)?;
    let samples: Vec<f32> = sample
        .read(|bytes| {
            let samples = bytes.as_chunks::<4>().0.iter();
            samples.map(|bytes| f32::from_le_bytes(*bytes)).collect()
        })
        .ok_or_else(unreadable)?;
    if samples.is_empty() {
        return Ok(None);
    }
    let channels = u16::try_from(channels).map_err(|_| unreadable())?;
    let buffer = AudioBuffer::new(samples, rate, channels).ok_or_else(unreadable)?;
    Ok(Some(
        buffer.with_timestamp(sample.time().unwrap_or_default()),
    ))
}
