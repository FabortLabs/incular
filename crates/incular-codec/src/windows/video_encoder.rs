//! Frames to compressed video, by the GPU's encoder or the one of Windows.

use super::{
    sample::{self, Times},
    transform::{Client, Device, Machine, Search},
    video_type,
};
use crate::{
    Packet, VideoCodec,
    bitstream::{is_parameter_set, units},
    picture::{Nv12, encoded_color, write_nv12},
    port::Outlet,
    video::{EncodedVideo, Picture},
};
use incular_platform::{PhysicalSize, device::DeviceError};
use incular_video::{FramePixels, VideoFrame, YuvColor, YuvMatrix, YuvRange};
use std::{
    future::Future as _,
    pin::pin,
    task::{Context, Poll, Waker},
    time::Duration,
};
use windows::{
    Win32::{
        Media::MediaFoundation::{
            CODECAPI_AVEncCommonMeanBitRate, CODECAPI_AVEncH264CABACEnable,
            CODECAPI_AVEncMPVDefaultBPictureCount, CODECAPI_AVEncMPVGOPSize,
            CODECAPI_AVEncVideoForceKeyFrame, CODECAPI_AVLowLatencyMode, ICodecAPI, IMFMediaType,
            IMFSample, MF_E_INVALIDMEDIATYPE, MF_MT_AVG_BITRATE, MF_MT_FRAME_RATE,
            MF_MT_INTERLACE_MODE, MF_MT_MPEG_SEQUENCE_HEADER, MF_MT_PIXEL_ASPECT_RATIO,
            MF_MT_TRANSFER_FUNCTION, MF_MT_VIDEO_NOMINAL_RANGE, MF_MT_VIDEO_PRIMARIES,
            MF_MT_VIDEO_PROFILE, MF_MT_YUV_MATRIX, MFMediaType_Video, MFNominalRange_0_255,
            MFNominalRange_16_235, MFSampleExtension_CleanPoint, MFT_CATEGORY_VIDEO_ENCODER,
            MFT_REGISTER_TYPE_INFO, MFVideoFormat_NV12, MFVideoInterlace_Progressive,
            MFVideoPrimaries_BT709, MFVideoPrimaries_BT2020, MFVideoPrimaries_SMPTE170M,
            MFVideoTransFunc_709, MFVideoTransFunc_2020, MFVideoTransferMatrix_BT601,
            MFVideoTransferMatrix_BT709, MFVideoTransferMatrix_BT2020_10, eAVEncH264VProfile_Main,
            eAVEncH265VProfile_Main_420_8,
        },
        System::Variant::VARIANT,
    },
    core::{GUID, Interface as _, Result},
};

/// Whether one can be set up, for a common size.
pub(super) fn exists(codec: VideoCodec) -> bool {
    let target = Target {
        codec,
        size: PhysicalSize::new(1280, 720),
        bitrate: 2_000_000,
        frame_rate: 30,
        key_frame_distance: 60,
        color: YuvColor::default(),
    };
    search(codec).first(|device| target.set_up(&device)).is_ok()
}

pub(super) fn open(
    video: &EncodedVideo,
    outlet: &Outlet<Packet>,
) -> std::result::Result<Machine<Encoder>, DeviceError> {
    let seconds = video.key_frame_interval.as_secs().saturating_add(1);
    let distance = seconds.saturating_mul(video.frame_rate.into()) * 2;
    let target = Target {
        codec: video.codec,
        size: video.size,
        bitrate: video.bitrate,
        frame_rate: video.frame_rate,
        // The plan asks for key frames itself, before the encoder would make
        // one. Intel's cannot count to 65536.
        key_frame_distance: distance.min(60_000) as u32,
        color: encoded_color(&pixels(&video.first)?),
    };
    search(video.codec).first(|device| {
        let controls = target.set_up(&device)?;
        let encoder = Encoder {
            outlet: outlet.clone(),
            controls,
            target,
            times: Times::default(),
        };
        Machine::start(device, encoder)
    })
}

