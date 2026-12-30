//! Media Foundation. A thread for each open camera reads its frames into
//! memory of ours, since the driver has too few buffers to lend any.

use crate::{
    Camera, CameraCapabilities, CameraInfo, CameraOptions, CameraRequest, Facing,
    handle::Opened,
    mode::{Mode, closest},
    output::Output,
    pool::{Pool, Pooled},
};
use incular_platform::{
    CapabilitySupport::{Supported, Unsupported},
    PhysicalSize,
    device::{DeviceError, DeviceReply, spawn, spawn_blocking},
    permissions::{self, Permission},
};
use incular_video::{Rotation, VideoFrame, YuvColor, YuvLayout, YuvMatrix, YuvRange};
use std::{
    sync::{
        Arc, Once,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};
use windows::{
    Devices::Enumeration::{DeviceClass, DeviceInformation, Panel},
    Win32::{
        Foundation::{E_ACCESSDENIED, ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND},
        Media::MediaFoundation::{
            IMF2DBuffer, IMFActivate, IMFAttributes, IMFMediaSource, IMFMediaType, IMFSample,
            IMFSourceReader, IMFSourceReaderEx, MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE,
            MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
            MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK,
            MF_E_HW_MFT_FAILED_START_STREAMING, MF_E_VIDEO_RECORDING_DEVICE_INVALIDATED,
            MF_E_VIDEO_RECORDING_DEVICE_PREEMPTED, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE,
            MF_MT_INTERLACE_MODE, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE, MF_MT_VIDEO_NOMINAL_RANGE,
            MF_MT_VIDEO_ROTATION, MF_MT_YUV_MATRIX,
            MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, MF_SOURCE_READER_FIRST_VIDEO_STREAM,
            MF_SOURCE_READERF_ENDOFSTREAM, MF_SOURCE_READERF_ERROR, MF_VERSION, MFCreateAttributes,
            MFCreateDeviceSource, MFCreateMediaType, MFCreateSourceReaderFromMediaSource,
            MFEnumDeviceSources, MFMediaType_Video, MFNominalRange_0_255, MFSTARTUP_LITE,
            MFStartup, MFVideoFormat_I420, MFVideoFormat_MJPG, MFVideoFormat_NV12,
            MFVideoFormat_UYVY, MFVideoFormat_YUY2, MFVideoInterlace_Progressive,
            MFVideoTransferMatrix_BT709, MFVideoTransferMatrix_BT2020_10,
            MFVideoTransferMatrix_BT2020_12,
        },
        System::Com::{CoIncrementMTAUsage, CoTaskMemFree},
    },
    core::{Error, GUID, HSTRING, Interface as _, PWSTR},
};

pub(crate) const CAPABILITIES: CameraCapabilities = CameraCapabilities {
    open: Supported,
    torch: Unsupported,
    full_size_photos: Unsupported,
};

/// The reader wants the number of a stream, or this.
#[expect(clippy::cast_sign_loss, reason = "the header declares it as signed")]
const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;

pub(crate) fn answer(request: CameraRequest) {
    // The futures of both only say when the work ended.
    match request {
        CameraRequest::List { reply } => drop(spawn_blocking(move || {
            reply.send(cameras().map_err(|cause| error(&cause)));
            Ok(())
        })),
        CameraRequest::Open { options, reply } => drop(spawn(async move {
            let allowed = permissions::request(Permission::Camera).await;
            match allowed.and_then(|status| status.require(Permission::Camera)) {
                // Without a thread, the dropped reply answers.
                Ok(()) => drop(
                    thread::Builder::new()
                        .name("incular-camera".into())
                        .spawn(move || run(&options, reply)),
                ),
                Err(error) => reply.send(Err(error)),
            }
            Ok(())
        })),
    }
}

fn error(error: &Error) -> DeviceError {
    let code = error.code();
    if code == E_ACCESSDENIED {
        return DeviceError::PermissionDenied {
            permission: Permission::Camera,
            can_ask_again: false,
        };
    }
    // Older drivers fail like this while another app films.
    if code == MF_E_HW_MFT_FAILED_START_STREAMING || code == MF_E_VIDEO_RECORDING_DEVICE_PREEMPTED {
        return DeviceError::Busy;
    }
    if code == MF_E_VIDEO_RECORDING_DEVICE_INVALIDATED
        || code == ERROR_FILE_NOT_FOUND.to_hresult()
        || code == ERROR_PATH_NOT_FOUND.to_hresult()
    {
        return DeviceError::Unavailable;
    }
    DeviceError::Platform {
        code: code.0.into(),
        message: error.message(),
    }
}

/// Lets every thread call COM, for as long as the app runs, and starts Media
/// Foundation.
fn start() {
    static STARTED: Once = Once::new();
    STARTED.call_once(|| {
        // SAFETY: neither has requirements. What fails here fails again in
        // the calls that need it, with an error of their own.
        unsafe {
            let _ = CoIncrementMTAUsage();
            let _ = MFStartup(MF_VERSION, MFSTARTUP_LITE);
        }
    });
}

fn cameras() -> windows::core::Result<Vec<CameraInfo>> {
    start();
    let mut cameras = Vec::new();
    for device in DeviceInformation::FindAllAsyncDeviceClass(DeviceClass::VideoCapture)?.join()? {
        if !device.IsEnabled()? {
            continue;
        }
        let info = CameraInfo::new(device.Id()?.to_string(), device.Name()?.to_string());
        // Tablets tell. For anything else there is no location, which is an
        // error here.
        let panel = device.EnclosureLocation().and_then(|place| place.Panel());
        cameras.push(match panel {
            Ok(Panel::Front) => info.with_facing(Facing::Front),
            Ok(Panel::Back) => info.with_facing(Facing::Back),
            _ => info,
        });
    }
    // A tablet's user looks at the screen, as with a laptop.
    cameras.sort_by_key(|camera| camera.facing() == Some(Facing::Back));
    Ok(cameras)
}

/// Opens a camera and films until it is closed.
fn run(options: &CameraOptions, reply: DeviceReply<Camera>) {
    let opened = cameras()
        .map_err(|cause| error(&cause))
        .and_then(|cameras| {
            let info = options.choose(cameras).ok_or(DeviceError::Unavailable)?;
            let reader = Reader::open(info.id(), options).map_err(|cause| error(&cause))?;
            Ok((info, reader))
        });
    let (info, reader) = match opened {
        Ok(opened) => opened,
        Err(error) => return reply.send(Err(error)),
    };
    let is_stopped = Arc::new(AtomicBool::new(false));
    let output = Output::new();
    let stop = Stop {
        is_stopped: is_stopped.clone(),
        source: Source(reader.source.clone()),
    };
    reply.send(Ok(Camera::new(
        Opened {
            info,
            has_torch: false,
            takes_photos: false,
            zoom: None,
            control: Box::new(move |command| {
                // Only owns it: nothing was offered.
                let _ = &stop;
                drop(command);
            }),
        },
        output.clone(),
    )));
    let filmed = reader.film(&output, &is_stopped);
    if !is_stopped.load(Ordering::Relaxed)
        && let Err(cause) = filmed
    {
        output.fail(error(&cause));
    }
    // SAFETY: may be called more than once.
    let _ = unsafe { reader.source.Shutdown() };
}

struct Source(IMFMediaSource);

// SAFETY: a media source may be used from any thread.
unsafe impl Send for Source {}
// SAFETY: as above.
unsafe impl Sync for Source {}

impl Source {
    fn shut_down(&self) {
        // SAFETY: may be called at any time.
        let _ = unsafe { self.0.Shutdown() };
    }
}

struct Stop {
    is_stopped: Arc<AtomicBool>,
    source: Source,
}

impl Drop for Stop {
    fn drop(&mut self) {
        self.is_stopped.store(true, Ordering::Relaxed);
        // Ends the wait for a frame, should none come any more. It may take a
        // while, and this thread may be the user interface's.
        let source = Source(self.source.0.clone());
        drop(thread::Builder::new().spawn(move || source.shut_down()));
    }
}

struct Reader {
    source: IMFMediaSource,
    reader: IMFSourceReader,
    format: Format,
}

#[derive(Clone, Copy)]
struct Format {
    layout: YuvLayout,
    size: PhysicalSize,
    color: YuvColor,
    rotation: Rotation,
}

/// The formats that the renderer reads, and the one that Media Foundation
/// decodes.
const FORMATS: [(GUID, Option<YuvLayout>); 5] = [
    (MFVideoFormat_NV12, Some(YuvLayout::Nv12)),
    (MFVideoFormat_I420, Some(YuvLayout::I420)),
    (MFVideoFormat_YUY2, Some(YuvLayout::Yuy2)),
    (MFVideoFormat_UYVY, Some(YuvLayout::Uyvy)),
    (MFVideoFormat_MJPG, None),
];

/// Two numbers that Media Foundation keeps in one.
const fn halves(both: u64) -> (u32, u32) {
    ((both >> 32) as u32, both as u32)
}

fn mode(kind: &IMFMediaType) -> Option<Mode<Option<YuvLayout>>> {
    // SAFETY: plain getters.
    unsafe {
        let subtype = kind.GetGUID(&MF_MT_SUBTYPE).ok()?;
        let (_, layout) = FORMATS.into_iter().find(|(known, _)| *known == subtype)?;
        let (width, height) = halves(kind.GetUINT64(&MF_MT_FRAME_SIZE).ok()?);
        let (frames, seconds) = halves(kind.GetUINT64(&MF_MT_FRAME_RATE).unwrap_or(0));
        #[expect(clippy::cast_precision_loss, reason = "small numbers")]
        let frame_rate = frames as f32 / seconds.max(1) as f32;
        Some(Mode {
            size: PhysicalSize::new(width, height),
            frame_rate,
            is_compressed: layout.is_none(),
            format: layout,
        })
    }
}

impl Reader {
    fn open(id: &str, options: &CameraOptions) -> windows::core::Result<Self> {
        // SAFETY: calls with live objects and constants of Media Foundation.
        unsafe {
            let source = source(id)?;
            let settings = attributes(|attributes| {
                attributes.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)
            })?;
            let reader = MFCreateSourceReaderFromMediaSource(&source, &settings)?;
            let kinds = (0..).map_while(|index| reader.GetNativeMediaType(VIDEO, index).ok());
            let modes = kinds.filter_map(|kind| {
                let mode = mode(&kind)?;
                Some(Mode {
                    size: mode.size,
                    frame_rate: mode.frame_rate,
                    is_compressed: mode.is_compressed,
                    format: (mode.format, kind),
                })
            });
            let Some(mode) = closest(modes, options) else {
                return Err(Error::new(
                    windows::Win32::Foundation::E_FAIL,
                    "the camera has no format that Incular reads",
                ));
            };
            let (layout, native) = mode.format;
            reader
                .cast::<IMFSourceReaderEx>()?
                .SetNativeMediaType(VIDEO, &native)?;
            let wanted = match layout {
                Some(_) => native,
                None => decoded(&native)?,
            };
            reader.SetCurrentMediaType(VIDEO, None, &wanted)?;
            let current = reader.GetCurrentMediaType(VIDEO)?;
            let (width, height) = halves(current.GetUINT64(&MF_MT_FRAME_SIZE)?);
            let number = |key| current.GetUINT32(key).unwrap_or(0).cast_signed();
            Ok(Self {
                source,
                reader,
                format: Format {
                    layout: layout.unwrap_or(YuvLayout::Nv12),
                    size: PhysicalSize::new(width, height),
                    color: color(
                        number(&MF_MT_YUV_MATRIX),
                        number(&MF_MT_VIDEO_NOMINAL_RANGE),
                    ),
                    rotation: Rotation::from_degrees(number(&MF_MT_VIDEO_ROTATION)),
                },
            })
        }
    }

    /// Shows frames until the camera is closed.
    fn film(&self, output: &Output, is_stopped: &AtomicBool) -> windows::core::Result<()> {
        const ENDED: i32 = MF_SOURCE_READERF_ERROR.0 | MF_SOURCE_READERF_ENDOFSTREAM.0;
        let pool = Pool::default();
        while !is_stopped.load(Ordering::Relaxed) {
            let (mut flags, mut time, mut sample) = (0, 0, None);
            // SAFETY: the pointers lead to values that outlive the call.
            unsafe {
                self.reader.ReadSample(
                    VIDEO,
                    0,
                    None,
                    Some(&raw mut flags),
                    Some(&raw mut time),
                    Some(&raw mut sample),
                )?;
            }
            if flags.cast_signed() & ENDED != 0 {
                return Err(MF_E_VIDEO_RECORDING_DEVICE_INVALIDATED.into());
            }
            // The stream may only say that it has a gap.
            let Some(sample) = sample else {
                continue;
            };
            let Format {
                layout,
                size,
                color,
                rotation,
            } = self.format;
            let picture = copy(&sample, layout, size, &pool)?;
            match VideoFrame::from_planes(layout, size, picture) {
                Ok(frame) => output.show(
                    frame
                        .with_color(color)
                        .with_rotation(rotation)
                        // In units of 100 nanoseconds.
                        .with_timestamp(Duration::from_nanos(
                            u64::try_from(time).unwrap_or(0).saturating_mul(100),
                        )),
                ),
                Err(error) => tracing::warn!("the camera sent a short frame: {error}"),
            }
        }
        Ok(())
    }
}

