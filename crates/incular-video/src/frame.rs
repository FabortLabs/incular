//! One picture of a camera, a screen or a decoder.

use crate::{
    native::{Imports, NativePicture},
    pixels::{FramePixels, FramePlanes, InvalidFrame, PixelLayout, Tight},
};
use incular_platform::{
    PhysicalSize,
    device::{DeviceError, DeviceFuture},
};
use incular_wgpu::{GpuDevice, GpuTexture, GpuTextureError, RgbLayout, YuvColor, YuvPlane};
use std::{fmt, sync::Arc, time::Duration};

/// How far to turn a stored picture clockwise to see it upright. Phones film
/// sideways and leave the turning to whoever shows the picture.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Rotation {
    #[default]
    None,
    Quarter,
    Half,
    ThreeQuarters,
}

impl Rotation {
    /// From a clockwise angle, which is rounded to a quarter turn. Negative
    /// angles turn the other way.
    #[must_use]
    pub const fn from_degrees(degrees: i32) -> Self {
        match (degrees.rem_euclid(360) + 45) / 90 {
            1 => Self::Quarter,
            2 => Self::Half,
            3 => Self::ThreeQuarters,
            _ => Self::None,
        }
    }

    #[must_use]
    pub const fn quarter_turns(self) -> u8 {
        self as u8
    }

    #[must_use]
    pub const fn degrees(self) -> u16 {
        self as u16 * 90
    }

    /// The size a picture of `size` has once it is turned.
    #[must_use]
    pub const fn turned(self, size: PhysicalSize) -> PhysicalSize {
        match self {
            Self::None | Self::Half => size,
            Self::Quarter | Self::ThreeQuarters => PhysicalSize::new(size.height, size.width),
        }
    }
}

/// The part of the stored picture to show, in stored pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Crop {
    pub(crate) x: u32,
    pub(crate) y: u32,
    pub(crate) size: PhysicalSize,
}

pub(crate) enum Picture {
    Memory {
        layout: PixelLayout,
        planes: Box<dyn FramePlanes>,
    },
    Native(NativePicture),
}

/// A picture of a camera, a screen or a video, where the system put it.
///
/// It is a handle: clones share the picture, and it may cross threads. The
/// producer gets its buffer back when the last clone is dropped, and most have
/// only a few. Keep one frame, or copy it with [`Self::read`], but do not
/// collect them.
///
/// Show frames with a [`VideoTexture`](crate::VideoTexture).
#[derive(Clone)]
pub struct VideoFrame {
    pub(crate) picture: Arc<Picture>,
    stored: PhysicalSize,
    crop: Option<Crop>,
    rotation: Rotation,
    color: Option<YuvColor>,
    timestamp: Duration,
}

impl VideoFrame {
    /// A frame in CPU memory. `planes` keeps the memory: it is dropped with the
    /// last clone of the frame, which is when a driver may have its buffer
    /// back.
    ///
    /// # Errors
    ///
    /// The size is zero, or a plane is too short for it.
    pub fn from_planes(
        layout: impl Into<PixelLayout>,
        size: PhysicalSize,
        planes: impl FramePlanes,
    ) -> Result<Self, InvalidFrame> {
        let layout = layout.into();
        layout.check(size, &planes)?;
        Ok(Self::new(
            Picture::Memory {
                layout,
                planes: Box::new(planes),
            },
            size,
        ))
    }

    /// An opaque RGB frame of four bytes a pixel, without gaps between the
    /// rows.
    ///
    /// # Errors
    ///
    /// The size is zero, or `pixels` is too short for it.
    pub fn from_rgb(
        layout: RgbLayout,
        size: PhysicalSize,
        pixels: impl Into<Vec<u8>>,
    ) -> Result<Self, InvalidFrame> {
        let stride = size.width.checked_mul(4).ok_or(InvalidFrame)?;
        Self::from_planes(layout, size, Tight::new(pixels.into(), [(0, stride)]))
    }

