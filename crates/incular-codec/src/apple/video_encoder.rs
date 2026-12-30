//! `VTCompressionSession`: the unit of the chip where it has one for the
//! codec, or else Apple's encoder for the CPU.

#[cfg(target_os = "ios")]
use super::turner::Turner;
use super::{NO_TIME, Status, check, created, from_time, to_time};
use crate::{
    Packet, VideoCodec,
    picture::{Nv12, encoded_color, write_nv12},
    port::Outlet,
    video::{EncodedVideo, Picture},
    worker::Work,
};
use block2::RcBlock;
use incular_platform::{PhysicalSize, device::DeviceError};
use incular_video::{FramePixels, Rotation, VideoFrame, YuvColor, YuvMatrix, YuvRange};
use objc2::rc::autoreleasepool;
use objc2_core_foundation::{
    CFArray, CFBoolean, CFDictionary, CFNumber, CFRetained, CFString, CFType,
};
use objc2_core_media::{
    CMFormatDescription, CMSampleBuffer, CMTime, CMVideoCodecType,
    CMVideoFormatDescriptionGetH264ParameterSetAtIndex,
    CMVideoFormatDescriptionGetHEVCParameterSetAtIndex, kCMSampleAttachmentKey_NotSync,
    kCMVideoCodecType_H264, kCMVideoCodecType_HEVC,
};
use objc2_core_video::{
    CVAttachmentMode, CVPixelBuffer, CVPixelBufferGetBaseAddressOfPlane,
    CVPixelBufferGetBytesPerRowOfPlane, CVPixelBufferGetHeightOfPlane,
    CVPixelBufferGetWidthOfPlane, CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags,
    CVPixelBufferPool, CVPixelBufferUnlockBaseAddress, kCVImageBufferColorPrimaries_ITU_R_709_2,
    kCVImageBufferColorPrimaries_ITU_R_2020, kCVImageBufferColorPrimaries_SMPTE_C,
    kCVImageBufferColorPrimariesKey, kCVImageBufferTransferFunction_ITU_R_709_2,
    kCVImageBufferTransferFunction_ITU_R_2020, kCVImageBufferTransferFunctionKey,
    kCVImageBufferYCbCrMatrix_ITU_R_601_4, kCVImageBufferYCbCrMatrix_ITU_R_709_2,
    kCVImageBufferYCbCrMatrix_ITU_R_2020, kCVImageBufferYCbCrMatrixKey,
    kCVPixelBufferIOSurfacePropertiesKey, kCVPixelBufferPixelFormatTypeKey,
};
use objc2_video_toolbox::{
    VTCompressionSession, VTEncodeInfoFlags, VTSessionSetProperty,
    kVTCompressionPropertyKey_AllowFrameReordering, kVTCompressionPropertyKey_AllowOpenGOP,
    kVTCompressionPropertyKey_AverageBitRate, kVTCompressionPropertyKey_ColorPrimaries,
    kVTCompressionPropertyKey_ExpectedFrameRate, kVTCompressionPropertyKey_MaxKeyFrameInterval,
    kVTCompressionPropertyKey_MaxKeyFrameIntervalDuration, kVTCompressionPropertyKey_ProfileLevel,
    kVTCompressionPropertyKey_RealTime, kVTCompressionPropertyKey_TransferFunction,
    kVTCompressionPropertyKey_YCbCrMatrix, kVTEncodeFrameOptionKey_ForceKeyFrame,
    kVTInvalidSessionErr, kVTProfileLevel_H264_High_AutoLevel, kVTProfileLevel_HEVC_Main_AutoLevel,
};
use std::{
    collections::VecDeque,
    pin::Pin,
    ptr::{NonNull, null, null_mut},
    slice,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicIsize, Ordering},
    },
    task::{Context, Poll, Waker},
    time::Duration,
};

/// How many frames the encoder may work on at a time.
const BUSY: usize = 2;