fn attributes(
    set: impl FnOnce(&IMFAttributes) -> windows::core::Result<()>,
) -> windows::core::Result<IMFAttributes> {
    let mut attributes = None;
    // SAFETY: the pointer leads to a value that outlives the call.
    unsafe { MFCreateAttributes(&raw mut attributes, 2)? };
    let attributes = attributes.expect("a success returns them");
    set(&attributes)?;
    Ok(attributes)
}

/// The camera with this id. Windows and Media Foundation name the same device by
/// two of its interfaces: the ids only differ after `#{`.
fn source(id: &str) -> windows::core::Result<IMFMediaSource> {
    let device = |id: &str| id.split("#{").next().map(str::to_ascii_lowercase);
    let cameras = |attributes: &IMFAttributes| {
        // SAFETY: constants of Media Foundation.
        unsafe {
            attributes.SetGUID(
                &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE,
                &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
            )
        }
    };
    let (mut list, mut count) = (std::ptr::null_mut(), 0);
    // SAFETY: a success returns an array of `count` objects in COM's memory,
    // which are taken out of it before it is freed. So is each string.
    unsafe {
        MFEnumDeviceSources(&attributes(cameras)?, &raw mut list, &raw mut count)?;
        let found: Vec<Option<IMFActivate>> = (0..count as usize)
            .map(|index| list.add(index).read())
            .collect();
        CoTaskMemFree(Some(list.cast_const().cast()));
        for camera in found.into_iter().flatten() {
            let (mut link, mut length) = (PWSTR::null(), 0);
            camera.GetAllocatedString(
                &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK,
                &raw mut link,
                &raw mut length,
            )?;
            let name = link.to_string().unwrap_or_default();
            CoTaskMemFree(Some(link.as_ptr().cast_const().cast()));
            if device(&name) == device(id) {
                return camera.ActivateObject();
            }
        }
        // One that is not listed, such as a camera of the network.
        MFCreateDeviceSource(&attributes(|attributes| {
            cameras(attributes)?;
            attributes.SetString(
                &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK,
                &HSTRING::from(id),
            )
        })?)
    }
}