    /// A YUV frame of 8 or 16 bits a sample whose planes follow each other
    /// without gaps, as many files and libraries have it.
    ///
    /// # Errors
    ///
    /// The size is zero, or `samples` is too short for it.
    pub fn from_yuv(
        layout: incular_wgpu::YuvLayout,
        size: PhysicalSize,
        samples: impl Into<Vec<u8>>,
    ) -> Result<Self, InvalidFrame> {
        let layout = PixelLayout::from(layout);
        let planes = Tight::packed(layout, size, samples.into())?;
        Self::from_planes(layout, size, planes)
    }

    pub(crate) fn new(picture: Picture, stored: PhysicalSize) -> Self {
        Self {
            picture: Arc::new(picture),
            stored,
            crop: None,
            rotation: Rotation::None,
            color: None,
            timestamp: Duration::ZERO,
        }
    }

    /// When the picture was taken, on a clock of its producer: only the time
    /// between two frames means something.
    #[must_use]
    pub const fn with_timestamp(mut self, timestamp: Duration) -> Self {
        self.timestamp = timestamp;
        self
    }

    /// How far to turn it to see it upright.
    #[must_use]
    pub const fn with_rotation(mut self, rotation: Rotation) -> Self {
        self.rotation = rotation;
        self
    }

    /// Which colors its YUV samples stand for. Without it, what the system
    /// says of the frame holds, or else BT.709 with limited range.
    #[must_use]
    pub const fn with_color(mut self, color: YuvColor) -> Self {
        self.color = Some(color);
        self
    }

    /// Shows only the area of `size` from `x` and `y` on, in stored pixels.
    /// Decoders add padding that it cuts off.
    ///
    /// # Errors
    ///
    /// The area is empty or reaches outside the picture.
    pub fn with_crop(mut self, x: u32, y: u32, size: PhysicalSize) -> Result<Self, InvalidFrame> {
        let inside = |start: u32, length: u32, full: u32| {
            length > 0 && start.checked_add(length).is_some_and(|end| end <= full)
        };
        if !inside(x, size.width, self.stored.width) || !inside(y, size.height, self.stored.height)
        {
            return Err(InvalidFrame);
        }
        self.crop = (size != self.stored).then_some(Crop { x, y, size });
        Ok(self)
    }

    /// Width and height of the picture as it is seen: cropped and upright.
    #[must_use]
    pub fn size(&self) -> PhysicalSize {
        self.rotation.turned(self.cropped_size())
    }

    /// Width and height as it is stored: with padding, and maybe sideways.
    #[must_use]
    pub const fn stored_size(&self) -> PhysicalSize {
        self.stored
    }

    /// The part of the stored picture to show: `x`, `y` and size.
    #[must_use]
    pub fn crop(&self) -> (u32, u32, PhysicalSize) {
        self.crop
            .map_or((0, 0, self.stored), |crop| (crop.x, crop.y, crop.size))
    }

    pub(crate) fn cropped_size(&self) -> PhysicalSize {
        self.crop.map_or(self.stored, |crop| crop.size)
    }

    #[must_use]
    pub const fn rotation(&self) -> Rotation {
        self.rotation
    }

    #[must_use]
    pub const fn timestamp(&self) -> Duration {
        self.timestamp
    }

    /// The colors its producer named with [`Self::with_color`].
    #[must_use]
    pub const fn color(&self) -> Option<YuvColor> {
        self.color
    }

    /// Lets the CPU see the pixels, for barcodes, machine vision or saving.
    /// Showing the frame needs none of this and is far cheaper.
    ///
    /// Frames in a buffer that the CPU reaches are not copied. Browsers have to
    /// copy and convert them. A frame that only the GPU can read answers
    /// [`Unsupported`](incular_platform::device::DeviceError::Unsupported), and
    /// a browser's frame whose camera or capture was closed answers
    /// [`Unavailable`](incular_platform::device::DeviceError::Unavailable).
    pub fn read(&self) -> DeviceFuture<FramePixels> {
        DeviceFuture::ready(match &*self.picture {
            Picture::Memory { layout, .. } => {
                Ok(FramePixels::shared(*layout, self.picture.clone(), self))
            }
            Picture::Native(native) => native.read().and_then(|read| {
                // Whoever reads the pixels relies on it.
                let size = read.size.unwrap_or(self.stored);
                match read.layout.check(size, &*read.planes) {
                    Ok(()) => Ok(FramePixels::new(read, self)),
                    Err(error) => Err(DeviceError::Platform {
                        code: 0,
                        message: error.to_string(),
                    }),
                }
            }),
        })
    }

