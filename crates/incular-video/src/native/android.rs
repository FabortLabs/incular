//! `AImageReader`, whose surface the camera, `MediaProjection` and
//! `MediaCodec` all draw to.

use crate::{
    VideoFrame,
    frame::{Opened, Picture, upload},
    pixels::{FramePlanes, PixelLayout, PixelPlane, ReadPlanes},
};
use incular_platform::{PhysicalSize, device::DeviceError};
use incular_wgpu::{
    GpuDevice, GpuTexture, GpuTextureError, RgbLayout, TextureAlpha, YuvColor, YuvLayout,
    YuvMatrix, YuvRange,
};
use ndk::{
    hardware_buffer::HardwareBufferUsage,
    media::image_reader::{AcquireResult, Image, ImageFormat, ImageReader},
    media_error::MediaError,
    native_window::NativeWindow,
};
use std::{
    fmt,
    sync::{Arc, OnceLock, Weak},
    time::Duration,
};

/// Images in use at once: one on screen, two the GPU still reads, one that the
/// app keeps, and the two that taking the newest one needs.
const IMAGES: i32 = 6;

/// A surface whose pictures become [`VideoFrame`]s. Give [`Self::window`] to the
/// camera, a virtual display or a decoder. The GPU shows the frames without
/// going through the CPU, and [`VideoFrame::read`] works too.
///
/// Clones are the same surface, which lives until the last frame is dropped.
#[derive(Clone)]
pub struct FrameReader(Arc<Reader>);

struct Reader {
    images: ImageReader,
    /// What the pictures' samples stand for; Android hides what it knows.
    color: Option<YuvColor>,
}

// SAFETY: every function of `AImageReader` takes its lock.
unsafe impl Send for Reader {}
// SAFETY: as above.
unsafe impl Sync for Reader {}

fn media_error(error: MediaError) -> DeviceError {
    DeviceError::Platform {
        code: 0,
        message: error.to_string(),
    }
}

impl FrameReader {
    /// A surface for YUV pictures, which cameras and decoders draw. `show`
    /// gets each one on a thread of Android's; it misses some when it is slow.
    ///
    /// # Errors
    ///
    /// Android cannot make a surface of this size.
    pub fn yuv(
        size: PhysicalSize,
        show: impl FnMut(VideoFrame) + Send + 'static,
    ) -> Result<Self, DeviceError> {
        Self::new(size, ImageFormat::YUV_420_888, None, show)
    }

    /// A surface for the pictures of a camera. Android has them in the colors
    /// of a JPEG, which are not those of a video.
    ///
    /// # Errors
    ///
    /// Android cannot make a surface of this size.
    pub fn camera(
        size: PhysicalSize,
        show: impl FnMut(VideoFrame) + Send + 'static,
    ) -> Result<Self, DeviceError> {
        let color = YuvColor {
            matrix: YuvMatrix::Bt601,
            range: YuvRange::Full,
        };
        Self::new(size, ImageFormat::YUV_420_888, Some(color), show)
    }

    /// The same for RGB pictures, which virtual displays draw.
    ///
    /// # Errors
    ///
    /// Android cannot make a surface of this size.
    pub fn rgb(
        size: PhysicalSize,
        show: impl FnMut(VideoFrame) + Send + 'static,
    ) -> Result<Self, DeviceError> {
        Self::new(size, ImageFormat::RGBA_8888, None, show)
    }

