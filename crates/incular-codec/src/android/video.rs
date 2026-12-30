//! Video: decoders draw to a surface that the GPU reads, and encoders read
//! NV12 from memory.

use super::{
    codec::{Direction, Filled, MediaCodec, Output},
    mime, number,
    runner::{Collect, LIMIT, Runner, Travelers},
    start,
};
use crate::{
    Packet, VideoCodec,
    bitstream::sequence,
    picture::{Nv12, encoded_color, write_nv12},
    port::Outlet,
    video::{DecodedVideo, EncodedVideo, Picture},
    worker::Work,
};
use incular_platform::{PhysicalSize, device::DeviceError};
use incular_video::{
    FramePixels, FramePlanes, FrameQueue, PixelPlane, VideoFrame, YuvColor, YuvMatrix, YuvRange,
};
use ndk::media::media_format::MediaFormat;
use std::{
    pin::pin,
    task::{Context, Poll, Waker},
    time::{Duration, Instant},
};

/// `COLOR_FormatYUV420SemiPlanar`: NV12.
const NV12: i32 = 21;

/// How long a decoder waits for the app to let go of frames before it copies
/// them instead.
const PATIENCE: Duration = Duration::from_millis(100);

fn format(codec: VideoCodec, size: PhysicalSize) -> MediaFormat {
    let mut format = MediaFormat::new();
    format.set_str("mime", mime(codec.into()));
    format.set_i32("width", number(size.width));
    format.set_i32("height", number(size.height));
    // Real time.
    format.set_i32("priority", 0);
    format
}

pub(super) fn decode(
    video: &DecodedVideo,
    outlet: Outlet<VideoFrame>,
) -> Result<Decoder, DeviceError> {
    let size = video.sequence.size;
    let mut format = format(video.codec, size);
    // Room for a packet of half the size of the picture itself.
    let raw = u64::from(size.width) * u64::from(size.height) * 3 / 2;
    let largest = (raw / 2)
        .max(1 << 20)
        .max(2 * video.first.data().len() as u64);
    format.set_i32("max-input-size", number(largest));
    // Every frame counts, also when a surface seems to be late.
    format.set_i32("allow-frame-drop", 0);
    if video.sequence.reordered == 0 {
        format.set_i32("low-latency", 1);
    }
    let frames = FrameQueue::yuv(size)?;
    let window = frames.window()?;
    let codec = start(
        video.codec.into(),
        Direction::Decode,
        &format,
        Some(&window),
    )?;
    let frames = Frames {
        frames,
        size,
        outlet,
        travelers: Travelers::new(),
        is_hoarded: false,
    };
    Ok(Decoder(Runner::new(codec, frames)))
}

pub(super) struct Decoder(Runner<Frames>);

impl Work<Packet> for Decoder {
    fn push(&mut self, packet: Packet) -> Result<(), DeviceError> {
        self.0.feed(|frames, _codec, buffer| {
            let size = write(packet.data(), buffer)?;
            let time = frames.travelers.add(packet.timestamp(), ());
            Ok(Filled { size, time })
        })
    }

    fn finish(&mut self) -> Result<(), DeviceError> {
        self.0.finish()
    }

    fn poll(&mut self) -> Result<Option<Duration>, DeviceError> {
        let soon = self.0.poll()?;
        Ok(soon.filter(|_| !self.0.collector.travelers.is_empty()))
    }
}

/// Copies a packet to the start of a buffer.
pub(super) fn write(packet: &[u8], buffer: &mut [u8]) -> Result<usize, DeviceError> {
    buffer
        .get_mut(..packet.len())
        .ok_or_else(|| crate::failure("a packet is too large for the decoder"))?
        .copy_from_slice(packet);
    Ok(packet.len())
}

/// Hands out the pictures that a decoder draws, one by one so that none is
/// drawn over.
struct Frames {
    frames: FrameQueue,
    /// To show, without the padding.
    size: PhysicalSize,
    outlet: Outlet<VideoFrame>,
    travelers: Travelers<()>,
    /// The app keeps so many frames that waiting for one did not help.
    is_hoarded: bool,
}

impl Collect for Frames {
    fn collect(&mut self, output: Output<'_>) -> Result<(), DeviceError> {
        let micros = output.time();
        let time = self
            .travelers
            .take(micros)
            .map_or(Duration::from_micros(micros), |(time, ())| time);
        // One buffer always stays free for the next picture. If this one would
        // take it, the app gets a copy.
        let patience = if self.is_hoarded {
            Duration::ZERO
        } else {
            PATIENCE
        };
        self.is_hoarded = !self.frames.wait_for_buffers(2, patience);
        output.draw(time)?;
        let frame = self.cropped(self.next()?);
        let frame = if self.is_hoarded {
            copied(&frame)?
        } else {
            frame
        };
        self.outlet.send(frame.with_timestamp(time));
        Ok(())
    }

