//! dma-bufs, in which PipeWire, V4L2, GBM and VA-API hand frames over.

use super::ReusedImports;
use crate::{
    VideoFrame,
    frame::{Opened, Picture, upload},
    pixels::{FramePlanes, PixelLayout, PixelPlane, ReadPlanes},
};
use incular_platform::{PhysicalSize, device::DeviceError};
use incular_wgpu::{DmaBuf, DmaBufPlane, GpuDevice, GpuTexture, GpuTextureError};
use incular_wgpu::{RgbLayout, TextureAlpha, YuvLayout};
use std::{
    any::Any,
    fs::File,
    io,
    os::fd::{AsRawFd as _, BorrowedFd, OwnedFd},
    ptr::NonNull,
    sync::Arc,
};

pub(crate) struct NativePicture(Arc<Held>);

/// A buffer, and what gives it back to its producer.
struct Held {
    buffer: Arc<DmaBuf>,
    _keep: Box<dyn Any + Send + Sync>,
}

pub(crate) type Imports = ReusedImports<DmaBuf>;

impl VideoFrame {
    /// A frame in a dma-buf, which the GPU shows without a copy. It needs
    /// Vulkan; see [`GpuDevice::open_dma_buf`] for the formats, and finish the
    /// GPU work on it first. With the linear layout (`DRM_FORMAT_MOD_LINEAR`)
    /// [`VideoFrame::read`] works too, and renderers that cannot open the
    /// buffer copy it.
    ///
    /// Pass the same `Arc` for every frame that comes in this buffer, so it is
    /// opened once. `keep` is dropped when the frame is no longer read: put
    /// what gives the buffer back to its producer there.
    #[must_use]
    pub fn from_dma_buf(buffer: Arc<DmaBuf>, keep: impl Send + Sync + 'static) -> Self {
        let size = PhysicalSize::new(buffer.width, buffer.height);
        let held = Held {
            buffer,
            _keep: Box::new(keep),
        };
        Self::new(Picture::Native(NativePicture(Arc::new(held))), size)
    }
}

impl NativePicture {
    pub(crate) fn open(
        &self,
        gpu: &GpuDevice,
        kept: Option<GpuTexture>,
        imports: &mut Imports,
    ) -> Result<Opened, GpuTextureError> {
        match self.import(gpu, imports) {
            Ok(texture) => Ok(Opened {
                texture: texture.with_alpha(TextureAlpha::Opaque),
                kept: None,
                reads_frame: true,
            }),
            Err(refused) => {
                let Ok(read) = self.read() else {
                    return Err(refused);
                };
                let buffer = &self.0.buffer;
                let size = PhysicalSize::new(buffer.width, buffer.height);
                if read.layout.check(size, &*read.planes).is_err() {
                    return Err(GpuTextureError::InvalidPlanes);
                }
                let texture = upload(gpu, kept, read.layout, size, &*read.planes)?;
                Ok(Opened {
                    kept: Some(texture.clone()),
                    texture,
                    reads_frame: false,
                })
            }
        }
    }

    fn import(
        &self,
        gpu: &GpuDevice,
        imports: &mut Imports,
    ) -> Result<GpuTexture, GpuTextureError> {
        let buffer = &self.0.buffer;
        imports.get(gpu, buffer, || {
            let planes = buffer.planes.iter().map(|plane| {
                let fd = plane.fd.try_clone();
                fd.map(|fd| DmaBufPlane { fd, ..*plane })
            });
            gpu.open_dma_buf(DmaBuf {
                planes: planes
                    .collect::<Result<_, _>>()
                    .map_err(|error| GpuTextureError::Rejected(error.to_string()))?,
                ..**buffer
            })
        })
    }

    /// Only linear buffers have rows. Of the other layouts, only the driver
    /// knows where a pixel is.
    pub(crate) fn read(&self) -> Result<ReadPlanes, DeviceError> {
        const LINEAR: u64 = 0;
        let buffer = &self.0.buffer;
        let layout = layout(buffer.format).filter(|_| buffer.modifier == LINEAR);
        let layout = layout.ok_or(DeviceError::Unsupported)?;
        if buffer.planes.len() != layout.plane_count() {
            return Err(DeviceError::Unsupported);
        }
        let planes = buffer.planes.iter().map(|plane| {
            let memory = Mapped::new(&plane.fd)?;
            Ok((memory, plane.offset as usize, plane.stride))
        });
        let mut planes: Vec<_> =
            planes
                .collect::<io::Result<_>>()
                .map_err(|error| DeviceError::Platform {
                    code: error.raw_os_error().unwrap_or(0).into(),
                    message: format!("the frame cannot be read: {error}"),
                })?;
        if &buffer.format.to_le_bytes() == b"YV12" {
            planes.swap(1, 2);
        }
        Ok(ReadPlanes {
            layout,
            planes: Box::new(Planes {
                planes,
                _held: self.0.clone(),
            }),
            color: None,
            size: None,
        })
    }
}

