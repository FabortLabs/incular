//! Video4Linux: webcams, and whatever else is a `/dev/video*`. A thread for
//! each open camera waits for its frames. The renderer reads them where the
//! driver wrote them, and MJPEG is decoded first.

pub(crate) mod mjpeg;
mod v4l2;

use crate::{
    Camera, CameraCapabilities, CameraInfo, CameraOptions, CameraRequest,
    handle::{Command, Control, Opened},
    mode::{Mode, closest},
    output::Output,
    pool::Pool,
};
use incular_platform::{
    CapabilitySupport::{Supported, Unsupported},
    PhysicalSize,
    device::{DeviceError, spawn_blocking},
    permissions::Permission,
};
use incular_video::{
    FramePlanes, PixelPlane, RgbLayout, VideoFrame, YuvColor, YuvLayout, YuvMatrix, YuvRange,
};
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};
use v4l2::{Device, Filled, Mapping, PixelFormat};

pub(crate) const CAPABILITIES: CameraCapabilities = CameraCapabilities {
    open: Supported,
    torch: Unsupported,
    full_size_photos: Unsupported,
};

/// The screen and the app keep up to five, and the driver needs two to go on.
const BUFFERS: u32 = 8;

/// How soon a camera notices that nobody wants it any more while it has no
/// frames.
const PATIENCE: Duration = Duration::from_millis(200);

pub(crate) fn answer(request: CameraRequest) {
    // The futures of `spawn_blocking` only say when the work ended.
    match request {
        CameraRequest::List { reply } => drop(spawn_blocking(move || {
            reply.send(Ok(list()));
            Ok(())
        })),
        CameraRequest::Open { options, reply } => drop(spawn_blocking(move || {
            reply.send(open(&options));
            Ok(())
        })),
    }
}

fn error(error: &io::Error) -> DeviceError {
    match error.raw_os_error() {
        Some(libc::EBUSY) => DeviceError::Busy,
        // Desktops let the user who sits there in; others need a group.
        Some(libc::EACCES | libc::EPERM) => DeviceError::PermissionDenied {
            permission: Permission::Camera,
            can_ask_again: false,
        },
        Some(libc::ENODEV | libc::ENOENT | libc::ENXIO) => DeviceError::Unavailable,
        code => DeviceError::Platform {
            code: code.unwrap_or(0).into(),
            message: error.to_string(),
        },
    }
}

/// The devices in the order of their numbers. The name of a file in `by-id`
/// stays with the camera when others are plugged in, so it is the better id.
fn list() -> Vec<CameraInfo> {
    let paths = |folder: &str| {
        let entries = fs::read_dir(folder).into_iter().flatten().flatten();
        entries.map(|entry| entry.path()).collect::<Vec<PathBuf>>()
    };
    let named: Vec<_> = paths("/dev/v4l/by-id")
        .into_iter()
        .filter_map(|name| Some((fs::canonicalize(&name).ok()?, name)))
        .collect();
    let mut devices: Vec<(u32, PathBuf)> = paths("/dev")
        .into_iter()
        .filter_map(|path| {
            let number = path.file_name()?.to_str()?.strip_prefix("video")?;
            Some((number.parse().ok()?, path))
        })
        .collect();
    devices.sort_unstable();
    let cameras = devices.into_iter().filter_map(|(_, path)| {
        let name = match Device::open(&path) {
            Ok(device) => device.camera_name().ok()??,
            // Opening it will tell why.
            Err(error) if error.kind() == io::ErrorKind::PermissionDenied => sysfs_name(&path)?,
            Err(_) => return None,
        };
        let id = named.iter().find(|(device, _)| *device == path);
        let id = id.map_or(&path, |(_, id)| id);
        Some(CameraInfo::new(id.to_str()?, name))
    });
    cameras.collect()
}

fn sysfs_name(device: &Path) -> Option<String> {
    let folder = Path::new("/sys/class/video4linux").join(device.file_name()?);
    let name = fs::read_to_string(folder.join("name")).ok()?;
    Some(name.trim_end().to_owned())
}

/// How a camera's frames become ours.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Pixels {
    Yuv(YuvLayout),
    Mjpeg,
}

