//! Compressed video to frames in our memory, by the decoders that Windows
//! brings and those from its store.

use super::{
    sample::{self, Times},
    transform::{Client, Device, Machine, Search},
    video_type,
};
use crate::{Packet, VideoCodec, port::Outlet, video::DecodedVideo};
use incular_platform::{PhysicalSize, device::DeviceError};
use incular_video::{
    FramePlanes, PixelPlane, VideoFrame, YuvColor, YuvLayout, YuvMatrix, YuvRange,
};
use std::{
    sync::{Arc, Mutex, PoisonError, Weak},
    time::Duration,
};
use windows::{
    Win32::{
        Foundation::E_FAIL,
        Media::MediaFoundation::{
            IMF2DBuffer, IMFMediaType, IMFSample, MF_E_INVALIDMEDIATYPE, MF_LOW_LATENCY,
            MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_SIZE, MF_MT_INTERLACE_MODE,
            MF_MT_MINIMUM_DISPLAY_APERTURE, MF_MT_SUBTYPE, MF_MT_VIDEO_NOMINAL_RANGE,
            MF_MT_YUV_MATRIX, MFMediaType_Video, MFNominalRange, MFNominalRange_0_255,
            MFT_CATEGORY_VIDEO_DECODER, MFT_REGISTER_TYPE_INFO, MFVideoFormat_NV12,
            MFVideoFormat_P010, MFVideoInterlace_MixedInterlaceOrProgressive,
            MFVideoTransferMatrix, MFVideoTransferMatrix_BT601, MFVideoTransferMatrix_BT2020_10,
            MFVideoTransferMatrix_BT2020_12, MFVideoTransferMatrix_SMPTE240M,
        },
    },
    core::{Error, Interface as _, Result},
};

/// Whether one can be set up, for a common size.
pub(super) fn exists(codec: VideoCodec) -> bool {
    let stream = Stream {
        codec,
        size: PhysicalSize::new(1280, 720),
        is_deep: false,
        is_in_order: false,
    };
    search(codec).first(|device| stream.set_up(&device)).is_ok()
}

pub(super) fn open(
    video: &DecodedVideo,
    outlet: &Outlet<VideoFrame>,
) -> std::result::Result<Machine<Decoder>, DeviceError> {
    let stream = Stream {
        codec: video.codec,
        size: video.sequence.size,
        is_deep: video.sequence.bit_depth > 8,
        is_in_order: video.sequence.reordered == 0,
    };
    search(video.codec).first(|device| {
        let format = stream.set_up(&device)?;
        let decoder = Decoder {
            outlet: outlet.clone(),
            stream,
            format,
            times: Times::default(),
            pool: Pool::default(),
        };
        Machine::start(device, decoder)
    })
}

fn search(codec: VideoCodec) -> Search {
    Search {
        category: MFT_CATEGORY_VIDEO_DECODER,
        input: Some(MFT_REGISTER_TYPE_INFO {
            guidMajorType: MFMediaType_Video,
            guidSubtype: super::subtype(codec),
        }),
        output: None,
        // Those give their frames in memory of the GPU.
        hardware: false,
    }
}

/// What is known of the video before it is decoded.
#[derive(Clone, Copy)]
struct Stream {
    codec: VideoCodec,
    size: PhysicalSize,
    /// More than 8 bits a sample.
    is_deep: bool,
    /// Each frame can be shown before the next one is decoded.
    is_in_order: bool,
}

impl Stream {
    fn set_up(&self, device: &Device) -> Result<Format> {
        let input = video_type(super::subtype(self.codec), self.size)?;
        // SAFETY: plain setters.
        unsafe {
            input.SetUINT32(
                &MF_MT_INTERLACE_MODE,
                MFVideoInterlace_MixedInterlaceOrProgressive
                    .0
                    .cast_unsigned(),
            )?;
            // Otherwise it waits for a few more frames. Not all can do without.
            if self.is_in_order
                && let Ok(traits) = device.transform.GetAttributes()
            {
                let _ = traits.SetUINT32(&MF_LOW_LATENCY, 1);
            }
        }
        device.set_input(&input)?;
        self.choose(device)
    }

