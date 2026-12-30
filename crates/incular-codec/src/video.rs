//! Video: the streams that the app reads, and what they do to their inputs.

use crate::{
    CodecRequest, Feed, HOST, Packet, VideoCodec, VideoFormat, VideoOptions,
    bitstream::{Headers, Sequence, Unpacker, headers, sequence},
    picture::{encoded_size, even},
    pipe::{BoxedEngine, Pipe, Plan},
    port::Outlet,
    request::{Kind, installed},
    stream::{codec_stream, input},
};
use futures_core::Stream;
use incular_platform::{
    PhysicalSize,
    device::{DeviceError, DeviceFuture},
};
use incular_video::VideoFrame;
use std::{
    collections::VecDeque,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

codec_stream! {
    /// The frames of a compressed video, from [`decode_video`].
    ///
    /// It is a [`Stream`] of `Result`s, whose error is always the last. Nothing
    /// is decoded ahead of the reader but a few frames. Dropping this stops the
    /// decoder.
    VideoDecoder: Packet => VideoFrame
}

codec_stream! {
    /// The packets of a video that is being compressed, from [`encode_video`].
    ///
    /// It is a [`Stream`] of `Result`s, whose error is always the last. Dropping
    /// this stops the encoder.
    VideoEncoder { wants_key: Arc<AtomicBool> }: Picture => Packet
}

/// Decodes a video with the decoder of the system, on the GPU's own unit where
/// there is one. On Windows the CPU does it.
///
/// `packets` is any [`Stream`]: a channel from the network, a
/// [`VideoEncoder`], or [`from_iter`](crate::from_iter) of a list. They come in
/// the order of the file, one frame each. The frames come in the order in which
/// they are shown, with the timestamps of their packets.
///
/// ```
/// use incular_codec::{self as codec, Packet, VideoCodec};
/// use incular_platform::device::DeviceError;
/// use incular_video::VideoTexture;
///
/// async fn show(packets: Vec<Packet>, screen: VideoTexture) -> Result<(), DeviceError> {
///     let mut frames = codec::decode_video(VideoCodec::H264, codec::from_iter(packets));
///     while let Some(frame) = frames.try_next().await? {
///         screen.show(frame);
///     }
///     Ok(())
/// }
/// ```
///
/// What comes before the first key frame is skipped, as when joining a live
/// stream. The size may change at a later key frame. A damaged packet ends
/// nothing: the video goes on at the next key frame, and
/// [`VideoDecoder::lost`] grows. A codec that the system
/// lacks ends the stream with [`DeviceError::Unsupported`]; ask
/// [`can_decode`](crate::can_decode) first.
///
/// Let go of each frame soon: some decoders have only a few buffers, and wait
/// for them.
pub fn decode_video<S>(format: impl Into<VideoFormat>, packets: S) -> VideoDecoder
where
    S: Stream<Item: Feed<Packet>> + Send + 'static,
{
    let format = format.into();
    VideoDecoder {
        pipe: Pipe::new(
            input(packets),
            Decoding {
                codec: format.codec,
                unpacker: Unpacker::new(&format),
                headers: Vec::new(),
                has_used_headers: false,
                needs_key: true,
                sequence: None,
            },
        ),
    }
}

impl VideoDecoder {
    /// How often a damaged packet made the video skip to the next key frame. In
    /// a call, ask the sender for one when this grows, with
    /// [`VideoEncoder::request_key_frame`] on their side.
    #[must_use]
    pub const fn lost(&self) -> u64 {
        self.pipe.lost()
    }
}

/// Compresses frames with the encoder of the system, on the GPU's own unit where
/// there is one.
///
/// `frames` is any [`Stream`]: what a camera or a screen capture has, a
/// [`VideoDecoder`], or [`from_iter`](crate::from_iter) of a list. While the
/// encoder is busy it takes no frame, so a camera skips some.
///
/// ```
/// use incular_codec::{self as codec, VideoCodec, VideoOptions};
/// use incular_platform::device::{DeviceError, DeviceEvents};
/// use incular_video::VideoFrame;
///
/// async fn send(frames: DeviceEvents<VideoFrame>) -> Result<(), DeviceError> {
///     let options = VideoOptions::new(VideoCodec::H264).bitrate(2_000_000);
///     let mut packets = codec::encode_video(options, frames);
///     while let Some(packet) = packets.try_next().await? {
///         println!("{} bytes", packet.data().len());
///     }
///     Ok(())
/// }
/// ```
///
/// The video is upright and as large as the first frame, less an odd last row or
/// column, or as [`VideoOptions::size`] says. It keeps that size and the colors
/// of the first frame, as files need it: a later frame of another size, from a
/// camera that zooms or a window that grows, is scaled to fit, with black beside
/// it if its shape is another. Timestamps must grow from frame to frame.
///
/// To end a recording, call [`finish`](VideoEncoder::finish) and read on until
/// `None`.
///
/// H.264 and H.265 packets are in Annex B form with their headers in front of
/// each key frame: written one after the other, they are a file that players
/// open. The packets of the other codecs are as WebM and MP4 hold them.
pub fn encode_video<S>(options: impl Into<VideoOptions>, frames: S) -> VideoEncoder
where
    S: Stream<Item: Feed<VideoFrame>> + Send + 'static,
{
    let wants_key = Arc::new(AtomicBool::new(false));
    VideoEncoder {
        pipe: Pipe::new(
            Box::pin(Pictures(input(frames))),
            Encoding {
                options: options.into(),
                wants_key: wants_key.clone(),
                last_key: None,
            },
        ),
        wants_key,
    }
}

impl VideoEncoder {
    /// Makes the next frame a key frame, for a viewer who joins or lost a
    /// packet.
    pub fn request_key_frame(&self) {
        self.wants_key.store(true, Ordering::Relaxed);
    }
}

/// A frame on its way to an encoder.
#[derive(Debug)]
pub(crate) struct Picture {
    pub(crate) frame: VideoFrame,
    /// It has to become a key frame.
    pub(crate) is_key: bool,
}

struct Pictures(crate::pipe::Input<VideoFrame>);

impl Stream for Pictures {
    type Item = Result<Picture, DeviceError>;

    fn poll_next(
        mut self: std::pin::Pin<&mut Self>,
        context: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Self::Item>> {
        self.0.as_mut().poll_next(context).map(|next| {
            next.map(|frame| {
                frame.map(|frame| Picture {
                    frame,
                    is_key: false,
                })
            })
        })
    }
}

/// What a system needs to open a video decoder. Its packets are in Annex B form
/// for H.264 and H.265, with the headers in front of each key frame, and the
/// first is a key frame.
#[derive(Clone, Debug)]
#[allow(dead_code, reason = "each system wants some of them")]
pub(crate) struct DecodedVideo {
    pub(crate) codec: VideoCodec,
    pub(crate) sequence: Sequence,
    /// The first packet, which [`Engine::push`](crate::port::Engine::push) gets
    /// too.
    pub(crate) first: Packet,
}

/// What a system needs to open a video encoder.
#[derive(Clone, Debug)]
#[allow(dead_code, reason = "each system wants some of them")]
pub(crate) struct EncodedVideo {
    pub(crate) codec: VideoCodec,
    /// Even on both sides. Frames of another
    /// [`encoded_size`](crate::picture::encoded_size) are scaled.
    pub(crate) size: PhysicalSize,
    pub(crate) bitrate: u32,
    pub(crate) frame_rate: u32,
    /// The plan asks for these key frames itself.
    pub(crate) key_frame_interval: Duration,
    /// The first frame, for its colors.
    pub(crate) first: VideoFrame,
}

/// More than any decoder takes.
const LARGEST_SIDE: u32 = 16_384;

struct Decoding {
    codec: VideoCodec,
    unpacker: Result<Unpacker, DeviceError>,
    /// Those that came in packets of their own, in Annex B.
    headers: Vec<u8>,
    /// A picture followed `headers`, so the next ones replace them.
    has_used_headers: bool,
    /// The next packet for the engine has to be a key frame.
    needs_key: bool,
    /// Of the engine that runs.
    sequence: Option<Sequence>,
}

impl Plan<Packet, VideoFrame> for Decoding {
    fn prepare(&mut self, packet: Packet, ready: &mut VecDeque<Packet>) -> Result<(), DeviceError> {
        let unpacker = self.unpacker.as_ref().map_err(Clone::clone)?;
        let packet = match unpacker.unpack(packet.data())? {
            Some(data) => packet.with_data(data),
            None => packet,
        };
        let found = headers(self.codec, packet.data());
        let are_new = std::mem::replace(&mut self.has_used_headers, found != Headers::Only);
        let packet = match found {
            Headers::Only => {
                if are_new {
                    self.headers.clear();
                }
                self.headers.extend_from_slice(packet.data());
                return Ok(());
            }
            Headers::Missing if !self.headers.is_empty() => {
                let data = [&self.headers, packet.data()].concat();
                packet.with_data(data)
            }
            Headers::Missing | Headers::Fine => packet,
        };
        let is_key = sequence(self.codec, packet.data()).is_some();
        self.needs_key &= !is_key;
        if !self.needs_key {
            ready.push_back(packet.with_key(is_key));
        }
        Ok(())
    }

    fn is_other(&self, next: &Packet) -> bool {
        next.is_key() && sequence(self.codec, next.data()) != self.sequence
    }

    fn recover(&mut self, ready: &mut VecDeque<Packet>) -> bool {
        while ready.front().is_some_and(|packet| !packet.is_key()) {
            ready.pop_front();
        }
        self.needs_key = ready.is_empty();
        true
    }

    fn open(
        &mut self,
        first: &Packet,
        outlet: Outlet<VideoFrame>,
    ) -> DeviceFuture<BoxedEngine<Packet>> {
        let Some(sequence) = sequence(self.codec, first.data()) else {
            return DeviceFuture::ready(Err(DeviceError::Stopped));
        };
        // A few bytes can claim any size, and decoders make room for it.
        if sequence.size.width.max(sequence.size.height) > LARGEST_SIDE {
            return DeviceFuture::ready(Err(crate::failure("the video is too large")));
        }
        self.sequence = Some(sequence.clone());
        let video = DecodedVideo {
            codec: self.codec,
            sequence,
            first: first.clone(),
        };
        installed();
        HOST.ask(|reply| CodecRequest(Kind::DecodeVideo(video, outlet, reply)))
    }
}

struct Encoding {
    options: VideoOptions,
    wants_key: Arc<AtomicBool>,
    last_key: Option<Duration>,
}

/// About what streaming services recommend for H.264: 5 Mbit/s for 1280 by 720
/// at 30 frames a second. More pixels need fewer bits each.
fn default_bitrate(codec: VideoCodec, size: PhysicalSize, frame_rate: u32) -> u32 {
    let pixels = f64::from(size.width) * f64::from(size.height);
    let bits = 5_000_000. * (pixels / 921_600.).powf(0.75) * f64::from(frame_rate) / 30.;
    let share = match codec {
        VideoCodec::H264 | VideoCodec::Vp8 => 1.,
        VideoCodec::H265 | VideoCodec::Vp9 => 0.65,
        VideoCodec::Av1 => 0.5,
    };
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a positive number, and too large ones become the largest"
    )]
    let bits = (bits * share) as u32;
    bits.max(100_000)
}