    fn new(
        size: PhysicalSize,
        format: ImageFormat,
        color: Option<YuvColor>,
        mut show: impl FnMut(VideoFrame) + Send + 'static,
    ) -> Result<Self, DeviceError> {
        let side = |length: u32| i32::try_from(length).unwrap_or(i32::MAX);
        // The CPU reads for apps that look at the pixels, and for renderers
        // on OpenGL.
        let usage = HardwareBufferUsage::GPU_SAMPLED_IMAGE | HardwareBufferUsage::CPU_READ_OFTEN;
        let mut reader =
            ImageReader::new_with_usage(side(size.width), side(size.height), format, usage, IMAGES)
                .map_err(media_error)?;
        // The frames keep the reader, which has this listener: weakly, or
        // neither would ever go.
        let this = Arc::new(OnceLock::<Weak<Reader>>::new());
        let listens = this.clone();
        reader
            .set_image_listener(Box::new(move |_| {
                let Some(reader) = listens.get().and_then(Weak::upgrade) else {
                    return;
                };
                if let Some(frame) = take(&reader) {
                    show(frame);
                }
                // Deleting a reader waits for its listener, so not in here.
                if let Some(reader) = Arc::into_inner(reader) {
                    std::thread::spawn(move || drop(reader));
                }
            }))
            .map_err(media_error)?;
        let reader = Arc::new(Reader {
            images: reader,
            color,
        });
        let _ = this.set(Arc::downgrade(&reader));
        Ok(Self(reader))
    }

    /// The surface to draw to. `NativeWindow::to_surface` makes it a Java one.
    ///
    /// # Errors
    ///
    /// Android has none, which does not happen to a reader that was made.
    pub fn window(&self) -> Result<NativeWindow, DeviceError> {
        self.0.images.window().map_err(media_error)
    }
}

impl fmt::Debug for FrameReader {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("FrameReader")
    }
}

/// The newest picture. Waits until its producer has finished it. `None` when
/// the app holds on to too many.
fn take(reader: &Arc<Reader>) -> Option<VideoFrame> {
    let Ok(AcquireResult::Image(image)) = reader.images.acquire_latest_image() else {
        return None;
    };
    let side = |length: i32| u32::try_from(length).ok();
    let size = PhysicalSize::new(side(image.width().ok()?)?, side(image.height().ok()?)?);
    let time = u64::try_from(image.timestamp().unwrap_or(0)).unwrap_or(0);
    let crop = image.crop_rect().ok();
    let picture = NativePicture(Arc::new(Held {
        spans: OnceLock::new(),
        image,
        reader: reader.clone(),
    }));
    let frame =
        VideoFrame::new(Picture::Native(picture), size).with_timestamp(Duration::from_nanos(time));
    // Decoders pad their pictures. An empty area means all of it.
    let cropped = crop.and_then(|area| {
        let size = PhysicalSize::new(side(area.right - area.left)?, side(area.bottom - area.top)?);
        let frame = frame.clone();
        frame
            .with_crop(side(area.left)?, side(area.top)?, size)
            .ok()
    });
    Some(cropped.unwrap_or(frame))
}

/// An image and the reader that it must not outlive; fields drop in order.
struct Held {
    /// Where its pixels lie. The first to ask locks the image for the CPU,
    /// which Android leaves to one thread.
    spans: OnceLock<Result<(PixelLayout, [Span; 3]), DeviceError>>,
    image: Image,
    reader: Arc<Reader>,
}

// SAFETY: an image has no thread of its own, `spans` lets one thread read it
// first, after which nothing changes, and giving it back takes its reader's
// lock.
unsafe impl Send for Held {}
// SAFETY: as above.
unsafe impl Sync for Held {}

pub(crate) struct NativePicture(Arc<Held>);

/// Buffers are opened anew for each frame, also when one comes back: that is
/// what makes the GPU forget what it had cached of it.
#[derive(Default)]
pub(crate) struct Imports {}