    /// Takes the output that keeps all bits of the samples, if there is a
    /// choice.
    fn choose(&self, device: &Device) -> Result<Format> {
        let wanted = if self.is_deep {
            MFVideoFormat_P010
        } else {
            MFVideoFormat_NV12
        };
        let mut chosen = None;
        for kind in device.outputs() {
            // SAFETY: a plain getter.
            let subtype = unsafe { kind.GetGUID(&MF_MT_SUBTYPE)? };
            if subtype == wanted {
                chosen = Some(kind);
                break;
            }
            if subtype == MFVideoFormat_NV12 || subtype == MFVideoFormat_P010 {
                chosen.get_or_insert(kind);
            }
        }
        let chosen = chosen.ok_or(MF_E_INVALIDMEDIATYPE)?;
        device.set_output(&chosen)?;
        Format::read(&chosen, self.size)
    }
}

/// How the frames lie in memory.
#[derive(Clone, Copy)]
struct Format {
    layout: YuvLayout,
    /// With padding.
    size: PhysicalSize,
    /// Bytes from one row to the next.
    stride: u32,
    /// The part to show.
    crop: (u32, u32, PhysicalSize),
    color: YuvColor,
}

impl Format {
    /// `shown` is what the headers of the video say.
    fn read(kind: &IMFMediaType, shown: PhysicalSize) -> Result<Self> {
        // SAFETY: plain getters.
        let (subtype, size, stride, matrix, range) = unsafe {
            (
                kind.GetGUID(&MF_MT_SUBTYPE)?,
                kind.GetUINT64(&MF_MT_FRAME_SIZE)?,
                kind.GetUINT32(&MF_MT_DEFAULT_STRIDE).unwrap_or(0),
                kind.GetUINT32(&MF_MT_YUV_MATRIX).unwrap_or(0),
                kind.GetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE).unwrap_or(0),
            )
        };
        let size = PhysicalSize::new((size >> 32) as u32, size as u32);
        let layout = if subtype == MFVideoFormat_P010 {
            YuvLayout::P010
        } else {
            YuvLayout::Nv12
        };
        let tight = tight(layout, size);
        let is_inside = |(x, y, part): &(u32, u32, PhysicalSize)| {
            let ends = |start: u32, length: u32, all| {
                length > 0 && start.checked_add(length).is_some_and(|end| end <= all)
            };
            ends(*x, part.width, size.width) && ends(*y, part.height, size.height)
        };
        Ok(Self {
            layout,
            size,
            // It is signed: upside down pictures have a negative one, but these
            // are never YUV.
            stride: if (tight..=i32::MAX.cast_unsigned()).contains(&stride) {
                stride
            } else {
                tight
            },
            crop: aperture(kind)
                .filter(is_inside)
                .or(Some((0, 0, shown)).filter(is_inside))
                .unwrap_or((0, 0, size)),
            color: color(matrix.cast_signed(), range.cast_signed()),
        })
    }
}

/// The bytes of a row of `size` without padding.
const fn tight(layout: YuvLayout, size: PhysicalSize) -> u32 {
    match layout {
        YuvLayout::P010 => size.width.saturating_mul(2),
        _ => size.width,
    }
}

/// The part of the picture that is meant to be seen: an `MFVideoArea`.
fn aperture(kind: &IMFMediaType) -> Option<(u32, u32, PhysicalSize)> {
    let mut area = [0; 16];
    // SAFETY: the call writes no more than the array holds.
    unsafe {
        kind.GetBlob(&MF_MT_MINIMUM_DISPLAY_APERTURE, &mut area, None)
            .ok()?;
    }
    // Two offsets, each a fraction and a whole number, and two sides.
    let [_, _, x_low, x_high, _, _, y_low, y_high, sides @ ..] = area;
    let [width, height] = sides.as_chunks::<4>().0 else {
        return None;
    };
    Some((
        i16::from_le_bytes([x_low, x_high]).try_into().ok()?,
        i16::from_le_bytes([y_low, y_high]).try_into().ok()?,
        PhysicalSize::new(u32::from_le_bytes(*width), u32::from_le_bytes(*height)),
    ))
}

/// Videos that do not tell are nearly always BT.709 with limited range.
fn color(matrix: i32, range: i32) -> YuvColor {
    let is_one_of =
        |known: [MFVideoTransferMatrix; 2]| known.contains(&MFVideoTransferMatrix(matrix));
    let matrix = if is_one_of([MFVideoTransferMatrix_BT601, MFVideoTransferMatrix_SMPTE240M]) {
        YuvMatrix::Bt601
    } else if is_one_of([
        MFVideoTransferMatrix_BT2020_10,
        MFVideoTransferMatrix_BT2020_12,
    ]) {
        YuvMatrix::Bt2020
    } else {
        YuvMatrix::Bt709
    };
    let range = if MFNominalRange(range) == MFNominalRange_0_255 {
        YuvRange::Full
    } else {
        YuvRange::Limited
    };
    YuvColor { matrix, range }
}