fn layout(format: u32) -> Option<PixelLayout> {
    Some(match &format.to_le_bytes() {
        b"AR24" | b"XR24" => RgbLayout::Bgra.into(),
        b"AB24" | b"XB24" => RgbLayout::Rgba.into(),
        b"NV12" => YuvLayout::Nv12.into(),
        b"NV21" => YuvLayout::Nv21.into(),
        b"P010" => YuvLayout::P010.into(),
        b"YU12" | b"YV12" => YuvLayout::I420.into(),
        b"YU16" => YuvLayout::I422.into(),
        b"YU24" => YuvLayout::I444.into(),
        b"YUYV" => YuvLayout::Yuy2.into(),
        b"UYVY" => YuvLayout::Uyvy.into(),
        _ => return None,
    })
}

/// The planes of a buffer for the CPU: memory, offset and stride.
struct Planes {
    planes: Vec<(Mapped, usize, u32)>,
    /// The producer writes to the memory again once it is back.
    _held: Arc<Held>,
}

impl FramePlanes for Planes {
    fn plane(&self, index: usize) -> PixelPlane<'_> {
        let (memory, offset, stride) = &self.planes[index];
        PixelPlane {
            data: memory.bytes().get(*offset..).unwrap_or_default(),
            stride: *stride,
        }
    }
}

/// A whole buffer, mapped for reading.
struct Mapped {
    start: NonNull<u8>,
    length: usize,
    /// Tells the driver when the reading ends.
    file: File,
}

// SAFETY: the memory is only read, and unmapping it works on any thread.
unsafe impl Send for Mapped {}
// SAFETY: as above.
unsafe impl Sync for Mapped {}

impl Mapped {
    fn new(fd: &OwnedFd) -> io::Result<Self> {
        let mut file = File::from(fd.try_clone()?);
        // dma-bufs tell their size only like this.
        let length = io::Seek::seek(&mut file, io::SeekFrom::End(0))?;
        let length = usize::try_from(length).map_err(io::Error::other)?;
        // SAFETY: a new mapping, which touches no other memory.
        let start = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                length,
                libc::PROT_READ,
                libc::MAP_SHARED,
                file.as_raw_fd(),
                0,
            )
        };
        if start == libc::MAP_FAILED {
            return Err(io::Error::last_os_error());
        }
        let start = NonNull::new(start.cast()).expect("a mapping is not at zero");
        sync(std::os::fd::AsFd::as_fd(&file), false);
        Ok(Self {
            start,
            length,
            file,
        })
    }

    fn bytes(&self) -> &[u8] {
        // SAFETY: the mapping has this length and lives as long as `self`, and
        // the producer leaves it alone while the frame is held.
        unsafe { std::slice::from_raw_parts(self.start.as_ptr(), self.length) }
    }
}

impl Drop for Mapped {
    fn drop(&mut self) {
        sync(std::os::fd::AsFd::as_fd(&self.file), true);
        // SAFETY: what `mmap` returned, which nobody uses any more.
        unsafe { libc::munmap(self.start.as_ptr().cast(), self.length) };
    }
}

/// Makes the CPU see what the GPU wrote, before the first read and after the
/// last. Memory that is always coherent may refuse, and needs none of it.
fn sync(buffer: BorrowedFd<'_>, is_end: bool) {
    /// `_IOW('b', 0, struct dma_buf_sync)`
    const DMA_BUF_IOCTL_SYNC: u32 = 0x4008_6200;
    const READ: u64 = 1;
    const END: u64 = 1 << 2;
    let flags = if is_end { READ | END } else { READ };
    // SAFETY: the argument is a `struct dma_buf_sync`, one number of 64 bits.
    unsafe {
        while libc::ioctl(
            buffer.as_raw_fd(),
            DMA_BUF_IOCTL_SYNC as _,
            &raw const flags,
        ) == -1
            && io::Error::last_os_error().kind() == io::ErrorKind::Interrupted
        {}
    }
}