fn codec_type(codec: VideoCodec) -> Option<CMVideoCodecType> {
    match codec {
        VideoCodec::H264 => Some(kCMVideoCodecType_H264),
        VideoCodec::H265 => Some(kCMVideoCodecType_HEVC),
        VideoCodec::Vp8 | VideoCodec::Vp9 | VideoCodec::Av1 => None,
    }
}

/// Starts one to see: the list that the system has also names encoders that a
/// virtual machine or an old chip then refuses.
pub(super) fn can_encode(codec: VideoCodec) -> bool {
    static KNOWN: [AtomicBool; 2] = [const { AtomicBool::new(false) }; 2];
    let Some(kind) = codec_type(codec) else {
        return false;
    };
    let known = &KNOWN[usize::from(codec == VideoCodec::H265)];
    if known.load(Ordering::Relaxed) {
        return true;
    }
    let can = autoreleasepool(|_| {
        Session::new(kind, PhysicalSize::new(640, 480), YuvRange::Limited)
            .and_then(|session| session.prepare())
            .is_ok()
    });
    // A no may only hold for now, while other apps use the chip.
    known.store(can, Ordering::Relaxed);
    can
}

struct Session(CFRetained<VTCompressionSession>);

impl Drop for Session {
    fn drop(&mut self) {
        // SAFETY: a live session, which nobody uses any more.
        unsafe { self.0.invalidate() };
    }
}

impl Session {
    fn new(
        codec: CMVideoCodecType,
        size: PhysicalSize,
        range: YuvRange,
    ) -> Result<Self, DeviceError> {
        let pixels = match range {
            YuvRange::Limited => *b"420v",
            YuvRange::Full => *b"420f",
        };
        let surface = CFDictionary::<CFString, CFType>::empty();
        // SAFETY: constants of Core Video.
        let keys = unsafe {
            [
                kCVPixelBufferPixelFormatTypeKey,
                kCVPixelBufferIOSurfacePropertiesKey,
            ]
        };
        let attributes = CFDictionary::<CFString, CFType>::from_slices(
            &keys,
            &[
                CFNumber::new_i32(i32::from_be_bytes(pixels)).as_ref(),
                surface.as_ref(),
            ],
        );
        let side = |length: u32| i32::try_from(length).unwrap_or(i32::MAX);
        let mut session = null_mut();
        // SAFETY: the attributes have the types that Core Video names. Without
        // a callback here, each frame brings a block.
        unsafe {
            let status = VTCompressionSession::create(
                None,
                side(size.width),
                side(size.height),
                codec,
                None,
                Some(attributes.as_opaque()),
                None,
                None,
                null_mut(),
                NonNull::from(&mut session),
            );
            created(status, session, "the video encoder did not start").map(Self)
        }
    }

    /// Not every encoder has every property, and works without.
    fn set(&self, key: &CFString, value: &CFType) {
        // SAFETY: the callers give each key a value of its type.
        unsafe { VTSessionSetProperty(self.0.as_ref(), key, Some(value)) };
    }

    fn prepare(&self) -> Result<(), DeviceError> {
        // SAFETY: a plain call.
        let status = unsafe { self.0.prepare_to_encode_frames() };
        check(status, "the video encoder is not ready")
    }

