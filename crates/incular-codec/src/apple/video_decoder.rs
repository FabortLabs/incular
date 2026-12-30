//! `VTDecompressionSession`: the unit of the chip where it has one for the
//! codec, or else Apple's decoder for the CPU.

use super::{
    Status, check, created, from_time,
    video_format::{Format, format, is_full_range, parameter_sets, sample},
};
use crate::{
    Packet, VideoCodec,
    bitstream::{Sequence, units},
    port::Outlet,
    video::DecodedVideo,
    worker::Work,
};
use block2::RcBlock;
use incular_platform::{PhysicalSize, device::DeviceError};
use incular_video::VideoFrame;
use objc2::rc::autoreleasepool;
use objc2_core_foundation::{CFBoolean, CFDictionary, CFNumber, CFRetained, CFString, CFType};
use objc2_core_media::{
    CMFormatDescription, CMSampleBuffer, CMTime, CMVideoCodecType, kCMVideoCodecType_AV1,
    kCMVideoCodecType_VP9,
};
use objc2_core_video::{
    CVImageBuffer, kCVPixelBufferIOSurfacePropertiesKey, kCVPixelBufferMetalCompatibilityKey,
    kCVPixelBufferPixelFormatTypeKey,
};
use objc2_video_toolbox::{
    VTDecodeFrameFlags, VTDecodeInfoFlags, VTDecompressionSession, VTIsHardwareDecodeSupported,
    kVTInvalidSessionErr,
};
use std::{
    ptr::{NonNull, null, null_mut},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

/// Macs have a decoder for VP9 that they load only when asked.
fn prepare_vp9() {
    #[cfg(target_os = "macos")]
    // SAFETY: it may be called at any time and as often as one likes.
    unsafe {
        objc2_video_toolbox::VTRegisterSupplementalVideoDecoderIfAvailable(kCMVideoCodecType_VP9);
    }
}

fn has_unit(codec: CMVideoCodecType) -> bool {
    // SAFETY: a plain query.
    unsafe { VTIsHardwareDecodeSupported(codec) }
}

pub(super) fn has_vp9() -> bool {
    prepare_vp9();
    if has_unit(kCMVideoCodecType_VP9) {
        return true;
    }
    // There is no question for the decoder on the CPU, so try it.
    let sequence = Sequence {
        size: PhysicalSize::new(640, 360),
        bit_depth: 8,
        profile: 0,
        reordered: 0,
        name: "vp09.00.21.08".into(),
    };
    autoreleasepool(|_| {
        format(VideoCodec::Vp9, &sequence, &[])
            .and_then(|format| Session::new(&format, false))
            .is_ok()
    })
}

pub(super) fn has_av1() -> bool {
    has_unit(kCMVideoCodecType_AV1)
}

struct Session(CFRetained<VTDecompressionSession>);

impl Drop for Session {
    fn drop(&mut self) {
        // SAFETY: a live session, which nobody uses any more.
        unsafe { self.0.invalidate() };
    }
}

impl Session {
    /// The frames come in memory that the GPU opens.
    fn new(format: &CMFormatDescription, is_deep: bool) -> Result<Self, DeviceError> {
        let pixels = match (is_deep, is_full_range(format)) {
            (false, false) => *b"420v",
            (false, true) => *b"420f",
            (true, false) => *b"x420",
            (true, true) => *b"xf20",
        };
        let surface = CFDictionary::<CFString, CFType>::empty();
        // SAFETY: constants of Core Video.
        let keys = unsafe {
            [
                kCVPixelBufferPixelFormatTypeKey,
                kCVPixelBufferIOSurfacePropertiesKey,
                kCVPixelBufferMetalCompatibilityKey,
            ]
        };
        let attributes = CFDictionary::<CFString, CFType>::from_slices(
            &keys,
            &[
                CFNumber::new_i32(i32::from_be_bytes(pixels)).as_ref(),
                surface.as_ref(),
                CFBoolean::new(true).as_ref(),
            ],
        );
        let mut session = null_mut();
        // SAFETY: the attributes have the types that Core Video names. Without
        // a callback here, each frame brings a block.
        unsafe {
            let status = VTDecompressionSession::create(
                None,
                format,
                None,
                Some(attributes.as_opaque()),
                null(),
                NonNull::from(&mut session),
            );
            created(status, session, "the video decoder did not start").map(Self)
        }
    }

    /// Returns when the frames of `sample` were handed to `shown`.
    fn decode(&self, sample: &CMSampleBuffer, shown: &Shown) -> Status {
        // SAFETY: the block takes what VideoToolbox gives it, and may run on
        // any thread. Without a flag the frame is ready before this returns.
        unsafe {
            self.0.decode_frame_with_output_handler(
                sample,
                VTDecodeFrameFlags(0),
                null_mut(),
                RcBlock::as_ptr(shown),
            )
        }
    }

    /// Hands over what the decoder held back.
    fn drain(&self) {
        // SAFETY: plain calls. Failures concern single frames, whose block
        // gets them too.
        unsafe {
            self.0.finish_delayed_frames();
            self.0.wait_for_asynchronous_frames();
        }
    }
}

type Shown = RcBlock<dyn Fn(Status, VTDecodeInfoFlags, *mut CVImageBuffer, CMTime, CMTime)>;

/// What came out since the last look, in the order of the packets.
#[derive(Clone, Default)]
struct Decoded(Arc<Mutex<Output>>);

#[derive(Default)]
struct Output {
    frames: Vec<VideoFrame>,
    error: Status,
}

impl Decoded {
    fn lock(&self) -> MutexGuard<'_, Output> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn block(&self, size: PhysicalSize) -> Shown {
        let decoded = self.clone();
        RcBlock::new(
            move |status, _flags, picture: *mut CVImageBuffer, time, _duration| {
                let mut output = decoded.lock();
                if status != 0 {
                    output.error = status;
                }
                // There is none after an error, or for a frame that was dropped.
                if let Some(picture) = NonNull::new(picture) {
                    // SAFETY: a live buffer, which the frame keeps alive.
                    let picture = unsafe { CFRetained::retain(picture) };
                    let frame = VideoFrame::from_pixel_buffer(picture);
                    let cropped = frame.clone().with_crop(0, 0, size);
                    output
                        .frames
                        .push(cropped.unwrap_or(frame).with_timestamp(from_time(time)));
                }
            },
        )
    }
}