    /// The frame as a texture of the renderer's device, for a
    /// [`GpuTextureSource`](incular_wgpu::GpuTextureSource) of your own.
    /// [`VideoTexture`](crate::VideoTexture) does this and more. Cropped, but
    /// not turned.
    ///
    /// # Errors
    ///
    /// The renderer cannot show the frame.
    pub fn open(&self, gpu: &GpuDevice) -> Result<GpuTexture, GpuTextureError> {
        self.open_with(gpu, None, &mut Imports::default())
            .map(|opened| opened.texture)
    }

    /// `kept` is a texture that an earlier frame was copied to.
    pub(crate) fn open_with(
        &self,
        gpu: &GpuDevice,
        kept: Option<GpuTexture>,
        imports: &mut Imports,
    ) -> Result<Opened, GpuTextureError> {
        let mut opened = match &*self.picture {
            Picture::Memory { layout, planes } => {
                let texture = upload(gpu, kept, *layout, self.stored, &**planes)?;
                Opened {
                    kept: Some(texture.clone()),
                    texture,
                    reads_frame: false,
                }
            }
            Picture::Native(native) => native.open(gpu, kept, imports)?,
        };
        if let Some(color) = self.color {
            opened.texture = opened.texture.with_yuv_color(color);
        }
        if let Some(Crop { x, y, size }) = self.crop {
            opened.texture = opened.texture.cropped(x, y, size.width, size.height)?;
        }
        Ok(opened)
    }
}

impl fmt::Debug for VideoFrame {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("VideoFrame")
            .field("stored_size", &self.stored)
            .field("rotation", &self.rotation)
            .field("timestamp", &self.timestamp)
            .finish_non_exhaustive()
    }
}

/// A frame that the renderer can draw.
pub(crate) struct Opened {
    pub(crate) texture: GpuTexture,
    /// The texture, if the next frame may be copied over it.
    pub(crate) kept: Option<GpuTexture>,
    /// The GPU reads the frame's own memory, which must stay until it is done.
    pub(crate) reads_frame: bool,
}

/// Copies a frame from CPU memory into `kept`, or a new texture if that one
/// does not fit.
pub(crate) fn upload(
    gpu: &GpuDevice,
    kept: Option<GpuTexture>,
    layout: PixelLayout,
    size: PhysicalSize,
    planes: &dyn FramePlanes,
) -> Result<GpuTexture, GpuTextureError> {
    let kept = kept.filter(|old| {
        old.gpu() == gpu
            && old.size() == size
            && match layout {
                PixelLayout::Yuv(layout) => old.yuv_layout() == Some(layout),
                PixelLayout::Rgb(layout) => old.rgb_layout() == Some(layout),
            }
    });
    let plane = |index| {
        let plane = planes.plane(index);
        YuvPlane {
            data: plane.data,
            stride: plane.stride,
        }
    };
    match layout {
        PixelLayout::Yuv(layout) => {
            let texture = match kept {
                Some(texture) => texture,
                None => gpu.create_yuv_texture(layout, size)?,
            };
            let planes = [0, 1, 2].map(|index| {
                // A frame of fewer planes is not asked for the others.
                if index < layout.plane_count() {
                    plane(index)
                } else {
                    YuvPlane {
                        data: &[],
                        stride: 0,
                    }
                }
            });
            texture.write_yuv(&planes[..layout.plane_count()])?;
            Ok(texture)
        }
        PixelLayout::Rgb(layout) => {
            let texture = match kept {
                Some(texture) => texture,
                None => gpu.create_rgb_texture(layout, size)?,
            };
            texture.write_rgb(plane(0))?;
            Ok(texture)
        }
    }
}