    /// For packets that leave at once, in the order of the frames.
    fn configure(&self, settings: &Settings, colors: &Colors) {
        let (is, is_not) = (CFBoolean::new(true), CFBoolean::new(false));
        let bitrate = CFNumber::new_i64(settings.bitrate.into());
        let frame_rate = CFNumber::new_i64(settings.frame_rate.into());
        let seconds = settings.key_frame_interval.as_secs_f64();
        #[expect(clippy::cast_possible_truncation, reason = "it stops at the largest")]
        let frames = (seconds * f64::from(settings.frame_rate)).ceil() as i32;
        let frames = CFNumber::new_i32(frames.max(1));
        let seconds = CFNumber::new_f64(seconds);
        // SAFETY: constants of VideoToolbox.
        unsafe {
            let profile = match settings.codec {
                VideoCodec::H265 => kVTProfileLevel_HEVC_Main_AutoLevel,
                _ => kVTProfileLevel_H264_High_AutoLevel,
            };
            self.set(kVTCompressionPropertyKey_RealTime, is.as_ref());
            self.set(
                kVTCompressionPropertyKey_AllowFrameReordering,
                is_not.as_ref(),
            );
            self.set(kVTCompressionPropertyKey_AllowOpenGOP, is_not.as_ref());
            self.set(kVTCompressionPropertyKey_ProfileLevel, profile.as_ref());
            self.set(kVTCompressionPropertyKey_AverageBitRate, bitrate.as_ref());
            self.set(
                kVTCompressionPropertyKey_ExpectedFrameRate,
                frame_rate.as_ref(),
            );
            self.set(
                kVTCompressionPropertyKey_MaxKeyFrameInterval,
                frames.as_ref(),
            );
            self.set(
                kVTCompressionPropertyKey_MaxKeyFrameIntervalDuration,
                seconds.as_ref(),
            );
            self.set(
                kVTCompressionPropertyKey_ColorPrimaries,
                colors.primaries.as_ref(),
            );
            self.set(
                kVTCompressionPropertyKey_TransferFunction,
                colors.transfer.as_ref(),
            );
            self.set(
                kVTCompressionPropertyKey_YCbCrMatrix,
                colors.matrix.as_ref(),
            );
        }
    }

    /// `None` when iOS took the encoder away.
    fn buffer(&self) -> Result<Option<CFRetained<CVPixelBuffer>>, DeviceError> {
        // SAFETY: a plain getter.
        let Some(pool) = (unsafe { self.0.pixel_buffer_pool() }) else {
            return Ok(None);
        };
        let mut buffer = null_mut();
        // SAFETY: the pool is live, and gives a reference away.
        unsafe {
            let status =
                CVPixelBufferPool::create_pixel_buffer(None, &pool, NonNull::from(&mut buffer));
            created(status, buffer, "no memory for a frame").map(Some)
        }
    }

    /// Waits until the frames up to `time` are packets.
    fn complete(&self, time: CMTime) {
        // SAFETY: a plain call. The block of a frame gets its error.
        unsafe { self.0.complete_frames(time) };
    }
}

/// What the samples of a video stand for.
struct Colors {
    samples: YuvColor,
    matrix: &'static CFString,
    primaries: CFRetained<CFType>,
    transfer: CFRetained<CFType>,
}

impl Colors {
    fn new(frame: &VideoFrame) -> Self {
        // Frames that the CPU cannot read are for VideoToolbox to convert.
        let samples = read(frame).map_or_else(|_| YuvColor::default(), |it| encoded_color(&it));
        // SAFETY: constants of Core Video.
        let (matrix, primaries, transfer) = unsafe {
            match samples.matrix {
                YuvMatrix::Bt601 => (
                    kCVImageBufferYCbCrMatrix_ITU_R_601_4,
                    kCVImageBufferColorPrimaries_SMPTE_C,
                    kCVImageBufferTransferFunction_ITU_R_709_2,
                ),
                YuvMatrix::Bt709 => (
                    kCVImageBufferYCbCrMatrix_ITU_R_709_2,
                    kCVImageBufferColorPrimaries_ITU_R_709_2,
                    kCVImageBufferTransferFunction_ITU_R_709_2,
                ),
                YuvMatrix::Bt2020 => (
                    kCVImageBufferYCbCrMatrix_ITU_R_2020,
                    kCVImageBufferColorPrimaries_ITU_R_2020,
                    kCVImageBufferTransferFunction_ITU_R_2020,
                ),
            }
        };
        // Cameras and screens know better: many have the colors of Display P3.
        let buffer = frame.pixel_buffer();
        let named = |key: &CFString, usual: &CFString| {
            let own = buffer
                .as_ref()
                // SAFETY: one of Core Video's keys, and the mode is not asked for.
                .and_then(|buffer| unsafe { buffer.attachment(key, null_mut()) });
            own.unwrap_or_else(|| CFRetained::from(AsRef::<CFType>::as_ref(usual)))
        };
        // SAFETY: constants of Core Video.
        let (primaries, transfer) = unsafe {
            (
                named(kCVImageBufferColorPrimariesKey, primaries),
                named(kCVImageBufferTransferFunctionKey, transfer),
            )
        };
        Self {
            samples,
            matrix,
            primaries,
            transfer,
        }
    }