/// What the frames of a compressed format become.
fn decoded(native: &IMFMediaType) -> windows::core::Result<IMFMediaType> {
    // SAFETY: calls with live objects and constants of Media Foundation.
    unsafe {
        let wanted = MFCreateMediaType()?;
        wanted.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        wanted.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)?;
        wanted.SetUINT32(
            &MF_MT_INTERLACE_MODE,
            MFVideoInterlace_Progressive.0.cast_unsigned(),
        )?;
        wanted.SetUINT64(&MF_MT_FRAME_SIZE, native.GetUINT64(&MF_MT_FRAME_SIZE)?)?;
        if let Ok(rate) = native.GetUINT64(&MF_MT_FRAME_RATE) {
            wanted.SetUINT64(&MF_MT_FRAME_RATE, rate)?;
        }
        Ok(wanted)
    }
}

/// Copies a frame without the gaps between its rows.
fn copy(
    sample: &IMFSample,
    layout: YuvLayout,
    size: PhysicalSize,
    pool: &Pool,
) -> windows::core::Result<Pooled> {
    // SAFETY: the calls write as many bytes as they are told there are, and
    // the slice is read while the buffer is locked.
    let mut picture = unsafe {
        let buffer = sample.ConvertToContiguousBuffer()?;
        if let Ok(rows) = buffer.cast::<IMF2DBuffer>() {
            let length = rows.GetContiguousLength()?;
            let mut picture = pool.take(length as usize);
            rows.ContiguousCopyTo(&mut picture.bytes)?;
            picture
        } else {
            let (mut start, mut length) = (std::ptr::null_mut(), 0);
            buffer.Lock(&raw mut start, None, Some(&raw mut length))?;
            let mut picture = pool.take(length as usize);
            if !start.is_null() {
                let bytes = std::slice::from_raw_parts(start, length as usize);
                picture.bytes.copy_from_slice(bytes);
            }
            buffer.Unlock()?;
            picture
        }
    };
    let (width, luma) = (size.width, size.width as usize * size.height as usize);
    picture.planes = match layout {
        YuvLayout::Yuy2 | YuvLayout::Uyvy => [(0, width * 2), (0, 0), (0, 0)],
        YuvLayout::I420 => {
            let half = width.div_ceil(2);
            let third = luma + half as usize * size.height.div_ceil(2) as usize;
            [(0, width), (luma, half), (third, half)]
        }
        _ => [(0, width), (luma, width), (0, 0)],
    };
    Ok(picture)
}

/// Webcams mostly do not tell, and are BT.601 with limited range then.
fn color(matrix: i32, range: i32) -> YuvColor {
    let matrix = if matrix == MFVideoTransferMatrix_BT709.0 {
        YuvMatrix::Bt709
    } else if matrix == MFVideoTransferMatrix_BT2020_10.0
        || matrix == MFVideoTransferMatrix_BT2020_12.0
    {
        YuvMatrix::Bt2020
    } else {
        YuvMatrix::Bt601
    };
    let range = if range == MFNominalRange_0_255.0 {
        YuvRange::Full
    } else {
        YuvRange::Limited
    };
    YuvColor { matrix, range }
}
