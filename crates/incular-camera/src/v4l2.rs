//! The calls of Video4Linux that filming needs, as in `linux/videodev2.h`.

use libc::{c_int, c_ulong, c_void};
use std::{
    fs::{File, OpenOptions},
    io,
    mem::{size_of, zeroed},
    os::{fd::AsRawFd as _, unix::fs::OpenOptionsExt as _},
    path::Path,
    ptr::{NonNull, null_mut},
};

const CAPTURE: u32 = 1;
const MEMORY_MAP: u32 = 1;
const CAP_VIDEO_CAPTURE: u32 = 0x1;
const CAP_STREAMING: u32 = 0x0400_0000;
const CAP_DEVICE_CAPS: u32 = 0x8000_0000;
const CAP_TIME_PER_FRAME: u32 = 0x1000;
const FORMAT_EMULATED: u32 = 0x2;
const BUFFER_ERROR: u32 = 0x40;
const DISCRETE: u32 = 1;

pub(crate) const QUANTIZATION_DEFAULT: u32 = 0;
pub(crate) const QUANTIZATION_FULL: u32 = 1;
pub(crate) const COLORSPACE_REC709: u32 = 3;
pub(crate) const COLORSPACE_JPEG: u32 = 7;
pub(crate) const COLORSPACE_BT2020: u32 = 10;
pub(crate) const YCBCR_601: u32 = 1;
pub(crate) const YCBCR_709: u32 = 2;
pub(crate) const YCBCR_BT2020: u32 = 6;

#[repr(C)]
struct Capability {
    driver: [u8; 16],
    card: [u8; 32],
    bus_info: [u8; 32],
    version: u32,
    capabilities: u32,
    device_caps: u32,
    reserved: [u32; 3],
}

#[repr(C)]
struct FormatDescription {
    index: u32,
    kind: u32,
    flags: u32,
    description: [u8; 32],
    pixel_format: [u8; 4],
    mbus_code: u32,
    reserved: [u32; 3],
}

/// `v4l2_pix_format`.
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct PixelFormat {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) format: [u8; 4],
    pub(crate) field: u32,
    /// From one row of the first plane to the next.
    pub(crate) stride: u32,
    pub(crate) size: u32,
    pub(crate) colorspace: u32,
    pub(crate) private: u32,
    pub(crate) flags: u32,
    pub(crate) ycbcr: u32,
    pub(crate) quantization: u32,
    pub(crate) transfer: u32,
}

/// The union holds pointers for other kinds of streams, so it is aligned like
/// one.
#[repr(C)]
union AnyFormat {
    pixels: PixelFormat,
    raw: [u8; 200],
    align: *mut c_void,
}

#[repr(C)]
struct Format {
    kind: u32,
    format: AnyFormat,
}

#[repr(C)]
struct RequestBuffers {
    count: u32,
    kind: u32,
    memory: u32,
    capabilities: u32,
    flags: u32,
}

#[repr(C)]
union Place {
    offset: u32,
    pointer: c_ulong,
}