    fn is_abandoned(&self) -> bool {
        self.outlet.is_abandoned()
    }
}

impl Frames {
    /// The picture that was just drawn.
    fn next(&self) -> Result<VideoFrame, DeviceError> {
        let drawn = Instant::now();
        while drawn.elapsed() < LIMIT {
            if let Some(frame) = self.frames.next(PATIENCE)? {
                return Ok(frame);
            }
            if self.is_abandoned() {
                return Err(DeviceError::Stopped);
            }
        }
        Err(crate::failure("a decoded picture got lost"))
    }

    /// Cuts off padding that the decoder did not mention.
    fn cropped(&self, frame: VideoFrame) -> VideoFrame {
        let (left, top, seen) = frame.crop();
        let size = PhysicalSize::new(
            seen.width.min(self.size.width),
            seen.height.min(self.size.height),
        );
        if size == seen {
            return frame;
        }
        let whole = frame.clone();
        frame.with_crop(left, top, size).unwrap_or(whole)
    }
}

/// The same frame in memory of its own.
fn copied(frame: &VideoFrame) -> Result<VideoFrame, DeviceError> {
    let pixels = read(frame)?;
    let planes = [0, 1, 2].map(|index| {
        pixels
            .plane(index)
            .map(|plane| (plane.data.to_vec(), plane.stride))
            .unwrap_or_default()
    });
    let invalid = |_| crate::failure("a decoded picture is incomplete");
    let copy = VideoFrame::from_planes(pixels.layout(), frame.stored_size(), Planes(planes))
        .map_err(invalid)?;
    let (left, top, size) = frame.crop();
    copy.with_crop(left, top, size).map_err(invalid)
}

struct Planes([(Vec<u8>, u32); 3]);

impl FramePlanes for Planes {
    fn plane(&self, index: usize) -> PixelPlane<'_> {
        let (data, stride) = &self.0[index];
        PixelPlane {
            data,
            stride: *stride,
        }
    }
}

/// On Android, reading a frame never waits.
fn read(frame: &VideoFrame) -> Result<FramePixels, DeviceError> {
    match pin!(frame.read()).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(pixels) => pixels,
        Poll::Pending => Err(DeviceError::Unsupported),
    }
}

pub(super) fn encode(video: &EncodedVideo, outlet: Outlet<Packet>) -> Result<Encoder, DeviceError> {
    let mut format = format(video.codec, video.size);
    format.set_i32("color-format", NV12);
    format.set_i32("bitrate", number(video.bitrate));
    format.set_i32("frame-rate", number(video.frame_rate));
    // Seconds. The plan asks for key frames, so the encoder should not.
    format.set_i32("i-frame-interval", 3600);
    format.set_i32("max-bframes", 0);
    // Frames that the encoder may hold back.
    format.set_i32("latency", 1);
    let color = encoded_color(&read(&video.first)?);
    // The numbers of `MediaFormat.COLOR_*`.
    let standard = match color.matrix {
        YuvMatrix::Bt709 => 1,
        YuvMatrix::Bt601 => 4,
        YuvMatrix::Bt2020 => 6,
    };
    format.set_i32("color-standard", standard);
    format.set_i32(
        "color-range",
        if color.range == YuvRange::Full { 1 } else { 2 },
    );
    // SDR.
    format.set_i32("color-transfer", 3);
    let codec = start(video.codec.into(), Direction::Encode, &format, None)?;
    let packets = Packets {
        codec: video.codec,
        outlet,
        headers: Vec::new(),
        has_whole_headers: false,
        travelers: Travelers::new(),
    };
    Ok(Encoder {
        runner: Runner::new(codec, packets),
        size: video.size,
        color,
        last: None,
        holds_back: false,
    })
}

pub(super) struct Encoder {
    runner: Runner<Packets>,
    size: PhysicalSize,
    /// Of the first picture.
    color: YuvColor,
    /// The time of the last picture, as the codec has it.
    last: Option<u64>,
    /// The encoder keeps pictures until others follow.
    holds_back: bool,
}

impl Work<Picture> for Encoder {
    fn push(&mut self, Picture { frame, is_key }: Picture) -> Result<(), DeviceError> {
        // The first is a key frame anyway.
        if is_key && self.last.is_some() {
            self.prepare_key_frame()?;
        }
        let pixels = read(&frame)?;
        let (last, size, color) = (self.last, self.size, self.color);
        let mut time = 0;
        self.runner.feed(|packets, codec, buffer| {
            let used = draw(&frame, &pixels, (size, color), codec, buffer)?;
            time = packets.travelers.add_later(frame.timestamp(), is_key, last);
            Ok(Filled { size: used, time })
        })?;
        self.last = Some(time);
        Ok(())
    }