    fn attach(&self, buffer: &CVPixelBuffer) {
        // SAFETY: the keys of Core Video with values of their type.
        unsafe {
            let attach = |key, value| {
                buffer.set_attachment(key, value, CVAttachmentMode::ShouldPropagate);
            };
            attach(kCVImageBufferYCbCrMatrixKey, self.matrix.as_ref());
            attach(kCVImageBufferColorPrimariesKey, &*self.primaries);
            attach(kCVImageBufferTransferFunctionKey, &*self.transfer);
        }
    }
}

/// Frames of this system are readable at once.
fn read(frame: &VideoFrame) -> Result<FramePixels, DeviceError> {
    let mut reading = frame.read();
    match Pin::new(&mut reading).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(pixels) => pixels,
        Poll::Pending => Err(DeviceError::Unavailable),
    }
}

struct Settings {
    codec: VideoCodec,
    kind: CMVideoCodecType,
    size: PhysicalSize,
    bitrate: u32,
    frame_rate: u32,
    key_frame_interval: Duration,
}

/// How many frames the encoder has not answered for.
type Pending = Arc<AtomicIsize>;
type Done = RcBlock<dyn Fn(Status, VTEncodeInfoFlags, *mut CMSampleBuffer)>;

pub(super) struct Encoder {
    settings: Settings,
    colors: Colors,
    session: Session,
    done: Done,
    /// Frames of `session` without an answer.
    pending: Pending,
    outlet: Outlet<Packet>,
    /// The times of the frames that may not be packets yet.
    busy: VecDeque<CMTime>,
    #[cfg(target_os = "ios")]
    turner: Option<Turner>,
}

impl Encoder {
    pub(super) fn open(video: &EncodedVideo, outlet: Outlet<Packet>) -> Result<Self, DeviceError> {
        let settings = Settings {
            codec: video.codec,
            kind: codec_type(video.codec).ok_or(DeviceError::Unsupported)?,
            size: video.size,
            bitrate: video.bitrate,
            frame_rate: video.frame_rate,
            key_frame_interval: video.key_frame_interval,
        };
        autoreleasepool(|_| {
            let colors = Colors::new(&video.first);
            let pending = Pending::default();
            Ok(Self {
                session: start(&settings, &colors)?,
                done: done(settings.codec, outlet.clone(), pending.clone()),
                pending,
                outlet,
                settings,
                colors,
                busy: VecDeque::new(),
                #[cfg(target_os = "ios")]
                turner: Turner::new(),
            })
        })
    }

    /// The error [`kVTInvalidSessionErr`] says that the encoder is gone.
    fn encode(&mut self, frame: &VideoFrame, is_key: bool) -> Result<Status, DeviceError> {
        let Some(buffer) = self.buffer(frame)? else {
            return Ok(kVTInvalidSessionErr);
        };
        let options = is_key.then(|| {
            // SAFETY: a constant of VideoToolbox.
            let key = unsafe { kVTEncodeFrameOptionKey_ForceKeyFrame };
            CFDictionary::<CFString, CFType>::from_slices(&[key], &[CFBoolean::new(true).as_ref()])
        });
        // The answer may come before the call returns.
        self.pending.fetch_add(1, Ordering::Relaxed);
        // SAFETY: the options have the types that VideoToolbox names. The block
        // takes what it is given, and may run on any thread.
        let status = unsafe {
            self.session.0.encode_frame_with_output_handler(
                &buffer,
                to_time(frame.timestamp()),
                NO_TIME,
                options.as_deref().map(CFDictionary::as_opaque),
                null_mut(),
                RcBlock::as_ptr(&self.done),
            )
        };
        if status != 0 {
            // It did not take the frame.
            self.pending.fetch_sub(1, Ordering::Relaxed);
        }
        Ok(status)
    }