#[repr(C)]
struct Buffer {
    index: u32,
    kind: u32,
    used: u32,
    flags: u32,
    field: u32,
    timestamp: libc::timeval,
    timecode: [u32; 4],
    sequence: u32,
    memory: u32,
    place: Place,
    length: u32,
    reserved: u32,
    request: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Fraction {
    numerator: u32,
    denominator: u32,
}

#[repr(C)]
struct StreamParameters {
    kind: u32,
    capability: u32,
    mode: u32,
    time_per_frame: Fraction,
    rest: [u32; 46],
}

#[repr(C)]
struct FrameSize {
    index: u32,
    pixel_format: [u8; 4],
    kind: u32,
    /// Width and height, or the smallest, largest and step of each.
    size: [u32; 6],
    reserved: [u32; 2],
}

#[repr(C)]
struct FrameInterval {
    index: u32,
    pixel_format: [u8; 4],
    width: u32,
    height: u32,
    kind: u32,
    /// One, or the shortest, longest and step.
    interval: [Fraction; 3],
    reserved: [u32; 2],
}

const _: () = {
    assert!(size_of::<Capability>() == 104);
    assert!(size_of::<FormatDescription>() == 64);
    assert!(size_of::<RequestBuffers>() == 20);
    assert!(size_of::<StreamParameters>() == 204);
    assert!(size_of::<FrameSize>() == 44);
    assert!(size_of::<FrameInterval>() == 52);
    #[cfg(target_pointer_width = "64")]
    assert!(size_of::<Format>() == 208 && size_of::<Buffer>() == 88);
};

const V: u32 = b'V' as u32;
const QUERY_CAPABILITY: libc::Ioctl = libc::_IOR::<Capability>(V, 0);
const ENUM_FORMATS: libc::Ioctl = libc::_IOWR::<FormatDescription>(V, 2);
const SET_FORMAT: libc::Ioctl = libc::_IOWR::<Format>(V, 5);
const REQUEST_BUFFERS: libc::Ioctl = libc::_IOWR::<RequestBuffers>(V, 8);
const QUERY_BUFFER: libc::Ioctl = libc::_IOWR::<Buffer>(V, 9);
const QUEUE_BUFFER: libc::Ioctl = libc::_IOWR::<Buffer>(V, 15);
const DEQUEUE_BUFFER: libc::Ioctl = libc::_IOWR::<Buffer>(V, 17);
const STREAM_ON: libc::Ioctl = libc::_IOW::<c_int>(V, 18);
const STREAM_OFF: libc::Ioctl = libc::_IOW::<c_int>(V, 19);
const GET_PARAMETERS: libc::Ioctl = libc::_IOWR::<StreamParameters>(V, 21);
const SET_PARAMETERS: libc::Ioctl = libc::_IOWR::<StreamParameters>(V, 22);
const ENUM_SIZES: libc::Ioctl = libc::_IOWR::<FrameSize>(V, 74);
const ENUM_INTERVALS: libc::Ioctl = libc::_IOWR::<FrameInterval>(V, 75);

/// An open `/dev/video*`.
pub(crate) struct Device(File);

/// The buffer that [`Device::dequeue`] found filled.
pub(crate) struct Filled {
    pub(crate) index: u32,
    pub(crate) used: usize,
    /// The driver marked its contents as damaged.
    pub(crate) is_damaged: bool,
    pub(crate) time: std::time::Duration,
}

impl Device {
    pub(crate) fn open(path: &Path) -> io::Result<Self> {
        OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(path)
            .map(Self)
    }

    /// # Safety
    ///
    /// `request` takes a `T`, and what `argument` points to is valid for it.
    unsafe fn call<T>(&self, request: libc::Ioctl, argument: &mut T) -> io::Result<()> {
        loop {
            // SAFETY: as the caller says; the descriptor is open.
            if unsafe { libc::ioctl(self.0.as_raw_fd(), request, &raw mut *argument) } != -1 {
                return Ok(());
            }
            let error = io::Error::last_os_error();
            if error.kind() != io::ErrorKind::Interrupted {
                return Err(error);
            }
        }
    }

    /// The name, if this is a camera whose buffers can be mapped. Webcams have
    /// a second device for metadata, which is none.
    pub(crate) fn camera_name(&self) -> io::Result<Option<String>> {
        // SAFETY: all zeros is a valid value of a struct of integers, and the
        // request takes this one.
        let capability = unsafe {
            let mut capability: Capability = zeroed();
            self.call(QUERY_CAPABILITY, &mut capability)?;
            capability
        };
        let can = if capability.capabilities & CAP_DEVICE_CAPS != 0 {
            capability.device_caps
        } else {
            capability.capabilities
        };
        let needed = CAP_VIDEO_CAPTURE | CAP_STREAMING;
        Ok((can & needed == needed).then(|| {
            let name = capability.card.split(|byte| *byte == 0).next();
            String::from_utf8_lossy(name.unwrap_or_default()).into_owned()
        }))
    }

    /// The formats the camera sends itself, not those that a library makes.
    pub(crate) fn formats(&self) -> Vec<[u8; 4]> {
        (0..)
            .map_while(|index| {
                // SAFETY: as in `camera_name`.
                unsafe {
                    let mut format: FormatDescription = zeroed();
                    format.index = index;
                    format.kind = CAPTURE;
                    self.call(ENUM_FORMATS, &mut format).ok()?;
                    Some(format)
                }
            })
            .filter(|format| format.flags & FORMAT_EMULATED == 0)
            .map(|format| format.pixel_format)
            .collect()
    }