fn search(codec: VideoCodec) -> Search {
    let kind = |subtype| MFT_REGISTER_TYPE_INFO {
        guidMajorType: MFMediaType_Video,
        guidSubtype: subtype,
    };
    Search {
        category: MFT_CATEGORY_VIDEO_ENCODER,
        input: Some(kind(MFVideoFormat_NV12)),
        output: Some(kind(super::subtype(codec))),
        hardware: true,
    }
}

/// The frame's samples, if they are in memory.
fn pixels(frame: &VideoFrame) -> std::result::Result<FramePixels, DeviceError> {
    match pin!(frame.read()).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(pixels) => pixels,
        // Only browsers take their time.
        Poll::Pending => Err(DeviceError::Unsupported),
    }
}

/// What the packets are to be like.
#[derive(Clone, Copy)]
struct Target {
    codec: VideoCodec,
    size: PhysicalSize,
    bitrate: u32,
    frame_rate: u32,
    key_frame_distance: u32,
    color: YuvColor,
}

impl Target {
    /// Sets both types, and as much else as this encoder has: which settings
    /// there are depends on its maker.
    fn set_up(&self, device: &Device) -> Result<Option<ICodecAPI>> {
        let controls = device.transform.cast::<ICodecAPI>().ok();
        if let Some(controls) = &controls {
            // Most have to be there before the types.
            set(controls, &CODECAPI_AVEncCommonMeanBitRate, self.bitrate);
            set(controls, &CODECAPI_AVEncMPVDefaultBPictureCount, 0_u32);
            set(controls, &CODECAPI_AVEncMPVGOPSize, self.key_frame_distance);
            set(controls, &CODECAPI_AVLowLatencyMode, true);
            if self.codec == VideoCodec::H264 {
                set(controls, &CODECAPI_AVEncH264CABACEnable, true);
            }
        }
        // An encoder wants to know the output first.
        device.set_output(&self.output()?)?;
        device.set_input(&self.picture(MFVideoFormat_NV12)?)?;
        Ok(controls)
    }

    fn output(&self) -> Result<IMFMediaType> {
        let kind = self.picture(super::subtype(self.codec))?;
        let profile = match self.codec {
            VideoCodec::H264 => Some(eAVEncH264VProfile_Main.0),
            VideoCodec::H265 => Some(eAVEncH265VProfile_Main_420_8.0),
            _ => None,
        };
        // SAFETY: plain setters.
        unsafe {
            kind.SetUINT32(&MF_MT_AVG_BITRATE, self.bitrate)?;
            if let Some(profile) = profile {
                kind.SetUINT32(&MF_MT_VIDEO_PROFILE, profile.cast_unsigned())?;
            }
        }
        Ok(kind)
    }

    /// What the pictures and the packets have in common.
    fn picture(&self, subtype: GUID) -> Result<IMFMediaType> {
        let kind = video_type(subtype, self.size)?;
        let (matrix, primaries, function) = match self.color.matrix {
            YuvMatrix::Bt601 => (
                MFVideoTransferMatrix_BT601,
                MFVideoPrimaries_SMPTE170M,
                MFVideoTransFunc_709,
            ),
            YuvMatrix::Bt709 => (
                MFVideoTransferMatrix_BT709,
                MFVideoPrimaries_BT709,
                MFVideoTransFunc_709,
            ),
            YuvMatrix::Bt2020 => (
                MFVideoTransferMatrix_BT2020_10,
                MFVideoPrimaries_BT2020,
                MFVideoTransFunc_2020,
            ),
        };
        let range = match self.color.range {
            YuvRange::Full => MFNominalRange_0_255,
            YuvRange::Limited => MFNominalRange_16_235,
        };
        let numbers = [
            (&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0),
            (&MF_MT_YUV_MATRIX, matrix.0),
            (&MF_MT_VIDEO_PRIMARIES, primaries.0),
            (&MF_MT_TRANSFER_FUNCTION, function.0),
            (&MF_MT_VIDEO_NOMINAL_RANGE, range.0),
        ];
        // SAFETY: plain setters.
        unsafe {
            for (name, number) in numbers {
                kind.SetUINT32(name, number.cast_unsigned())?;
            }
            // Both are fractions.
            kind.SetUINT64(&MF_MT_FRAME_RATE, u64::from(self.frame_rate) << 32 | 1)?;
            kind.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, 1 << 32 | 1)?;
        }
        Ok(kind)
    }
}

