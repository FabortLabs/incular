//! Codecs without a system.

use crate::{
    AudioBuffer, AudioCodec, Codec, Packet,
    picture::{Nv12, encoded_size, write_nv12},
    pipe::BoxedEngine,
    port::{Engine, Outlet},
    request::{CodecRequest, Kind, fake},
    video::Picture,
};
use incular_platform::{
    PhysicalSize,
    device::{DeviceError, DeviceReply, FakeHost},
};
use incular_video::{FramePixels, RgbLayout, VideoFrame, YuvColor, YuvLayout};
use std::{
    fmt,
    future::Future as _,
    pin::pin,
    task::{Context, Poll, Waker},
};

/// The only codecs there are until it is dropped, for tests that must run alike
/// on every computer. They compress nothing: a frame or a sound comes back
/// exactly as it went in unless it has to be scaled, and every frame is a key frame if it was asked to be
/// one.
///
/// ```
/// use incular_codec::{self as codec, TestCodecs, VideoCodec};
/// use incular_video::{PhysicalSize, RgbLayout, VideoFrame};
///
/// # async fn test() -> Result<(), incular_platform::device::DeviceError> {
/// let _codecs = TestCodecs::new();
/// let red = VideoFrame::from_rgb(RgbLayout::Rgba, PhysicalSize::new(2, 2), [255, 0, 0, 255].repeat(4));
/// let packets = codec::encode_video(VideoCodec::Av1, codec::from_iter(red));
/// let mut frames = codec::decode_video(VideoCodec::Av1, packets);
/// let frame = frames.try_next().await?.expect("the frame");
/// assert_eq!(frame.read().await?.to_rgba()[..4], [255, 0, 0, 255]);
/// # Ok(())
/// # }
/// ```
///
/// Packets of a real encoder mean nothing to them. Use [`fake`] for a system
/// that lacks a codec.
pub struct TestCodecs {
    _host: FakeHost,
}

/// How every packet starts. No real codec has it.
const MARK: &[u8; 12] = b"incular test";
/// With whether it is a key frame, and two numbers.
const HEADER: usize = MARK.len() + 1 + 8;

/// A packet of a test: whether it is a key frame, the size of the picture or
/// the sample rate and channels, and the content.
pub(crate) struct TestPacket<'a> {
    pub(crate) is_key: bool,
    pub(crate) traits: (u32, u32),
    content: &'a [u8],
}

impl<'a> TestPacket<'a> {
    pub(crate) fn read(data: &'a [u8]) -> Option<Self> {
        let (header, content) = data.split_first_chunk::<HEADER>()?;
        let rest = header.strip_prefix(MARK)?;
        let number =
            |start: usize| u32::from_le_bytes([0, 1, 2, 3].map(|index| rest[start + index]));
        Some(Self {
            is_key: rest[0] == 1,
            traits: (number(1), number(5)),
            content,
        })
    }

    fn write(&self) -> Vec<u8> {
        let mut data = Vec::with_capacity(HEADER + self.content.len());
        data.extend_from_slice(MARK);
        data.push(self.is_key.into());
        data.extend_from_slice(&self.traits.0.to_le_bytes());
        data.extend_from_slice(&self.traits.1.to_le_bytes());
        data.extend_from_slice(self.content);
        data
    }
}

impl TestCodecs {
    #[must_use]
    pub fn new() -> Self {
        Self::with(|_| true)
    }

    /// A system that has only these codecs, to decode and to encode.
    #[must_use]
    pub fn only(codecs: impl Into<Vec<Codec>>) -> Self {
        let codecs = codecs.into();
        Self::with(move |codec| codecs.contains(&codec))
    }

    fn with(has: impl Fn(Codec) -> bool + Send + Sync + 'static) -> Self {
        Self {
            _host: fake(move |request| {
                let has = has(request.codec());
                match request.0 {
                    Kind::CanDecode(_, reply) => reply.send(Ok(has)),
                    Kind::CanEncode(codec, reply) => {
                        reply.send(Ok(has && !is_only_decoded(codec)));
                    }
                    kind if !has => CodecRequest(kind).fail(DeviceError::Unsupported),
                    Kind::DecodeVideo(_, outlet, reply) => open(reply, outlet, decode_frame),
                    Kind::EncodeVideo(video, outlet, reply) => {
                        open(reply, outlet, move |picture| {
                            encode_frame(picture, video.size)
                        });
                    }
                    Kind::DecodeAudio(_, outlet, reply) => open(reply, outlet, decode_sound),
                    Kind::EncodeAudio(_, outlet, reply) => open(reply, outlet, encode_sound),
                }
            }),
        }
    }
}