    /// The sizes of `pixel_format`. A driver that takes a range of sizes is
    /// asked for `wanted`, or the closest in the range.
    pub(crate) fn sizes(&self, pixel_format: [u8; 4], wanted: (u32, u32)) -> Vec<(u32, u32)> {
        let mut sizes = Vec::new();
        for index in 0.. {
            // SAFETY: as in `camera_name`.
            let found = unsafe {
                let mut size: FrameSize = zeroed();
                size.index = index;
                size.pixel_format = pixel_format;
                self.call(ENUM_SIZES, &mut size).map(|()| size)
            };
            let Ok(FrameSize { kind, size, .. }) = found else {
                break;
            };
            if kind == DISCRETE {
                sizes.push((size[0], size[1]));
                continue;
            }
            let fit = |wanted: u32, [least, most, step]: [u32; 3]| {
                let steps = wanted.clamp(least, most.max(least)) - least;
                least + steps / step.max(1) * step.max(1)
            };
            let [w1, w2, w3, h1, h2, h3] = size;
            sizes.push((fit(wanted.0, [w1, w2, w3]), fit(wanted.1, [h1, h2, h3])));
            break;
        }
        sizes
    }

    /// The most frames a second at this size. `None` if the driver does not
    /// tell.
    pub(crate) fn frame_rate(&self, pixel_format: [u8; 4], size: (u32, u32)) -> Option<f32> {
        let mut best: Option<f32> = None;
        for index in 0.. {
            // SAFETY: as in `camera_name`.
            let found = unsafe {
                let mut interval: FrameInterval = zeroed();
                interval.index = index;
                interval.pixel_format = pixel_format;
                (interval.width, interval.height) = size;
                self.call(ENUM_INTERVALS, &mut interval).map(|()| interval)
            };
            let Ok(FrameInterval { kind, interval, .. }) = found else {
                break;
            };
            // The first of a range is the shortest.
            let Fraction {
                numerator,
                denominator,
            } = interval[0];
            #[expect(clippy::cast_precision_loss, reason = "small numbers")]
            let rate = denominator as f32 / numerator.max(1) as f32;
            best = Some(best.map_or(rate, |best| best.max(rate)));
            if kind != DISCRETE {
                break;
            }
        }
        best
    }

    /// Sets the format, and returns what the driver made of it.
    pub(crate) fn set_format(
        &self,
        pixel_format: [u8; 4],
        (width, height): (u32, u32),
    ) -> io::Result<PixelFormat> {
        const PROGRESSIVE: u32 = 1;
        // SAFETY: all zeros is a valid value of it. The driver writes a
        // `v4l2_pix_format` for this kind of stream.
        unsafe {
            let mut format: Format = zeroed();
            format.kind = CAPTURE;
            format.format.pixels.width = width;
            format.format.pixels.height = height;
            format.format.pixels.format = pixel_format;
            format.format.pixels.field = PROGRESSIVE;
            self.call(SET_FORMAT, &mut format)?;
            Ok(format.format.pixels)
        }
    }

    /// Asks for a frame rate. A camera that has only one keeps it.
    pub(crate) fn set_frame_rate(&self, frames: u32) {
        // SAFETY: as in `camera_name`.
        unsafe {
            let mut parameters: StreamParameters = zeroed();
            parameters.kind = CAPTURE;
            if self.call(GET_PARAMETERS, &mut parameters).is_err()
                || parameters.capability & CAP_TIME_PER_FRAME == 0
            {
                return;
            }
            parameters.time_per_frame = Fraction {
                numerator: 1,
                denominator: frames,
            };
            let _ = self.call(SET_PARAMETERS, &mut parameters);
        }
    }

    /// Makes about `count` buffers in place of any earlier ones, and returns how
    /// many there are.
    fn request_buffers(&self, count: u32) -> io::Result<u32> {
        let mut request = RequestBuffers {
            count,
            kind: CAPTURE,
            memory: MEMORY_MAP,
            capabilities: 0,
            flags: 0,
        };
        // SAFETY: the request takes this struct.
        unsafe { self.call(REQUEST_BUFFERS, &mut request)? };
        Ok(request.count)
    }

    /// Makes about `count` buffers and maps them.
    pub(crate) fn map_buffers(&self, count: u32) -> io::Result<Vec<Mapping>> {
        (0..self.request_buffers(count)?)
            .map(|index| {
                let mut buffer = buffer(index);
                // SAFETY: the request takes this struct, and the driver fills
                // in the offset for this kind of memory.
                let offset = unsafe {
                    self.call(QUERY_BUFFER, &mut buffer)?;
                    buffer.place.offset
                };
                Mapping::new(&self.0, offset, buffer.length as usize)
            })
            .collect()
    }

