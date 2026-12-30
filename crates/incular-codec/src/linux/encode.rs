//! Encoders, set up for as little delay as each can do. Those that use
//! hardware come first.

use super::{
    decode::nanoseconds,
    gst::{BUFFER_HEADER, Buffer, Gst, Sample},
    pipeline::{Codec, Input, Job, Recipe},
};
use crate::{
    AudioBuffer, AudioCodec, Packet, VideoCodec,
    audio::EncodedAudio,
    bitstream::sequence,
    failure,
    picture::{Nv12, encoded_color, write_nv12},
    port::Outlet,
    video::{EncodedVideo, Picture},
    worker::Work,
};
use incular_platform::{PhysicalSize, device::DeviceError};
use incular_video::{FramePixels, VideoFrame, YuvColor, YuvMatrix, YuvRange};
use std::{
    ffi::CStr,
    future::Future as _,
    pin::pin,
    sync::{
        Arc, Mutex, OnceLock, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    task::{Context, Poll, Waker},
    time::Duration,
};

/// An encoder of GStreamer.
struct Encoder {
    name: &'static str,
    /// The property for the bitrate, and how many bits a second one is.
    bitrate: (&'static CStr, u32),
    settings: &'static [(&'static CStr, &'static str)],
    /// As [`Recipe::is_deaf`].
    is_deaf: bool,
}

impl Encoder {
    fn recipe(&self, helpers: (&str, &str), bitrate: u32) -> Recipe {
        let (before, after) = helpers;
        let (property, unit) = self.bitrate;
        let bitrate = (bitrate / unit).max(1).to_string();
        let settings = self.settings.iter();
        Recipe {
            elements: format!("{before} ! {} name=codec{after}", self.name),
            settings: std::iter::once((property, bitrate))
                .chain(settings.map(|(name, value)| (*name, (*value).to_owned())))
                .collect(),
            is_deaf: self.is_deaf,
        }
    }
}

/// VA-API, on Intel and AMD. The app asks for key frames, so there are as few
/// others as possible.
const VA: &[(&CStr, &str)] = &[
    (c"rate-control", "cbr"),
    (c"b-frames", "0"),
    (c"key-int-max", "1024"),
];

/// Nvidia. The names changed between versions.
const NV: &[(&CStr, &str)] = &[
    (c"preset", "low-latency-hq"),
    (c"rc-mode", "cbr"),
    (c"rate-control", "cbr"),
    (c"zerolatency", "true"),
    (c"zero-reorder-delay", "true"),
    (c"repeat-sequence-header", "true"),
    (c"tune", "ultra-low-latency"),
    (c"bframes", "0"),
    (c"b-frames", "0"),
    (c"gop-size", "-1"),
];

const KILOBITS: (&CStr, u32) = (c"bitrate", 1000);
const BITS: (&CStr, u32) = (c"bitrate", 1);

const fn encoder(
    name: &'static str,
    bitrate: (&'static CStr, u32),
    settings: &'static [(&'static CStr, &'static str)],
) -> Encoder {
    Encoder {
        name,
        bitrate,
        settings,
        is_deaf: false,
    }
}

const H264: &[Encoder] = &[
    encoder("vah264enc", KILOBITS, VA),
    encoder("vah264lpenc", KILOBITS, VA),
    encoder("nvh264enc", KILOBITS, NV),
    encoder(
        "x264enc",
        KILOBITS,
        &[
            (c"tune", "zerolatency"),
            (c"speed-preset", "veryfast"),
            (c"key-int-max", "1073741824"),
        ],
    ),
    encoder(
        "openh264enc",
        BITS,
        &[
            (c"rate-control", "bitrate"),
            (c"complexity", "low"),
            (c"gop-size", "0"),
        ],
    ),
];

const H265: &[Encoder] = &[
    encoder("vah265enc", KILOBITS, VA),
    encoder("vah265lpenc", KILOBITS, VA),
    encoder("nvh265enc", KILOBITS, NV),
    encoder(
        "x265enc",
        KILOBITS,
        &[
            (c"tune", "zerolatency"),
            (c"speed-preset", "ultrafast"),
            (c"key-int-max", "2147483647"),
        ],
    ),
];

const VP8: &[Encoder] = &[encoder(
    "vp8enc",
    (c"target-bitrate", 1),
    &[
        (c"deadline", "1"),
        (c"cpu-used", "8"),
        (c"end-usage", "cbr"),
        (c"lag-in-frames", "0"),
        (c"keyframe-max-dist", "2147483647"),
        // They wait for each other in a loop. As many as the computer has
        // cores took seven times as long.
        (c"threads", "2"),
    ],
)];

const VP9: &[Encoder] = &[
    encoder("vavp9enc", KILOBITS, VA),
    encoder("vavp9lpenc", KILOBITS, VA),
    encoder(
        "vp9enc",
        (c"target-bitrate", 1),
        &[
            (c"deadline", "1"),
            (c"cpu-used", "8"),
            (c"end-usage", "cbr"),
            (c"lag-in-frames", "0"),
            (c"keyframe-max-dist", "2147483647"),
            (c"threads", "4"),
            (c"row-mt", "true"),
        ],
    ),
];

const AV1: &[Encoder] = &[
    encoder("vaav1enc", KILOBITS, VA),
    encoder("vaav1lpenc", KILOBITS, VA),
    encoder("nvav1enc", KILOBITS, NV),
    // Not `svtav1enc`, whose packets come a frame late.
    Encoder {
        name: "av1enc",
        bitrate: (c"target-bitrate", 1000),
        settings: &[
            (c"usage-profile", "realtime"),
            (c"cpu-used", "10"),
            (c"end-usage", "cbr"),
            (c"max-quantizer", "63"),
            (c"lag-in-frames", "0"),
            (c"keyframe-max-dist", "2147483647"),
            (c"tile-columns", "1"),
        ],
        is_deaf: true,
    },
];

/// What an encoder makes, what follows it if it is installed, and which
/// encoders there are.
const fn video(codec: VideoCodec) -> (&'static CStr, &'static str, &'static [Encoder]) {
    match codec {
        VideoCodec::H264 => (
            c"video/x-h264,stream-format=byte-stream,alignment=au",
            "h264parse",
            H264,
        ),
        VideoCodec::H265 => (
            c"video/x-h265,stream-format=byte-stream,alignment=au",
            "h265parse",
            H265,
        ),
        VideoCodec::Vp8 => (c"video/x-vp8", "", VP8),
        VideoCodec::Vp9 => (c"video/x-vp9", "", VP9),
        VideoCodec::Av1 => (
            c"video/x-av1,stream-format=obu-stream,alignment=tu",
            "av1parse",
            AV1,
        ),
    }
}

pub(super) fn can_encode_video(gst: &Gst, codec: VideoCodec) -> bool {
    let (_, _, encoders) = video(codec);
    gst.has("videoconvert") && encoders.iter().any(|encoder| gst.has(encoder.name))
}

/// The memory of pictures that encoders are done with, for the next ones.
#[derive(Clone, Default)]
struct Pool(Arc<Mutex<Vec<Vec<u8>>>>);

impl Pool {
    fn take(&self, length: usize) -> Pooled {
        let kept = self.0.lock().unwrap_or_else(PoisonError::into_inner).pop();
        let mut memory = kept.unwrap_or_default();
        memory.resize(length, 0);
        Pooled {
            memory,
            pool: self.clone(),
        }
    }
}

struct Pooled {
    memory: Vec<u8>,
    pool: Pool,
}

impl AsRef<[u8]> for Pooled {
    fn as_ref(&self) -> &[u8] {
        &self.memory
    }
}

impl Drop for Pooled {
    fn drop(&mut self) {
        let memory = std::mem::take(&mut self.memory);
        let mut kept = self.pool.0.lock().unwrap_or_else(PoisonError::into_inner);
        if kept.len() < 4 {
            kept.push(memory);
        }
    }
}

pub(super) struct VideoEncoding {
    codec: Codec<Packet>,
    size: PhysicalSize,
    /// Of the first frame.
    color: YuvColor,
    duration: u64,
    pool: Pool,
}

impl VideoEncoding {
    pub(super) fn open(video: &EncodedVideo, outlet: Outlet<Packet>) -> Result<Self, DeviceError> {
        let gst = Gst::get()?;
        let (output_caps, parser, encoders) = self::video(video.codec);
        let after = match parser {
            "" => String::new(),
            parser if !gst.has(parser) => String::new(),
            // Puts the headers in front of each key frame.
            "h264parse" | "h265parse" => format!(" ! {parser} config-interval=-1"),
            parser => format!(" ! {parser}"),
        };
        let recipes = encoders
            .iter()
            .filter(|encoder| gst.has(encoder.name))
            .map(|encoder| encoder.recipe(("videoconvert", &after), video.bitrate));
        let codec = video.codec;
        let PhysicalSize { width, height } = video.size;
        let color = encoded_color(&pixels(&video.first)?);
        let rate = video.frame_rate;
        let job = Job {
            gst,
            outlet,
            input_caps: format!(
                "video/x-raw,format=NV12,width={width},height={height},framerate={rate}/1,\
                 pixel-aspect-ratio=1/1,interlace-mode=progressive,colorimetry={}",
                colorimetry(color)
            ),
            output_caps,
            convert: Arc::new(move |sample, _| video_packet(codec, sample).map(Some)),
        };
        Ok(Self {
            codec: Codec::open(job, recipes.collect())?,
            size: video.size,
            color,
            duration: 1_000_000_000 / u64::from(rate),
            pool: Pool::default(),
        })
    }
}

/// The pixels of a frame, if the CPU can read them.
fn pixels(frame: &VideoFrame) -> Result<FramePixels, DeviceError> {
    // On Linux they are there already, or can never be read.
    match pin!(frame.read()).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(pixels) => pixels,
        Poll::Pending => Err(DeviceError::Unsupported),
    }
}

/// The range, matrix, transfer function and primaries, by GStreamer's numbers.
const fn colorimetry(color: YuvColor) -> &'static str {
    match (color.matrix, color.range) {
        (YuvMatrix::Bt601, YuvRange::Limited) => "2:4:16:4",
        (YuvMatrix::Bt601, YuvRange::Full) => "1:4:16:4",
        (YuvMatrix::Bt709, YuvRange::Limited) => "2:3:5:1",
        (YuvMatrix::Bt709, YuvRange::Full) => "1:3:5:1",
        (YuvMatrix::Bt2020, YuvRange::Limited) => "2:6:13:7",
        (YuvMatrix::Bt2020, YuvRange::Full) => "1:6:13:7",
    }
}

impl Work<Picture> for VideoEncoding {
    fn push(&mut self, picture: Picture) -> Result<(), DeviceError> {
        let Picture { frame, is_key } = picture;
        let (width, height) = (self.size.width as usize, self.size.height as usize);
        // The rows of GStreamer's NV12 start at multiples of four.
        let stride = width.next_multiple_of(4);
        let mut memory = self.pool.take(stride * height * 3 / 2);
        let (luma, chroma) = memory.memory.split_at_mut(stride * height);
        let to = Nv12 {
            luma,
            chroma,
            stride,
            size: self.size,
            color: self.color,
        };
        write_nv12(&frame, &pixels(&frame)?, to);
        let time = nanoseconds(frame.timestamp());
        // Its producer may need the frame back.
        drop(frame);
        let mut buffer = Buffer::new(self.codec.gst(), memory, time, true);
        buffer.set_duration(self.duration);
        self.codec.push(Input {
            buffer,
            forces_key: is_key,
        })
    }

    fn finish(&mut self) -> Result<(), DeviceError> {
        self.codec.finish()
    }

    fn poll(&mut self) -> Result<Option<Duration>, DeviceError> {
        self.codec.poll()
    }
}

fn video_packet(codec: VideoCodec, sample: &Sample) -> Result<Packet, DeviceError> {
    let data = bytes(sample, |data| match codec {
        // Files leave out the unit that only says that a frame begins.
        VideoCodec::Av1 => data.strip_prefix(&[0x12, 0]).unwrap_or(data),
        _ => data,
    })?;
    // The flags of the sample also call an H.264 picture a key frame that
    // stands alone, though later ones reach behind it.
    let is_key = sequence(codec, &data).is_some();
    Ok(Packet::new(data, sample.time().unwrap_or_default()).with_key(is_key))
}

fn bytes(sample: &Sample, part: impl Fn(&[u8]) -> &[u8]) -> Result<Arc<[u8]>, DeviceError> {
    sample
        .read(|data| part(data).into())
        .ok_or_else(|| failure("a packet of GStreamer cannot be read"))
}

const AAC: &[Encoder] = &[
    encoder("fdkaacenc", BITS, &[]),
    encoder("avenc_aac", BITS, &[]),
    encoder("voaacenc", BITS, &[]),
];

const OPUS: &[Encoder] = &[encoder("opusenc", BITS, &[(c"frame-size", "20")])];

const fn audio(codec: AudioCodec) -> Option<(&'static CStr, &'static [Encoder])> {
    match codec {
        AudioCodec::Aac => Some((
            c"audio/mpeg,mpegversion=4,stream-format=raw,base-profile=lc",
            AAC,
        )),
        AudioCodec::Opus => Some((c"audio/x-opus", OPUS)),
        AudioCodec::Mp3 | AudioCodec::Flac => None,
    }
}

pub(super) fn can_encode_audio(gst: &Gst, codec: AudioCodec) -> bool {
    gst.has("audioconvert")
        && audio(codec).is_some_and(|(_, all)| all.iter().any(|encoder| gst.has(encoder.name)))
}

/// Counts the time of sound from that of the first buffer on.
struct Count {
    sample_rate: u32,
    start: OnceLock<Duration>,
    /// The samples of a channel so far.
    samples: AtomicU64,
}

impl Count {
    const fn new(sample_rate: u32) -> Self {
        Self {
            sample_rate,
            start: OnceLock::new(),
            samples: AtomicU64::new(0),
        }
    }

    /// When the next `samples` start, and how long they last.
    fn pass(&self, samples: u64) -> (Duration, Duration) {
        let before = self.samples.fetch_add(samples, Ordering::Relaxed);
        let [from, to] = [before, before + samples].map(|count| {
            let rate = u64::from(self.sample_rate);
            Duration::from_secs(count / rate)
                + Duration::from_nanos(count % rate * 1_000_000_000 / rate)
        });
        let start = self.start.get().copied().unwrap_or_default();
        (start + from, to - from)
    }
}

pub(super) struct AudioEncoding {
    codec: Codec<Packet>,
    heard: Arc<Count>,
}

impl AudioEncoding {
    pub(super) fn open(sound: &EncodedAudio, outlet: Outlet<Packet>) -> Result<Self, DeviceError> {
        let gst = Gst::get()?;
        let (output_caps, encoders) = audio(sound.codec).ok_or(DeviceError::Unsupported)?;
        let recipes = encoders
            .iter()
            .filter(|encoder| gst.has(encoder.name))
            .map(|encoder| encoder.recipe(("audioconvert", ""), sound.bitrate));
        let (rate, channels) = (sound.sample_rate, sound.channels);
        let length = match sound.codec {
            AudioCodec::Opus => u64::from(rate / 50),
            _ => 1024,
        };
        let heard = Arc::new(Count::new(rate));
        // The times of the elements leave out the silence at the start, each
        // in its own way.
        let sent = Count::new(rate);
        let start = heard.clone();
        let convert = move |sample: &Sample, _| {
            // The headers are in the caps too, and not part of the sound.
            if sample.has_flag(BUFFER_HEADER) {
                return Ok(None);
            }
            let first = start.start.get().copied().unwrap_or_default();
            sent.start.get_or_init(|| first);
            let (time, _) = sent.pass(length);
            Ok(Some(Packet::new(bytes(sample, |data| data)?, time)))
        };
        let job = Job {
            gst,
            outlet,
            input_caps: format!(
                "audio/x-raw,format=F32LE,layout=interleaved,rate={rate},channels={channels}"
            ),
            output_caps,
            convert: Arc::new(convert),
        };
        Ok(Self {
            codec: Codec::open(job, recipes.collect())?,
            heard,
        })
    }
}

impl Work<AudioBuffer> for AudioEncoding {
    fn push(&mut self, buffer: AudioBuffer) -> Result<(), DeviceError> {
        self.heard.start.get_or_init(|| buffer.timestamp());
        let samples = buffer.samples();
        let count = samples.len() / usize::from(buffer.channels());
        let (time, duration) = self.heard.pass(count as u64);
        let samples = samples.iter().flat_map(|sample| sample.to_le_bytes());
        let samples: Vec<u8> = samples.collect();
        let mut buffer = Buffer::new(self.codec.gst(), samples, nanoseconds(time), true);
        buffer.set_duration(nanoseconds(duration));
        self.codec.push(Input {
            buffer,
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