    /// The frame upright and in its final size. `None` when iOS took the
    /// encoder away.
    fn buffer(
        &mut self,
        frame: &VideoFrame,
    ) -> Result<Option<CFRetained<CVPixelBuffer>>, DeviceError> {
        let is_whole = frame.crop() == (0, 0, frame.stored_size());
        // VideoToolbox does not know of colors that the app corrected.
        let is_ready = is_whole && frame.size() == self.settings.size && frame.color().is_none();
        let Some(buffer) = frame.pixel_buffer().filter(|_| is_ready) else {
            return self.copy(frame);
        };
        if frame.rotation() == Rotation::None {
            return Ok(Some(buffer));
        }
        #[cfg(target_os = "ios")]
        if let Some(turner) = &self.turner {
            let Some(target) = self.session.buffer()? else {
                return Ok(None);
            };
            if turner.turn(&buffer, frame.rotation(), &target) {
                return Ok(Some(target));
            }
            // Not on this device, or in the simulator.
            self.turner = None;
        }
        self.copy(frame)
    }

    fn copy(
        &mut self,
        frame: &VideoFrame,
    ) -> Result<Option<CFRetained<CVPixelBuffer>>, DeviceError> {
        let pixels = read(frame)?;
        let Some(target) = self.session.buffer()? else {
            return Ok(None);
        };
        write(
            frame,
            &pixels,
            &target,
            self.settings.size,
            self.colors.samples,
        )?;
        self.colors.attach(&target);
        Ok(Some(target))
    }

    fn push_frame(&mut self, picture: &Picture) -> Result<(), DeviceError> {
        let mut status = self.encode(&picture.frame, picture.is_key)?;
        // iOS takes the encoder away while the app is in the background.
        if status == kVTInvalidSessionErr {
            self.finish_frames();
            // Until it is back in front there may be no other, so this frame
            // goes. The first that a new one takes becomes a key frame.
            let Ok(session) = start(&self.settings, &self.colors) else {
                self.outlet.lose();
                return Ok(());
            };
            self.session = session;
            self.pending = Pending::default();
            let codec = self.settings.codec;
            self.done = done(codec, self.outlet.clone(), self.pending.clone());
            status = self.encode(&picture.frame, true)?;
            if status == kVTInvalidSessionErr {
                self.outlet.lose();
                return Ok(());
            }
        }
        check(status, "the video cannot be encoded")?;
        self.busy.push_back(to_time(picture.frame.timestamp()));
        if self.busy.len() > BUSY
            && let Some(first) = self.busy.pop_front()
        {
            self.session.complete(first);
        }
        Ok(())
    }

    fn finish_frames(&mut self) {
        if !self.busy.is_empty() {
            self.busy.clear();
            // Without a time it waits for all.
            self.session.complete(NO_TIME);
            // Those without an answer are gone, like the encoder that had them.
            if self.pending.swap(0, Ordering::Relaxed) > 0 {
                self.outlet.lose();
            }
        }
    }
}

impl Work<Picture> for Encoder {
    fn push(&mut self, picture: Picture) -> Result<(), DeviceError> {
        // The thread has no pool of its own for what Apple's calls leave.
        autoreleasepool(|_| self.push_frame(&picture))
    }

    fn finish(&mut self) -> Result<(), DeviceError> {
        autoreleasepool(|_| self.finish_frames());
        Ok(())
    }