    /// Gives a buffer to the driver to fill.
    pub(crate) fn queue(&self, index: u32) -> io::Result<()> {
        // SAFETY: the request takes this struct.
        unsafe { self.call(QUEUE_BUFFER, &mut buffer(index)) }
    }

    /// The oldest filled buffer, or `None` if there is none yet.
    pub(crate) fn dequeue(&self) -> io::Result<Option<Filled>> {
        let mut buffer = buffer(0);
        // SAFETY: the request takes this struct.
        match unsafe { self.call(DEQUEUE_BUFFER, &mut buffer) } {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => return Ok(None),
            Err(error) => return Err(error),
        }
        let seconds = u64::try_from(buffer.timestamp.tv_sec).unwrap_or(0);
        let micros = u32::try_from(buffer.timestamp.tv_usec).unwrap_or(0);
        Ok(Some(Filled {
            index: buffer.index,
            used: buffer.used as usize,
            is_damaged: buffer.flags & BUFFER_ERROR != 0,
            time: std::time::Duration::new(seconds, micros.min(999_999) * 1000),
        }))
    }

    pub(crate) fn start(&self) -> io::Result<()> {
        // SAFETY: the request takes the kind of stream.
        unsafe { self.call(STREAM_ON, &mut CAPTURE.cast_signed()) }
    }

    /// Ends the stream and lets others have the camera, even while a frame in
    /// one of its buffers is still held: mapped memory outlives the buffer.
    pub(crate) fn stop(&self) {
        // Both fail if the device is gone. Before Linux 4.20 the second fails
        // while a buffer is mapped, and the camera is free once all are gone.
        // SAFETY: the request takes the kind of stream.
        let _ = unsafe { self.call(STREAM_OFF, &mut CAPTURE.cast_signed()) };
        let _ = self.request_buffers(0);
    }

    /// Waits until a buffer is filled or the device is gone, at most this long.
    pub(crate) fn wait(&self, time: std::time::Duration) -> io::Result<()> {
        let mut waits = libc::pollfd {
            fd: self.0.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        let time = c_int::try_from(time.as_millis()).unwrap_or(c_int::MAX);
        // SAFETY: one descriptor, which is open.
        if unsafe { libc::poll(&raw mut waits, 1, time) } == -1 {
            let error = io::Error::last_os_error();
            if error.kind() != io::ErrorKind::Interrupted {
                return Err(error);
            }
        }
        Ok(())
    }
}

fn buffer(index: u32) -> Buffer {
    Buffer {
        index,
        kind: CAPTURE,
        memory: MEMORY_MAP,
        // SAFETY: all zeros is a valid value of a struct of integers.
        ..unsafe { zeroed() }
    }
}

/// A buffer of the driver in this process.
pub(crate) struct Mapping {
    start: NonNull<u8>,
    length: usize,
}

// SAFETY: memory has no thread, and this gives out only shared slices.
unsafe impl Send for Mapping {}
// SAFETY: as above.
unsafe impl Sync for Mapping {}

impl Mapping {
    fn new(file: &File, offset: u32, length: usize) -> io::Result<Self> {
        // SAFETY: a new mapping, where the driver says that the buffer is.
        let start = unsafe {
            libc::mmap(
                null_mut(),
                length,
                libc::PROT_READ,
                libc::MAP_SHARED,
                file.as_raw_fd(),
                offset.into(),
            )
        };
        if start == libc::MAP_FAILED {
            return Err(io::Error::last_os_error());
        }
        let start = NonNull::new(start.cast()).ok_or(io::ErrorKind::OutOfMemory)?;
        Ok(Self { start, length })
    }

    /// # Safety
    ///
    /// The driver must not fill the buffer meanwhile.
    pub(crate) unsafe fn bytes(&self) -> &[u8] {
        // SAFETY: mapped until this is dropped, and nobody writes to it.
        unsafe { std::slice::from_raw_parts(self.start.as_ptr(), self.length) }
    }
}

impl Drop for Mapping {
    fn drop(&mut self) {
        // SAFETY: what `new` mapped, and nothing borrows it any more.
        unsafe { libc::munmap(self.start.as_ptr().cast(), self.length) };
    }
}