pub(super) struct Decoder {
    codec: VideoCodec,
    sequence: Sequence,
    /// The headers that `format` was made of.
    sets: Vec<Vec<u8>>,
    format: Format,
    session: Session,
    decoded: Decoded,
    shown: Shown,
    outlet: Outlet<VideoFrame>,
    /// Frames that others may have to come before, by timestamp.
    held: Vec<VideoFrame>,
    /// The session is new, and so has no frames to refer to.
    is_fresh: bool,
    skips_leading: bool,
}

impl Decoder {
    pub(super) fn open(
        video: &DecodedVideo,
        outlet: Outlet<VideoFrame>,
    ) -> Result<Self, DeviceError> {
        match video.codec {
            VideoCodec::Vp9 => prepare_vp9(),
            VideoCodec::Av1 if !has_av1() => return Err(DeviceError::Unsupported),
            _ => {}
        }
        let key = video.first.data();
        let format = format(video.codec, &video.sequence, key)?;
        let decoded = Decoded::default();
        Ok(Self {
            codec: video.codec,
            sets: owned(&parameter_sets(video.codec, key)),
            session: Session::new(&format, video.sequence.bit_depth > 8)?,
            shown: decoded.block(video.sequence.size),
            sequence: video.sequence.clone(),
            format,
            decoded,
            outlet,
            held: Vec::new(),
            is_fresh: true,
            skips_leading: true,
        })
    }

    fn open_session(&mut self) -> Result<(), DeviceError> {
        self.session = Session::new(&self.format, self.sequence.bit_depth > 8)?;
        self.is_fresh = true;
        self.skips_leading = true;
        Ok(())
    }

    /// Takes over the headers of a key frame, which may change while the size
    /// stays.
    fn renew_format(&mut self, key: &[u8]) -> Result<(), DeviceError> {
        let sets = parameter_sets(self.codec, key);
        if self.sets == sets {
            return Ok(());
        }
        self.format = format(self.codec, &self.sequence, key)?;
        self.sets = owned(&sets);
        // SAFETY: a plain query.
        if !unsafe { self.session.0.can_accept_format_description(&self.format) } {
            self.drain()?;
            self.open_session()?;
        }
        Ok(())
    }