    /// An encoder may wait for more frames to choose from, which a live video
    /// has no time for.
    fn poll(&mut self) -> Result<Option<Duration>, DeviceError> {
        autoreleasepool(|_| self.finish_frames());
        Ok(None)
    }
}

fn start(settings: &Settings, colors: &Colors) -> Result<Session, DeviceError> {
    let session = Session::new(settings.kind, settings.size, colors.samples.range)?;
    session.configure(settings, colors);
    session.prepare()?;
    Ok(session)
}

/// Sends the packets from whatever thread VideoToolbox has them on.
fn done(codec: VideoCodec, outlet: Outlet<Packet>, pending: Pending) -> Done {
    RcBlock::new(move |status, _flags, sample: *mut CMSampleBuffer| {
        // The frame stays without an answer, which counts as lost. The next one
        // finds out too, and starts a new encoder.
        if status == kVTInvalidSessionErr {
            return;
        }
        let made = check(status, "the video cannot be encoded").and_then(|()| {
            // SAFETY: null, or a buffer that lives through this call.
            let sample = unsafe { sample.as_ref() };
            sample.map(|sample| packet(codec, sample)).transpose()
        });
        match made {
            Ok(Some(packet)) => outlet.send(packet),
            // It left the frame out.
            Ok(None) => {}
            Err(error) => outlet.fail(error),
        }
        pending.fetch_sub(1, Ordering::Relaxed);
    })
}

/// In Annex B, with the headers in front of a key frame.
fn packet(codec: VideoCodec, sample: &CMSampleBuffer) -> Result<Packet, DeviceError> {
    // SAFETY: plain getters.
    let (block, format, time) = unsafe {
        (
            sample.data_buffer(),
            sample.format_description(),
            sample.presentation_time_stamp(),
        )
    };
    let (Some(block), Some(format)) = (block, format) else {
        return Err(crate::failure("the video encoder made an empty packet"));
    };
    let is_key = is_key(sample);
    let mut data = Vec::new();
    if is_key {
        append_headers(codec, &format, &mut data)?;
    }
    let start = data.len();
    // SAFETY: a plain getter.
    let length = unsafe { block.data_length() };
    data.resize(start + length, 0);
    // SAFETY: there is room for as much as is asked for.
    let status =
        unsafe { block.copy_data_bytes(0, length, NonNull::from(&mut data[start..]).cast()) };
    check(status, "a packet cannot be read")?;
    lengths_to_start_codes(&mut data[start..])
        .ok_or_else(|| crate::failure("the video encoder made a damaged packet"))?;
    Ok(Packet::new(data, from_time(time)).with_key(is_key))
}

/// Each unit follows its length in 4 bytes, which is as long as a start code.
fn lengths_to_start_codes(mut units: &mut [u8]) -> Option<()> {
    while !units.is_empty() {
        let (length, rest) = units.split_first_chunk_mut::<4>()?;
        let unit = u32::from_be_bytes(*length) as usize;
        *length = [0, 0, 0, 1];
        (_, units) = rest.split_at_mut_checked(unit)?;
    }
    Some(())
}

fn is_key(sample: &CMSampleBuffer) -> bool {
    // SAFETY: Core Media has one dictionary for each sample there, whose keys
    // are strings.
    let attachments = unsafe {
        sample.sample_attachments_array(false).map(|array| {
            CFRetained::cast_unchecked::<CFArray<CFDictionary<CFString, CFType>>>(array)
        })
    };
    // SAFETY: a constant of Core Media.
    let not_sync = unsafe { kCMSampleAttachmentKey_NotSync };
    let is_not = attachments
        .and_then(|array| array.get(0))
        .and_then(|sample| sample.get(not_sync))
        .and_then(|value| value.downcast_ref::<CFBoolean>().map(CFBoolean::as_bool));
    !is_not.unwrap_or(false)
}