fn set(controls: &ICodecAPI, name: &GUID, value: impl Into<VARIANT>) {
    // SAFETY: a call with live objects. The encoder copies the value.
    if let Err(cause) = unsafe { controls.SetValue(name, &value.into()) } {
        tracing::debug!("the encoder has no setting {name:?}: {cause}");
    }
}

pub(super) struct Encoder {
    outlet: Outlet<Packet>,
    controls: Option<ICodecAPI>,
    target: Target,
    times: Times,
}

impl Client for Encoder {
    type Input = Picture;

    fn give(
        &mut self,
        _device: &Device,
        picture: Picture,
    ) -> std::result::Result<IMFSample, DeviceError> {
        /// Enough for every GPU.
        const ALIGNMENT: u32 = 64;
        let pixels = pixels(&picture.frame)?;
        let Target { size, color, .. } = self.target;
        let PhysicalSize { width, height } = size;
        let (stride, luma) = (width as usize, width as usize * height as usize);
        let duration = Duration::from_secs(1) / self.target.frame_rate;
        if picture.is_key
            && let Some(controls) = &self.controls
        {
            set(controls, &CODECAPI_AVEncVideoForceKeyFrame, 1_u32);
        }
        sample::filled(luma / 2 * 3, ALIGNMENT, |bytes| {
            let (luma, chroma) = bytes.split_at_mut(luma);
            let to = Nv12 {
                luma,
                chroma,
                stride,
                size,
                color,
            };
            write_nv12(&picture.frame, &pixels, to);
        })
        .and_then(|sample| {
            self.times
                .stamp(&sample, picture.frame.timestamp(), duration)?;
            Ok(sample)
        })
        .map_err(|cause| super::error(&cause))
    }

    fn take(&mut self, device: &Device, sample: &IMFSample) -> Result<()> {
        // SAFETY: plain getters.
        let (ticks, is_key) = unsafe {
            (
                sample.GetSampleTime().ok(),
                sample.GetUINT32(&MFSampleExtension_CleanPoint).unwrap_or(0) != 0,
            )
        };
        let data = sample::read(sample, |bytes| {
            if is_key && !self.has_headers(bytes) {
                [&headers(device), bytes].concat()
            } else {
                bytes.to_vec()
            }
        })?;
        if !data.is_empty() {
            let time = self.times.find(ticks);
            self.outlet.send(Packet::new(data, time).with_key(is_key));
        }
        Ok(())
    }

    fn renew(&mut self, device: &Device) -> Result<()> {
        let offered = device.outputs().next().ok_or(MF_E_INVALIDMEDIATYPE)?;
        device
            .set_output(&offered)
            .or_else(|_| device.set_output(&self.target.output()?))
    }

    fn is_abandoned(&self) -> bool {
        self.outlet.is_abandoned()
    }
}

impl Encoder {
    /// Whether the key frame can be decoded alone.
    fn has_headers(&self, packet: &[u8]) -> bool {
        let codec = self.target.codec;
        !matches!(codec, VideoCodec::H264 | VideoCodec::H265)
            || units(packet).any(|unit| is_parameter_set(codec, unit))
    }
}

/// The SPS and PPS, which some encoders keep out of the packets. They may only
/// know them once they have made one.
fn headers(device: &Device) -> Vec<u8> {
    let read = || {
        let kind = device.output()?;
        // SAFETY: the call writes no more than the vector holds.
        unsafe {
            let mut headers = vec![0; kind.GetBlobSize(&MF_MT_MPEG_SEQUENCE_HEADER)? as usize];
            kind.GetBlob(&MF_MT_MPEG_SEQUENCE_HEADER, &mut headers, None)?;
            Result::Ok(headers)
        }
    };
    read().unwrap_or_default()
}