impl Default for TestCodecs {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for TestCodecs {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("TestCodecs")
    }
}

/// No system encodes them here, so an app must not see that in a test either.
const fn is_only_decoded(codec: Codec) -> bool {
    matches!(codec, Codec::Audio(AudioCodec::Mp3 | AudioCodec::Flac))
}

type Convert<I, O> = Box<dyn Fn(&I) -> Option<O> + Send>;

/// Turns each input into an output at once.
struct Converter<I, O> {
    outlet: Outlet<O>,
    convert: Convert<I, O>,
}

fn open<I: 'static, O: Send + 'static>(
    reply: DeviceReply<BoxedEngine<I>>,
    outlet: Outlet<O>,
    convert: impl Fn(&I) -> Option<O> + Send + 'static,
) {
    let convert = Box::new(convert);
    reply.send(Ok(Box::new(Converter { outlet, convert })));
}

impl<I, O: Send> Engine<I> for Converter<I, O> {
    fn push(&mut self, input: I) {
        match (self.convert)(&input) {
            Some(output) => {
                self.outlet.taken();
                self.outlet.send(output);
            }
            None => self
                .outlet
                .fail(crate::failure("the test codecs cannot read this")),
        }
    }

    fn finish(&mut self) {
        self.outlet.finish();
    }
}

fn scaled(frame: &VideoFrame, size: PhysicalSize) -> Option<VideoFrame> {
    let color = YuvColor::default();
    let (stride, rows) = (size.width as usize, size.height as usize);
    let mut samples = vec![0; stride * rows / 2 * 3];
    let (luma, chroma) = samples.split_at_mut(stride * rows);
    let to = Nv12 {
        luma,
        chroma,
        stride,
        size,
        color,
    };
    write_nv12(frame, &read(frame)?, to);
    let frame = VideoFrame::from_yuv(YuvLayout::Nv12, size, samples).ok()?;
    Some(frame.with_color(color))
}

fn read(frame: &VideoFrame) -> Option<FramePixels> {
    // Every frame is there already, or it can never be read.
    let mut context = Context::from_waker(Waker::noop());
    let Poll::Ready(Ok(pixels)) = pin!(frame.read()).poll(&mut context) else {
        return None;
    };
    Some(pixels)
}

fn encode_frame(picture: &Picture, size: PhysicalSize) -> Option<Packet> {
    let frame = &picture.frame;
    let pixels = if encoded_size(frame) == Some(size) {
        read(frame)?
    } else {
        read(&scaled(frame, size)?)?
    };
    let size = pixels.size();
    let data = TestPacket {
        is_key: picture.is_key,
        traits: (size.width, size.height),
        content: &pixels.to_rgba(),
    };
    Some(Packet::new(data.write(), frame.timestamp()).with_key(picture.is_key))
}

fn decode_frame(packet: &Packet) -> Option<VideoFrame> {
    let read = TestPacket::read(packet.data())?;
    let size = PhysicalSize::new(read.traits.0, read.traits.1);
    let frame = VideoFrame::from_rgb(RgbLayout::Rgba, size, read.content).ok()?;
    Some(frame.with_timestamp(packet.timestamp()))
}

fn encode_sound(buffer: &AudioBuffer) -> Option<Packet> {
    let samples = buffer.samples().iter();
    let content: Vec<u8> = samples.flat_map(|sample| sample.to_le_bytes()).collect();
    let data = TestPacket {
        is_key: true,
        traits: (buffer.sample_rate(), buffer.channels().into()),
        content: &content,
    };
    Some(Packet::new(data.write(), buffer.timestamp()))
}

fn decode_sound(packet: &Packet) -> Option<AudioBuffer> {
    let read = TestPacket::read(packet.data())?;
    let samples = read.content.as_chunks::<4>().0.iter();
    let samples: Vec<f32> = samples.map(|bytes| f32::from_le_bytes(*bytes)).collect();
    let channels = u16::try_from(read.traits.1).ok()?;
    let buffer = AudioBuffer::new(samples, read.traits.0, channels)?;
    Some(buffer.with_timestamp(packet.timestamp()))
}