/// The four letters by which Video4Linux knows the formats that we read.
const FORMATS: [([u8; 4], Pixels); 8] = [
    (*b"NV12", Pixels::Yuv(YuvLayout::Nv12)),
    (*b"NV21", Pixels::Yuv(YuvLayout::Nv21)),
    (*b"YU12", Pixels::Yuv(YuvLayout::I420)),
    (*b"422P", Pixels::Yuv(YuvLayout::I422)),
    (*b"YUYV", Pixels::Yuv(YuvLayout::Yuy2)),
    (*b"UYVY", Pixels::Yuv(YuvLayout::Uyvy)),
    (*b"MJPG", Pixels::Mjpeg),
    (*b"JPEG", Pixels::Mjpeg),
];

fn modes(device: &Device, options: &CameraOptions) -> Vec<Mode<([u8; 4], Pixels)>> {
    let wanted = (options.size.width, options.size.height);
    let mut modes = Vec::new();
    for code in device.formats() {
        let Some(format) = FORMATS.into_iter().find(|(known, _)| *known == code) else {
            continue;
        };
        let mut sizes = device.sizes(code, wanted);
        if sizes.is_empty() {
            // Video grabbers do not list them. `set_format` tells what became
            // of the wish.
            sizes.push(wanted);
        }
        for size in sizes {
            #[expect(clippy::cast_precision_loss, reason = "a small number")]
            let any = options.frame_rate as f32;
            modes.push(Mode {
                size: PhysicalSize::new(size.0, size.1),
                frame_rate: device.frame_rate(code, size).unwrap_or(any),
                is_compressed: format.1 == Pixels::Mjpeg,
                format,
            });
        }
    }
    modes
}

fn open(options: &CameraOptions) -> Result<Camera, DeviceError> {
    let info = options.choose(list()).ok_or(DeviceError::Unavailable)?;
    let failed = |cause: io::Error| error(&cause);
    let device = Device::open(Path::new(info.id())).map_err(failed)?;
    let mode = closest(modes(&device, options), options).ok_or_else(|| DeviceError::Platform {
        code: 0,
        message: format!("{} has no format that Incular reads", info.name()),
    })?;
    let (code, pixels) = mode.format;
    let format = retry(|| device.set_format(code, (mode.size.width, mode.size.height)));
    let format = format.map_err(failed)?;
    if format.format != code {
        return Err(DeviceError::Busy);
    }
    device.set_frame_rate(options.frame_rate);
    let buffers = device.map_buffers(BUFFERS).map_err(failed)?;
    for index in 0..buffers.len() {
        device.queue(index as u32).map_err(failed)?;
    }
    let stream = Arc::new(Stream {
        buffers,
        device,
        is_stopped: AtomicBool::new(false),
    });
    stream.device.start().map_err(failed)?;

    let output = Output::new();
    let film = {
        let (stream, output) = (stream.clone(), output.clone());
        move || {
            if let Err(cause) = film(&stream, &output, format, pixels) {
                output.fail(error(&cause));
            }
            stream.device.stop();
        }
    };
    let stop = Stop(stream);
    thread::Builder::new()
        .name("incular-camera".into())
        .spawn(film)
        .map_err(failed)?;
    let opened = Opened {
        info,
        has_torch: false,
        takes_photos: false,
        zoom: None,
        control: Box::new(stop),
    };
    Ok(Camera::new(opened, output))
}

/// Waits a moment for whoever has the camera, who may be the app itself: one
/// that it just let go of takes a frame or two to end.
fn retry<T>(mut attempt: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    for _ in 0..20 {
        match attempt() {
            Err(error) if error.raw_os_error() == Some(libc::EBUSY) => {
                thread::sleep(Duration::from_millis(50));
            }
            result => return result,
        }
    }
    attempt()
}

/// The device and its buffers, for as long as a frame lies in one.
struct Stream {
    /// Unmapped before the device closes.
    buffers: Vec<Mapping>,
    device: Device,
    is_stopped: AtomicBool,
}

struct Stop(Arc<Stream>);

impl Drop for Stop {
    fn drop(&mut self) {
        self.0.is_stopped.store(true, Ordering::Relaxed);
    }
}

impl Control for Stop {
    /// Nothing was offered.
    fn run(&self, _command: Command) {}
}

/// A buffer that the driver does not write to until this is dropped.
struct Held {
    stream: Arc<Stream>,
    index: u32,
    /// Where each plane starts, and the bytes from one row to the next.
    planes: [(usize, u32); 3],
}