pub(super) struct Decoder {
    outlet: Outlet<VideoFrame>,
    stream: Stream,
    format: Format,
    times: Times,
    pool: Pool,
}

impl Client for Decoder {
    type Input = Packet;

    fn give(
        &mut self,
        _device: &Device,
        packet: Packet,
    ) -> std::result::Result<IMFSample, DeviceError> {
        let data = packet.data();
        sample::filled(data.len(), 0, |bytes| bytes.copy_from_slice(data))
            .and_then(|sample| {
                self.times
                    .stamp(&sample, packet.timestamp(), Duration::ZERO)?;
                Ok(sample)
            })
            .map_err(|cause| super::error(&cause))
    }

    fn take(&mut self, _device: &Device, sample: &IMFSample) -> Result<()> {
        let Format {
            layout,
            size,
            crop: (x, y, shown),
            color,
            ..
        } = self.format;
        let picture = self.copy(sample)?;
        let frame = VideoFrame::from_planes(layout, size, picture)
            .and_then(|frame| frame.with_crop(x, y, shown))
            .map_err(|short| Error::new(E_FAIL, short.to_string()))?;
        // SAFETY: a plain getter.
        let ticks = unsafe { sample.GetSampleTime() }.ok();
        self.outlet.send(
            frame
                .with_color(color)
                .with_timestamp(self.times.find(ticks)),
        );
        Ok(())
    }

    fn renew(&mut self, device: &Device) -> Result<()> {
        self.format = self.stream.choose(device)?;
        Ok(())
    }

    fn is_abandoned(&self) -> bool {
        self.outlet.is_abandoned()
    }
}

impl Decoder {
    /// The decoder writes over its own memory with the next frame.
    fn copy(&self, sample: &IMFSample) -> Result<Picture> {
        let Format {
            layout,
            size,
            stride,
            ..
        } = self.format;
        let mut picture = self.pool.take();
        // SAFETY: a call with live objects.
        let rows = unsafe { sample.ConvertToContiguousBuffer()?.cast::<IMF2DBuffer>() };
        if let Ok(rows) = rows {
            // It has a layout of its own, but copies its rows without padding.
            // SAFETY: the call writes no more than the vector holds.
            unsafe {
                picture
                    .bytes
                    .resize(rows.GetContiguousLength()? as usize, 0);
                rows.ContiguousCopyTo(&mut picture.bytes)?;
            }
            picture.stride = tight(layout, size);
        } else {
            sample::read(sample, |bytes| {
                picture.bytes.clear();
                picture.bytes.extend_from_slice(bytes);
            })?;
            picture.stride = stride;
        }
        picture.color = picture.stride as usize * rows_of_luma(&picture, size.height);
        Ok(picture)
    }
}

/// Decoders work on whole blocks, and some have rows for them behind the
/// brightness without counting them in the size.
fn rows_of_luma(picture: &Picture, height: u32) -> usize {
    let whole = height.next_multiple_of(16) as usize;
    if picture.bytes.len() >= picture.stride as usize * whole / 2 * 3 {
        whole
    } else {
        height as usize
    }
}

/// How many unused pictures to keep.
const SPARE: usize = 4;

type Pictures = Mutex<Vec<Vec<u8>>>;

/// Memory for pictures that is used again.
#[derive(Default)]
struct Pool(Arc<Pictures>);

impl Pool {
    fn take(&self) -> Picture {
        let mut spare = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        Picture {
            bytes: spare.pop().unwrap_or_default(),
            stride: 0,
            color: 0,
            pool: Arc::downgrade(&self.0),
        }
    }
}

struct Picture {
    bytes: Vec<u8>,
    stride: u32,
    /// Where the second plane starts.
    color: usize,
    pool: Weak<Pictures>,
}

impl FramePlanes for Picture {
    fn plane(&self, index: usize) -> PixelPlane<'_> {
        let start = if index == 0 { 0 } else { self.color };
        PixelPlane {
            data: self.bytes.get(start..).unwrap_or_default(),
            stride: self.stride,
        }
    }
}

impl Drop for Picture {
    fn drop(&mut self) {
        if let Some(pool) = self.pool.upgrade() {
            let mut spare = pool.lock().unwrap_or_else(PoisonError::into_inner);
            if spare.len() < SPARE {
                spare.push(std::mem::take(&mut self.bytes));
            }
        }
    }
}
