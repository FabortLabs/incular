//! Media Foundation. A thread for each open camera reads its frames into
//! memory of ours, since the driver has too few buffers to lend any.

pub(crate) mod media_foundation;

use crate::{
    Camera, CameraCapabilities, CameraInfo, CameraOptions, CameraRequest, Facing,
    handle::{Command, Control, Opened},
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
use media_foundation::{MediaFoundation, media_foundation};
use std::{
    sync::{
        Arc, Once,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, RecvTimeoutError},
    },
    thread,
    time::Duration,
};
use windows::{
    Devices::Enumeration::{DeviceClass, DeviceInformation, Panel},
    Win32::{
        Foundation::{
            E_ACCESSDENIED, ERROR_FILE_NOT_FOUND, ERROR_MOD_NOT_FOUND, ERROR_PATH_NOT_FOUND,
        },
        Media::MediaFoundation::{
            IMF2DBuffer, IMFAttributes, IMFMediaSource, IMFMediaType, IMFSample, IMFSourceReader,
            IMFSourceReaderEx, MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE,
            MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
            MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK,
            MF_E_HW_MFT_FAILED_START_STREAMING, MF_E_SHUTDOWN,
            MF_E_VIDEO_RECORDING_DEVICE_INVALIDATED, MF_E_VIDEO_RECORDING_DEVICE_PREEMPTED,
            MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE, MF_MT_INTERLACE_MODE, MF_MT_MAJOR_TYPE,
            MF_MT_SUBTYPE, MF_MT_VIDEO_NOMINAL_RANGE, MF_MT_VIDEO_ROTATION, MF_MT_YUV_MATRIX,
            MF_SOURCE_READER_ALL_STREAMS, MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING,
            MF_SOURCE_READER_FIRST_VIDEO_STREAM, MF_SOURCE_READERF_ENDOFSTREAM,
            MF_SOURCE_READERF_ERROR, MFMediaType_Video, MFNominalRange_0_255, MFVideoFormat_I420,
            MFVideoFormat_MJPG, MFVideoFormat_NV12, MFVideoFormat_UYVY, MFVideoFormat_YUY2,
            MFVideoInterlace_Progressive, MFVideoTransferMatrix_BT709,
            MFVideoTransferMatrix_BT2020_10, MFVideoTransferMatrix_BT2020_12,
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

/// The reader wants the number of a stream, or one of these.
#[expect(clippy::cast_sign_loss, reason = "the header declares it as signed")]
const ALL: u32 = MF_SOURCE_READER_ALL_STREAMS.0 as u32;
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
    if code == ERROR_MOD_NOT_FOUND.to_hresult() {
        // Windows N without its Media Feature Pack.
        return DeviceError::Unsupported;
    }
    if code == MF_E_VIDEO_RECORDING_DEVICE_INVALIDATED
        // It never started.
        || code == MF_E_SHUTDOWN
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

/// Lets every thread call COM, for as long as the app runs.
fn start() {
    static STARTED: Once = Once::new();
    STARTED.call_once(|| {
        // SAFETY: it has no requirements. Should it fail, the calls that need
        // it fail too, with an error of their own.
        let _ = unsafe { CoIncrementMTAUsage() };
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
            let (reader, first) = start_filming(info.id(), options, &reply)?;
            Ok((info, reader, first))
        });
    let (info, reader, first) = match opened {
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
            control: Box::new(stop),
        },
        output.clone(),
    )));
    let filmed = reader.film(first, &output, &is_stopped);
    if !is_stopped.load(Ordering::Relaxed)
        && let Err(cause) = filmed
    {
        output.fail(error(&cause));
    }
}