impl Plan<Picture, Packet> for Encoding {
    fn prepare(
        &mut self,
        mut picture: Picture,
        ready: &mut VecDeque<Picture>,
    ) -> Result<(), DeviceError> {
        encoded_size(&picture.frame)
            .ok_or_else(|| crate::failure("a frame of one row or column cannot be encoded"))?;
        let time = picture.frame.timestamp();
        let is_late = self.last_key.is_none_or(|last| {
            time.checked_sub(last)
                .is_none_or(|since| since >= self.options.key_frame_interval)
        });
        // Both have to be looked at.
        picture.is_key = self.wants_key.swap(false, Ordering::Relaxed) || is_late;
        if picture.is_key {
            self.last_key = Some(time);
        }
        ready.push_back(picture);
        Ok(())
    }

    fn is_other(&self, _next: &Picture) -> bool {
        false
    }

    fn open(
        &mut self,
        first: &Picture,
        outlet: Outlet<Packet>,
    ) -> DeviceFuture<BoxedEngine<Picture>> {
        let VideoOptions {
            codec,
            size,
            bitrate,
            frame_rate,
            key_frame_interval,
        } = self.options;
        let size = size.unwrap_or_else(|| first.frame.size());
        let Some(size) = even(size) else {
            return DeviceFuture::ready(Err(crate::failure("a video needs two rows and columns")));
        };
        let video = EncodedVideo {
            codec,
            size,
            bitrate: bitrate.unwrap_or_else(|| default_bitrate(codec, size, frame_rate)),
            frame_rate,
            key_frame_interval,
            first: first.frame.clone(),
        };
        installed();
        HOST.ask(|reply| CodecRequest(Kind::EncodeVideo(video, outlet, reply)))
    }
}