impl NativePicture {
    pub(crate) fn open(
        &self,
        gpu: &GpuDevice,
        kept: Option<GpuTexture>,
        _imports: &mut Imports,
    ) -> Result<Opened, GpuTextureError> {
        if gpu.supports_hardware_buffers() {
            let buffer = self.0.image.hardware_buffer();
            let texture = buffer
                .map_err(|error| GpuTextureError::Rejected(error.to_string()))
                .and_then(|buffer| gpu.open_hardware_buffer(&buffer.acquire()));
            match texture {
                Ok(texture) => {
                    return Ok(Opened {
                        texture: texture.with_alpha(TextureAlpha::Opaque),
                        kept: None,
                        reads_frame: true,
                    });
                }
                Err(GpuTextureError::DeviceLost) => return Err(GpuTextureError::DeviceLost),
                // Some drivers do not know every buffer. The CPU can read it.
                Err(error) => tracing::debug!("copies a frame: {error}"),
            }
        }
        let refused = |error: DeviceError| GpuTextureError::Rejected(error.to_string());
        let read = self.read().map_err(refused)?;
        let side = |length: Result<i32, MediaError>| {
            let length = length.map_err(media_error).map_err(refused)?;
            u32::try_from(length).map_err(|_| GpuTextureError::UnsupportedShape)
        };
        let image = &self.0.image;
        let size = PhysicalSize::new(side(image.width())?, side(image.height())?);
        if read.layout.check(size, &*read.planes).is_err() {
            return Err(GpuTextureError::InvalidPlanes);
        }
        let texture = upload(gpu, kept, read.layout, size, &*read.planes)?;
        Ok(Opened {
            kept: Some(texture.clone()),
            texture: match read.color {
                Some(color) => texture.with_yuv_color(color),
                None => texture,
            },
            reads_frame: false,
        })
    }

    pub(crate) fn read(&self) -> Result<ReadPlanes, DeviceError> {
        let spans = self.0.spans.get_or_init(|| planes(&self.0.image));
        let (layout, planes) = spans.clone()?;
        Ok(ReadPlanes {
            layout,
            planes: Box::new(Pixels {
                planes,
                _held: self.0.clone(),
            }),
            color: self.0.reader.color,
            size: None,
        })
    }
}

/// Where a plane lies in an image, in place of a slice that borrows it.
#[derive(Clone, Copy, Debug)]
struct Span {
    start: *const u8,
    length: usize,
    stride: u32,
}

const NOTHING: Span = Span {
    start: std::ptr::NonNull::<u8>::dangling().as_ptr(),
    length: 0,
    stride: 0,
};

struct Pixels {
    planes: [Span; 3],
    /// Keeps the memory.
    _held: Arc<Held>,
}

// SAFETY: the pointers lead into the image that `_held` keeps, which nobody
// writes to.
unsafe impl Send for Pixels {}
// SAFETY: as above.
unsafe impl Sync for Pixels {}

impl FramePlanes for Pixels {
    fn plane(&self, index: usize) -> PixelPlane<'_> {
        let Span {
            start,
            length,
            stride,
        } = self.planes[index];
        PixelPlane {
            // SAFETY: the image has this memory for as long as it is held.
            data: unsafe { std::slice::from_raw_parts(start, length) },
            stride,
        }
    }
}

fn planes(image: &Image) -> Result<(PixelLayout, [Span; 3]), DeviceError> {
    let plane = |index| {
        let data = image.plane_data(index).map_err(media_error)?;
        let stride = image.plane_row_stride(index).map_err(media_error)?;
        Ok::<_, DeviceError>(Span {
            start: data.as_ptr(),
            length: data.len(),
            stride: u32::try_from(stride).map_err(|_| DeviceError::Unsupported)?,
        })
    };
    if image.format().map_err(media_error)? == ImageFormat::RGBA_8888 {
        return Ok((RgbLayout::Rgba.into(), [plane(0)?, NOTHING, NOTHING]));
    }
    let (luma, blue, red) = (plane(0)?, plane(1)?, plane(2)?);
    match image.plane_pixel_stride(1).map_err(media_error)? {
        1 => Ok((YuvLayout::I420.into(), [luma, blue, red])),
        // Blue and red take turns in one plane, which Android describes as two
        // that overlap. Each ends a byte before the other's last sample.
        2 => {
            let layout = if blue.start < red.start {
                YuvLayout::Nv12
            } else {
                YuvLayout::Nv21
            };
            let end = |span: Span| span.start as usize + span.length;
            let start = blue.start.min(red.start);
            let color = Span {
                start,
                length: end(blue).max(end(red)) - start as usize,
                stride: blue.stride,
            };
            Ok((layout.into(), [luma, color, NOTHING]))
        }
        _ => Err(DeviceError::Unsupported),
    }
}