/// Opens the camera until its first answer: many drivers say only then that
/// another app has it. That may be this app itself, whose earlier camera takes
/// a moment to end, so this tries for a second.
fn start_filming(
    id: &str,
    options: &CameraOptions,
    reply: &DeviceReply<Camera>,
) -> Result<(Reader, Read), DeviceError> {
    let mut tries = 0;
    loop {
        let started = Reader::open(id, options).and_then(|reader| {
            let first = reader.first()?;
            Ok((reader, first))
        });
        match started.map_err(|cause| error(&cause)) {
            Err(DeviceError::Busy) if tries < 20 && !reply.is_abandoned() => {
                tries += 1;
                thread::sleep(Duration::from_millis(50));
            }
            started => return started,
        }
    }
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

impl Control for Stop {
    /// Nothing was offered.
    fn run(&self, _command: Command) {}
}

/// What a camera answers: a sample and its time, or that there is a gap.
type Read = Option<(IMFSample, i64)>;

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

impl Drop for Reader {
    fn drop(&mut self) {
        // SAFETY: may be called at any time, and more than once.
        let _ = unsafe { self.source.Shutdown() };
    }
}

impl Reader {
    fn open(id: &str, options: &CameraOptions) -> windows::core::Result<Self> {
        let media = media_foundation()?;
        // SAFETY: calls with live objects and constants of Media Foundation.
        unsafe {
            let source = source(media, id)?;
            let settings = media.attributes(|attributes| {
                attributes.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)
            })?;
            let reader = media.source_reader(&source, &settings)?;
            // Pictures of a stream that nobody reads would pile up.
            reader.SetStreamSelection(ALL, false)?;
            reader.SetStreamSelection(VIDEO, true)?;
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
                None => decoded(media, &native)?,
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

    /// Waits for the camera to start, but not for ever.
    fn first(&self) -> windows::core::Result<Read> {
        const PATIENCE: Duration = Duration::from_secs(10);
        let (started, wait) = mpsc::channel::<()>();
        let source = Source(self.source.clone());
        let watch = thread::Builder::new().spawn(move || {
            if wait.recv_timeout(PATIENCE) == Err(RecvTimeoutError::Timeout) {
                // Ends the wait below.
                source.shut_down();
            }
        });
        drop(watch);
        let first = self.read();
        drop(started);
        first
    }

    fn read(&self) -> windows::core::Result<Read> {
        const ENDED: i32 = MF_SOURCE_READERF_ERROR.0 | MF_SOURCE_READERF_ENDOFSTREAM.0;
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
        Ok(sample.map(|sample| (sample, time)))
    }

    /// Shows frames until the camera is closed.
    fn film(
        &self,
        first: Read,
        output: &Output,
        is_stopped: &AtomicBool,
    ) -> windows::core::Result<()> {
        let pool = Pool::default();
        let mut read = first;
        while !is_stopped.load(Ordering::Relaxed) {
            if let Some((sample, time)) = read {
                self.show(&sample, time, &pool, output)?;
            }
            read = self.read()?;
        }
        Ok(())
    }

    fn show(
        &self,
        sample: &IMFSample,
        time: i64,
        pool: &Pool,
        output: &Output,
    ) -> windows::core::Result<()> {
        let Format {
            layout,
            size,
            color,
            rotation,
        } = self.format;
        let picture = copy(sample, layout, size, pool)?;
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
        Ok(())
    }
}

/// The camera with this id. Windows and Media Foundation name the same device by
/// two of its interfaces: the ids only differ after `#{`.
fn source(media: &MediaFoundation, id: &str) -> windows::core::Result<IMFMediaSource> {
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
    for camera in media.device_sources(&media.attributes(cameras)?)? {
        let (mut link, mut length) = (PWSTR::null(), 0);
        // SAFETY: a success returns a string in COM's memory, which is copied
        // before it is freed.
        let name = unsafe {
            camera.GetAllocatedString(
                &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK,
                &raw mut link,
                &raw mut length,
            )?;
            let name = link.to_string().unwrap_or_default();
            CoTaskMemFree(Some(link.as_ptr().cast_const().cast()));
            name
        };
        if device(&name) == device(id) {
            // SAFETY: a live object.
            return unsafe { camera.ActivateObject() };
        }
    }
    // One that is not listed, such as a camera of the network.
    media.device_source(&media.attributes(|attributes| {
        cameras(attributes)?;
        // SAFETY: a constant of Media Foundation and a live string.
        unsafe {
            attributes.SetString(
                &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK,
                &HSTRING::from(id),
            )
        }
    })?)
}

/// What the frames of a compressed format become.
fn decoded(media: &MediaFoundation, native: &IMFMediaType) -> windows::core::Result<IMFMediaType> {
    // SAFETY: calls with live objects and constants of Media Foundation.
    unsafe {
        let wanted = media.media_type()?;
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