    fn finish(&mut self) -> Result<(), DeviceError> {
        self.runner.finish()
    }

    fn poll(&mut self) -> Result<Option<Duration>, DeviceError> {
        let soon = self.runner.poll()?;
        Ok(soon.filter(|_| !self.runner.collector.travelers.is_empty()))
    }
}

impl Encoder {
    /// A request counts for the picture that the encoder starts with next, so
    /// the others have to be out.
    fn prepare_key_frame(&mut self) -> Result<(), DeviceError> {
        let asked = Instant::now();
        while !self.holds_back && !self.runner.collector.travelers.is_empty() {
            self.runner.drain(PATIENCE / 10)?;
            self.holds_back = asked.elapsed() > PATIENCE;
        }
        self.runner.codec.request_key_frame()
    }
}

/// Writes a frame into an input buffer of an encoder, and tells how much of it
/// was used.
fn draw(
    frame: &VideoFrame,
    pixels: &FramePixels,
    (size, color): (PhysicalSize, YuvColor),
    codec: &MediaCodec,
    buffer: &mut [u8],
) -> Result<usize, DeviceError> {
    let too_small = || crate::failure("the buffer of the encoder is too small");
    let (width, height) = (size.width as usize, size.height as usize);
    let (stride, rows) = codec
        .input_format()
        .and_then(|format| {
            let side = |name| usize::try_from(format.i32(name)?).ok();
            // Not every encoder names both.
            Some((side("stride")?, side("slice-height").unwrap_or(height)))
        })
        .map_or((width, height), |(stride, rows)| {
            (stride.max(width), rows.max(height))
        });
    let needed = |stride: usize, rows: usize| stride * rows + stride * (height / 2 - 1) + width;
    // Some name a padding that their buffers do not have.
    let (stride, rows) = if needed(stride, rows) <= buffer.len() {
        (stride, rows)
    } else {
        (width, height)
    };
    if needed(stride, rows) > buffer.len() {
        return Err(too_small());
    }
    let (luma, chroma) = buffer.split_at_mut(stride * rows);
    let to = Nv12 {
        luma,
        chroma,
        stride,
        size,
        color,
    };
    write_nv12(frame, pixels, to);
    Ok(buffer.len().min(stride * rows + stride * rows / 2))
}

/// Makes packets of what an encoder gives.
struct Packets {
    codec: VideoCodec,
    outlet: Outlet<Packet>,
    /// The parameter sets, which the encoder gives once.
    headers: Vec<u8>,
    /// Another header is a new one, and not one more of these.
    has_whole_headers: bool,
    /// Whether each has to be a key frame.
    travelers: Travelers<bool>,
}

impl Collect for Packets {
    fn collect(&mut self, output: Output<'_>) -> Result<(), DeviceError> {
        if output.is_header() {
            if std::mem::take(&mut self.has_whole_headers) {
                self.headers.clear();
            }
            self.headers.extend_from_slice(output.data()?);
            return Ok(());
        }
        self.has_whole_headers = true;
        let is_key = output.is_key_frame();
        let micros = output.time();
        // They come out in the order in which they went in.
        let (time, wants_key) = self
            .travelers
            .take(micros)
            .or_else(|| self.travelers.take_first())
            .unwrap_or((Duration::from_micros(micros), false));
        if wants_key && !is_key {
            // The request was too late for this one.
            output.codec().request_key_frame()?;
        }
        let data = packed(self.codec, is_key, &self.headers, output.data()?);
        self.outlet.send(Packet::new(data, time).with_key(is_key));
        Ok(())
    }

    fn is_abandoned(&self) -> bool {
        self.outlet.is_abandoned()
    }
}

/// A packet in the form that [`encode_video`](crate::encode_video) promises:
/// a key frame has the headers in front, once.
fn packed(codec: VideoCodec, is_key: bool, headers: &[u8], data: &[u8]) -> Vec<u8> {
    let (headers, data) = match codec {
        VideoCodec::H264 | VideoCodec::H265 => (headers, data),
        // Containers leave out the unit that only separates pictures, and
        // `av1C` has four bytes of its own in front of the headers.
        VideoCodec::Av1 => (
            match headers {
                [0x81, _, _, _, rest @ ..] => rest,
                _ => headers,
            },
            data.strip_prefix(&[0x12, 0]).unwrap_or(data),
        ),
        VideoCodec::Vp8 | VideoCodec::Vp9 => (&[][..], data),
    };
    if is_key && sequence(codec, data).is_none() {
        [headers, data].concat()
    } else {
        data.to_vec()
    }
}