    /// The type of the first unit with a picture. `None` if this is not H.265.
    fn picture_kind(&self, packet: &Packet) -> Option<u8> {
        if self.codec != VideoCodec::H265 {
            return None;
        }
        units(packet.data())
            .map(|unit| unit[0] >> 1 & 0x3f)
            .find(|kind| *kind < 32)
    }

    /// H.265 may have pictures after a key frame that are shown before it and
    /// refer to what was before it. Nobody can decode them at the start.
    fn is_undecodable(&mut self, packet: &Packet) -> bool {
        match self.picture_kind(packet) {
            // Where two videos were joined.
            Some(16..=18) => self.skips_leading = true,
            Some(19..=21) => self.skips_leading &= self.is_fresh,
            Some(8 | 9) => return self.skips_leading,
            _ => {}
        }
        false
    }

    fn decode(&mut self, packet: &Packet) -> Result<(), DeviceError> {
        if packet.is_key() {
            self.renew_format(packet.data())?;
            // Of H.265, only IDR pictures end what was before them. If another
            // is earlier than that, the video starts again.
            let is_end = match self.picture_kind(packet) {
                Some(kind) => {
                    matches!(kind, 19 | 20)
                        || self
                            .held
                            .last()
                            .is_some_and(|held| packet.timestamp() < held.timestamp())
                }
                None => true,
            };
            if is_end {
                self.show_held(0);
            }
        } else if self.is_fresh {
            return Ok(());
        }
        if self.is_undecodable(packet) {
            return Ok(());
        }
        let Some(sample) = sample(self.codec, packet, &self.format, &self.sets)? else {
            return Ok(());
        };
        let mut status = self.try_decode(&sample);
        // iOS takes the decoder away while the app is in the background. A new
        // one needs a key frame.
        if status == kVTInvalidSessionErr {
            // That may fail until the app is back in front.
            if self.open_session().is_err() || !packet.is_key() {
                self.is_fresh = true;
                self.outlet.lose();
                return Ok(());
            }
            status = self.try_decode(&sample);
            if status == kVTInvalidSessionErr {
                self.outlet.lose();
                return Ok(());
            }
        }
        check(status, "the video cannot be decoded")?;
        self.is_fresh = false;
        self.collect();
        Ok(())
    }

    /// The error may come back from the call or with the frame.
    fn try_decode(&self, sample: &CMSampleBuffer) -> Status {
        let status = self.session.decode(sample, &self.shown);
        let with_frame = std::mem::take(&mut self.decoded.lock().error);
        if status == 0 { with_frame } else { status }
    }

    /// VideoToolbox hands the frames over in the order of the packets.
    fn collect(&mut self) {
        let frames = std::mem::take(&mut self.decoded.lock().frames);
        for frame in frames {
            let earlier = |held: &VideoFrame| held.timestamp() <= frame.timestamp();
            let place = self.held.partition_point(earlier);
            self.held.insert(place, frame);
        }
        self.show_held(self.sequence.reordered.into());
    }

    /// Sends all but the last `keep`.
    fn show_held(&mut self, keep: usize) {
        let count = self.held.len().saturating_sub(keep);
        for frame in self.held.drain(..count) {
            self.outlet.send(frame);
        }
    }

    /// Collects what the session still has.
    fn drain(&mut self) -> Result<(), DeviceError> {
        self.session.drain();
        let status = std::mem::take(&mut self.decoded.lock().error);
        self.collect();
        // A decoder that iOS took away has nothing left.
        if status == kVTInvalidSessionErr {
            return Ok(());
        }
        check(status, "the last frames cannot be decoded")
    }
}

fn owned(sets: &[&[u8]]) -> Vec<Vec<u8>> {
    sets.iter().map(|set| set.to_vec()).collect()
}

impl Work<Packet> for Decoder {
    fn push(&mut self, packet: Packet) -> Result<(), DeviceError> {
        // The thread has no pool of its own for what Apple's calls leave.
        autoreleasepool(|_| self.decode(&packet))
    }

    fn finish(&mut self) -> Result<(), DeviceError> {
        autoreleasepool(|_| {
            self.drain()?;
            self.show_held(0);
            Ok(())
        })
    }
}