impl Held {
    fn bytes(&self) -> &[u8] {
        let buffer = &self.stream.buffers[self.index as usize];
        // SAFETY: this buffer was taken out of the queue, and only `drop` puts
        // it back.
        unsafe { buffer.bytes() }
    }
}

impl FramePlanes for Held {
    fn plane(&self, index: usize) -> PixelPlane<'_> {
        let (start, stride) = self.planes[index];
        PixelPlane {
            data: self.bytes().get(start..).unwrap_or_default(),
            stride,
        }
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        // Refused once the camera has stopped, when nobody needs it.
        let _ = self.stream.device.queue(self.index);
    }
}

/// Shows frames until the camera is closed.
fn film(
    stream: &Arc<Stream>,
    output: &Output,
    format: PixelFormat,
    pixels: Pixels,
) -> io::Result<()> {
    let size = PhysicalSize::new(format.width, format.height);
    let planes = planes(pixels, format);
    let color = color(format);
    let pool = Pool::default();
    while !stream.is_stopped.load(Ordering::Relaxed) {
        stream.device.wait(PATIENCE)?;
        // Those that came while an earlier one was decoded are late.
        let mut newest = None;
        while let Some(filled) = stream.device.dequeue()? {
            let Filled {
                index,
                used,
                is_damaged,
                time,
            } = filled;
            let held = Held {
                stream: stream.clone(),
                index,
                planes,
            };
            if !is_damaged && used > 0 {
                newest = Some((held, used, time));
            }
        }
        let Some((held, used, time)) = newest else {
            continue;
        };
        let frame = match pixels {
            Pixels::Yuv(layout) => {
                VideoFrame::from_planes(layout, size, held).map(|frame| frame.with_color(color))
            }
            Pixels::Mjpeg => {
                let bytes = held.bytes();
                let bytes = &bytes[..used.min(bytes.len())];
                // Webcams send a broken one now and then, mostly the first.
                let Some((size, picture)) = mjpeg::decode(bytes, &pool) else {
                    continue;
                };
                VideoFrame::from_planes(RgbLayout::Rgba, size, picture)
            }
        };
        match frame {
            Ok(frame) => output.show(frame.with_timestamp(time)),
            Err(error) => tracing::warn!("the camera sent a short frame: {error}"),
        }
    }
    Ok(())
}

/// Planes follow each other in one buffer, the later ones with a stride that
/// goes with the first one's.
fn planes(pixels: Pixels, format: PixelFormat) -> [(usize, u32); 3] {
    let Pixels::Yuv(layout) = pixels else {
        return [(0, 0); 3];
    };
    let (width, height) = (format.width, format.height as usize);
    let packed = matches!(layout, YuvLayout::Yuy2 | YuvLayout::Uyvy);
    let stride = format.stride.max(if packed { width * 2 } else { width });
    let second = stride as usize * height;
    let half = stride / 2;
    match layout {
        YuvLayout::I420 => {
            let third = second + half as usize * height.div_ceil(2);
            [(0, stride), (second, half), (third, half)]
        }
        YuvLayout::I422 => {
            let third = second + half as usize * height;
            [(0, stride), (second, half), (third, half)]
        }
        _ => [(0, stride), (second, stride), (0, 0)],
    }
}

/// Webcams mostly leave it at the default, which is BT.601 with limited range.
fn color(format: PixelFormat) -> YuvColor {
    let matrix = match (format.ycbcr, format.colorspace) {
        (v4l2::YCBCR_601, _) => YuvMatrix::Bt601,
        (v4l2::YCBCR_709, _) | (0, v4l2::COLORSPACE_REC709) => YuvMatrix::Bt709,
        (v4l2::YCBCR_BT2020, _) | (0, v4l2::COLORSPACE_BT2020) => YuvMatrix::Bt2020,
        _ => YuvMatrix::Bt601,
    };
    let is_full = match format.quantization {
        v4l2::QUANTIZATION_DEFAULT => format.colorspace == v4l2::COLORSPACE_JPEG,
        quantization => quantization == v4l2::QUANTIZATION_FULL,
    };
    let range = if is_full {
        YuvRange::Full
    } else {
        YuvRange::Limited
    };
    YuvColor { matrix, range }
}