fn append_headers(
    codec: VideoCodec,
    format: &CMFormatDescription,
    data: &mut Vec<u8>,
) -> Result<(), DeviceError> {
    let get = if codec == VideoCodec::H265 {
        CMVideoFormatDescriptionGetHEVCParameterSetAtIndex
    } else {
        CMVideoFormatDescriptionGetH264ParameterSetAtIndex
    };
    let mut index = 0;
    loop {
        let (mut start, mut length, mut count, mut length_size) = (null(), 0, 0, 0);
        // SAFETY: all that it writes to are locals.
        let status = unsafe {
            get(
                format,
                index,
                &raw mut start,
                &raw mut length,
                &raw mut count,
                &raw mut length_size,
            )
        };
        check(status, "the headers of the video cannot be read")?;
        if length_size != 4 || start.is_null() {
            return Err(crate::failure("the headers of the video are odd"));
        }
        data.extend_from_slice(&[0, 0, 0, 1]);
        // SAFETY: the format owns so many bytes there, and lives on.
        data.extend_from_slice(unsafe { slice::from_raw_parts(start, length) });
        index += 1;
        if index >= count {
            return Ok(());
        }
    }
}

/// A buffer locked for writing.
struct Writable<'a>(&'a CVPixelBuffer);

impl<'a> Writable<'a> {
    fn new(buffer: &'a CVPixelBuffer) -> Result<Self, DeviceError> {
        // SAFETY: a live buffer, which `drop` unlocks.
        let status = unsafe { CVPixelBufferLockBaseAddress(buffer, CVPixelBufferLockFlags(0)) };
        check(status, "a frame cannot be written")?;
        Ok(Self(buffer))
    }

    /// The memory of brightness and of colors, each with the bytes from one row
    /// to the next. `None` if they are smaller than the picture.
    fn planes(&mut self, size: PhysicalSize) -> Option<[(&mut [u8], usize); 2]> {
        let (width, height) = (size.width as usize, size.height as usize);
        let plane = |index, columns, rows| {
            let start = CVPixelBufferGetBaseAddressOfPlane(self.0, index).cast::<u8>();
            let stride = CVPixelBufferGetBytesPerRowOfPlane(self.0, index);
            let fits = CVPixelBufferGetWidthOfPlane(self.0, index) >= columns
                && CVPixelBufferGetHeightOfPlane(self.0, index) >= rows;
            if start.is_null() || !fits {
                return None;
            }
            // SAFETY: the buffer is locked, so the plane has so many bytes. It
            // is new, so nobody else has it, and the planes do not overlap.
            let memory = unsafe { slice::from_raw_parts_mut(start, stride * rows) };
            Some((memory, stride))
        };
        Some([plane(0, width, height)?, plane(1, width / 2, height / 2)?])
    }
}

impl Drop for Writable<'_> {
    fn drop(&mut self) {
        // SAFETY: `new` locked it with the same flags.
        unsafe { CVPixelBufferUnlockBaseAddress(self.0, CVPixelBufferLockFlags(0)) };
    }
}

fn write(
    frame: &VideoFrame,
    pixels: &FramePixels,
    target: &CVPixelBuffer,
    size: PhysicalSize,
    color: YuvColor,
) -> Result<(), DeviceError> {
    let mut target = Writable::new(target)?;
    let [(luma, stride), (chroma, chroma_stride)] = target
        .planes(size)
        .ok_or_else(|| crate::failure("the video encoder's frames are too small"))?;
    let mut draw = |chroma: &mut [u8]| {
        let to = Nv12 {
            luma,
            chroma,
            stride,
            size,
            color,
        };
        write_nv12(frame, pixels, to);
    };
    if stride == chroma_stride {
        draw(chroma);
        return Ok(());
    }
    let width = size.width as usize;
    let mut colors = vec![0; stride * (size.height as usize / 2)];
    draw(&mut colors);
    let rows = chroma.chunks_mut(chroma_stride).zip(colors.chunks(stride));
    for (to, from) in rows {
        to[..width].copy_from_slice(&from[..width]);
    }
    Ok(())
}
