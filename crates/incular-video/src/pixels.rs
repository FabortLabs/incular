//! Pixels in CPU memory: how they lie, and what an app reads of them.

use crate::frame::{Picture, Rotation, VideoFrame};
use incular_image::ImageHandle;
use incular_platform::PhysicalSize;
use incular_wgpu::{RgbLayout, YuvColor, YuvLayout, YuvMatrix, YuvRange};
use std::{fmt, sync::Arc};

/// The size of a frame is zero, or its memory does not hold all of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the frame is empty or reaches outside its memory")]
pub struct InvalidFrame;

/// How the pixels of a frame lie in memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PixelLayout {
    /// Four bytes a pixel in one plane. Frames are opaque: the fourth is
    /// ignored.
    Rgb(RgbLayout),
    Yuv(YuvLayout),
}

impl From<RgbLayout> for PixelLayout {
    fn from(layout: RgbLayout) -> Self {
        Self::Rgb(layout)
    }
}

impl From<YuvLayout> for PixelLayout {
    fn from(layout: YuvLayout) -> Self {
        Self::Yuv(layout)
    }
}

impl PixelLayout {
    #[must_use]
    pub const fn plane_count(self) -> usize {
        match self {
            Self::Rgb(_) => 1,
            Self::Yuv(layout) => layout.plane_count(),
        }
    }

    /// The bytes of a row, and the rows, of plane `index` in a frame of `size`.
    #[must_use]
    pub const fn plane_shape(self, size: PhysicalSize, index: usize) -> (usize, usize) {
        let (width, height) = (size.width as usize, size.height as usize);
        let (half_width, half_height) = (width.div_ceil(2), height.div_ceil(2));
        match (self, index) {
            (Self::Rgb(_), _) => (width * 4, height),
            (Self::Yuv(YuvLayout::P010), 0) => (width * 2, height),
            (Self::Yuv(YuvLayout::P010), _) => (half_width * 4, half_height),
            (Self::Yuv(YuvLayout::Yuy2 | YuvLayout::Uyvy), _) => (half_width * 4, height),
            (_, 0) => (width, height),
            (Self::Yuv(YuvLayout::I444), _) => (width, height),
            (Self::Yuv(YuvLayout::I422), _) => (half_width, height),
            (Self::Yuv(YuvLayout::I420), _) => (half_width, half_height),
            // Two samples alternate.
            _ => (half_width * 2, half_height),
        }
    }

    pub(crate) fn check(
        self,
        size: PhysicalSize,
        planes: &dyn FramePlanes,
    ) -> Result<(), InvalidFrame> {
        if size.is_zero() {
            return Err(InvalidFrame);
        }
        for index in 0..self.plane_count() {
            let (row, rows) = self.plane_shape(size, index);
            let PixelPlane { data, stride } = planes.plane(index);
            let stride = stride as usize;
            let needed = stride
                .checked_mul(rows - 1)
                .and_then(|start| start.checked_add(row));
            if stride < row || needed.is_none_or(|needed| data.len() < needed) {
                return Err(InvalidFrame);
            }
        }
        Ok(())
    }
}

/// One plane of a frame in CPU memory.
#[derive(Clone, Copy)]
pub struct PixelPlane<'a> {
    /// The rows, from the top. The last one may end without padding.
    pub data: &'a [u8],
    /// Bytes from one row to the next.
    pub stride: u32,
}

impl fmt::Debug for PixelPlane<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PixelPlane")
            .field("bytes", &self.data.len())
            .field("stride", &self.stride)
            .finish()
    }
}

impl<'a> PixelPlane<'a> {
    fn row(self, row: usize) -> &'a [u8] {
        &self.data[row * self.stride as usize..]
    }
}

/// The memory of a frame, such as a mapped buffer of a driver. Dropping it
/// gives the buffer back.
pub trait FramePlanes: Send + Sync + 'static {
    /// The plane `index` of the frame's [`PixelLayout`]; it is only asked for
    /// those the layout has. The same call returns the same memory every time.
    fn plane(&self, index: usize) -> PixelPlane<'_>;
}

/// Planes in one block of memory, each from an offset with a stride.
pub(crate) struct Tight<const PLANES: usize> {
    memory: Vec<u8>,
    planes: [(usize, u32); PLANES],
}

impl<const PLANES: usize> Tight<PLANES> {
    pub(crate) const fn new(memory: Vec<u8>, planes: [(usize, u32); PLANES]) -> Self {
        Self { memory, planes }
    }
}

impl Tight<3> {
    /// Planes that follow each other without gaps.
    pub(crate) fn packed(
        layout: PixelLayout,
        size: PhysicalSize,
        memory: Vec<u8>,
    ) -> Result<Self, InvalidFrame> {
        let mut start = 0_usize;
        let mut planes = [(0, 0); 3];
        for (index, plane) in planes.iter_mut().enumerate().take(layout.plane_count()) {
            let (row, rows) = layout.plane_shape(size, index);
            if start > memory.len() {
                return Err(InvalidFrame);
            }
            *plane = (start, u32::try_from(row).map_err(|_| InvalidFrame)?);
            start = start.saturating_add(row.saturating_mul(rows));
        }
        Ok(Self::new(memory, planes))
    }
}

impl<const PLANES: usize> FramePlanes for Tight<PLANES> {
    fn plane(&self, index: usize) -> PixelPlane<'_> {
        let (start, stride) = self.planes[index];
        PixelPlane {
            data: &self.memory[start..],
            stride,
        }
    }
}

enum Memory {
    /// A frame whose picture is in CPU memory.
    Frame(Arc<Picture>),
    /// A frame that was mapped or copied to be read.
    Mapped(Box<dyn FramePlanes>),
}

/// The pixels of a [`VideoFrame`], from [`VideoFrame::read`].
///
/// [`Self::to_rgba`] and [`Self::to_luma`] copy the picture as it is seen.
/// [`Self::plane`] shows the memory itself, without a copy: neither cropped
/// nor turned.
pub struct FramePixels {
    memory: Memory,
    layout: PixelLayout,
    stored: PhysicalSize,
    crop: (u32, u32, PhysicalSize),
    rotation: Rotation,
    color: YuvColor,
}

/// What a system's frame gives the CPU to read.
pub(crate) struct ReadPlanes {
    pub(crate) layout: PixelLayout,
    pub(crate) planes: Box<dyn FramePlanes>,
    /// What the system says of the colors.
    pub(crate) color: Option<YuvColor>,
    /// Where it may differ from the frame's: a browser reads what the video
    /// shows now, and a phone that was turned meanwhile has swapped the sides.
    pub(crate) size: Option<PhysicalSize>,
}

impl FramePixels {
    pub(crate) fn new(read: ReadPlanes, frame: &VideoFrame) -> Self {
        let mut pixels = Self::of(Memory::Mapped(read.planes), read.layout, frame);
        pixels.color = frame.color().or(read.color).unwrap_or_default();
        if let Some(size) = read.size
            && size != pixels.stored
        {
            // The part to show was of another picture.
            pixels.stored = size;
            pixels.crop = (0, 0, size);
        }
        pixels
    }

    pub(crate) fn shared(layout: PixelLayout, picture: Arc<Picture>, frame: &VideoFrame) -> Self {
        Self::of(Memory::Frame(picture), layout, frame)
    }

    fn of(memory: Memory, layout: PixelLayout, frame: &VideoFrame) -> Self {
        Self {
            memory,
            layout,
            stored: frame.stored_size(),
            crop: frame.crop(),
            rotation: frame.rotation(),
            color: frame.color().unwrap_or_default(),
        }
    }

    #[must_use]
    pub const fn layout(&self) -> PixelLayout {
        self.layout
    }

    /// Width and height as it is stored, which [`Self::plane`] shows.
    #[must_use]
    pub const fn stored_size(&self) -> PhysicalSize {
        self.stored
    }

    /// Width and height of the picture as it is seen, which the copies have.
    #[must_use]
    pub const fn size(&self) -> PhysicalSize {
        self.rotation.turned(self.crop.2)
    }

    /// What the samples of a YUV frame stand for.
    #[must_use]
    pub const fn color(&self) -> YuvColor {
        self.color
    }

    /// The plane `index` in memory, or `None` if the layout has fewer.
    #[must_use]
    pub fn plane(&self, index: usize) -> Option<PixelPlane<'_>> {
        (index < self.layout.plane_count()).then(|| match &self.memory {
            Memory::Mapped(planes) => planes.plane(index),
            Memory::Frame(picture) => match &**picture {
                Picture::Memory { planes, .. } => planes.plane(index),
                Picture::Native(_) => unreachable!("made from a frame in memory"),
            },
        })
    }

    /// The picture as it is seen, in opaque RGBA of 8 bits a channel, without
    /// gaps between the rows. This converts and copies every pixel.
    #[must_use]
    pub fn to_rgba(&self) -> Vec<u8> {
        match self.layout {
            PixelLayout::Rgb(RgbLayout::Rgba) => {
                self.copy([0, 0, 0, 255], |[line, ..], x| match line[x * 4..] {
                    [red, green, blue, ..] => [red, green, blue, 255],
                    _ => unreachable!("the frame was checked"),
                })
            }
            PixelLayout::Rgb(RgbLayout::Bgra) => {
                self.copy([0, 0, 0, 255], |[line, ..], x| match line[x * 4..] {
                    [blue, green, red, ..] => [red, green, blue, 255],
                    _ => unreachable!("the frame was checked"),
                })
            }
            PixelLayout::Yuv(layout) => {
                let color = Conversion::new(self.color);
                self.copy([0, 0, 0, 255], |lines, x| {
                    color.rgba(sample(layout, lines, x))
                })
            }
        }
        .into_flattened()
    }

    /// Only the brightness of the picture as it is seen, a byte a pixel: all
    /// that barcodes and most machine vision need. The samples of a YUV frame
    /// are not changed, so black may be 16 and white 235; see [`Self::color`].
    #[must_use]
    pub fn to_luma(&self) -> Vec<u8> {
        match self.layout {
            PixelLayout::Yuv(layout) => self.copy(0, |lines, x| luma(layout, lines[0], x)),
            PixelLayout::Rgb(layout) => self.copy(0, |lines, x| {
                let pixel = &lines[0][x * 4..];
                let (red, blue) = match layout {
                    RgbLayout::Rgba => (pixel[0], pixel[2]),
                    RgbLayout::Bgra => (pixel[2], pixel[0]),
                };
                let sum =
                    u32::from(red) * 77 + u32::from(pixel[1]) * 150 + u32::from(blue) * 29 + 128;
                (sum >> 8) as u8
            }),
        }
    }

    /// The picture as it is seen, as an image for the widgets.
    #[must_use]
    pub fn to_image(&self) -> ImageHandle {
        let size = self.size();
        ImageHandle::from_rgba8(size.width, size.height, self.to_rgba())
            .expect("four bytes for each pixel")
    }

    fn planes(&self) -> [PixelPlane<'_>; 3] {
        const NONE: PixelPlane<'_> = PixelPlane {
            data: &[],
            stride: 0,
        };
        [0, 1, 2].map(|index| self.plane(index).unwrap_or(NONE))
    }

    /// Fills a picture of [`Self::size`] with what `pixel` makes of the rows
    /// that hold it, one for each plane, and its place in a row.
    fn copy<T: Copy>(&self, blank: T, pixel: impl Fn([&[u8]; 3], usize) -> T) -> Vec<T> {
        let planes = self.planes();
        let (left, top, size) = self.crop;
        let (left, top) = (left as usize, top as usize);
        let (width, height) = (size.width as usize, size.height as usize);
        let mut picture = vec![blank; width * height];
        let halves_rows = matches!(
            self.layout,
            PixelLayout::Yuv(YuvLayout::Nv12 | YuvLayout::Nv21 | YuvLayout::P010 | YuvLayout::I420)
        );
        for y in 0..height {
            let row = top + y;
            let color_row = if halves_rows { row / 2 } else { row };
            let lines = [
                planes[0].row(row),
                planes[1]
                    .data
                    .get(color_row * planes[1].stride as usize..)
                    .unwrap_or(&[]),
                planes[2]
                    .data
                    .get(color_row * planes[2].stride as usize..)
                    .unwrap_or(&[]),
            ];
            for x in 0..width {
                let place = match self.rotation {
                    Rotation::None => y * width + x,
                    Rotation::Quarter => x * height + (height - 1 - y),
                    Rotation::Half => (height - 1 - y) * width + (width - 1 - x),
                    Rotation::ThreeQuarters => (width - 1 - x) * height + y,
                };
                picture[place] = pixel(lines, left + x);
            }
        }
        picture
    }
}

impl fmt::Debug for FramePixels {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("FramePixels")
            .field("layout", &self.layout)
            .field("stored_size", &self.stored)
            .finish_non_exhaustive()
    }
}

fn luma(layout: YuvLayout, line: &[u8], x: usize) -> u8 {
    match layout {
        // The high byte of a little-endian sample.
        YuvLayout::P010 => line[x * 2 + 1],
        YuvLayout::Yuy2 => line[x * 2],
        YuvLayout::Uyvy => line[x * 2 + 1],
        _ => line[x],
    }
}

/// The samples of a pixel in 8 bits.
fn sample(layout: YuvLayout, lines: [&[u8]; 3], x: usize) -> [u8; 3] {
    let [first, second, third] = lines;
    let pair = x / 2;
    let (blue, red) = match layout {
        YuvLayout::Nv12 => (second[pair * 2], second[pair * 2 + 1]),
        YuvLayout::Nv21 => (second[pair * 2 + 1], second[pair * 2]),
        YuvLayout::P010 => (second[pair * 4 + 1], second[pair * 4 + 3]),
        YuvLayout::I420 | YuvLayout::I422 => (second[pair], third[pair]),
        YuvLayout::I444 => (second[x], third[x]),
        YuvLayout::Yuy2 => (first[pair * 4 + 1], first[pair * 4 + 3]),
        YuvLayout::Uyvy => (first[pair * 4], first[pair * 4 + 2]),
        // `YuvLayout` may grow; frames of a new layout fail earlier.
        _ => (128, 128),
    };
    [luma(layout, first, x), blue, red]
}

/// YUV to RGB in fixed point, with 16 bits behind the point.
struct Conversion {
    black: i32,
    luma: i32,
    red_from_red: i32,
    green_from_blue: i32,
    green_from_red: i32,
    blue_from_blue: i32,
}

impl Conversion {
    #[expect(clippy::cast_possible_truncation, reason = "small factors")]
    fn new(color: YuvColor) -> Self {
        let (red, blue) = match color.matrix {
            YuvMatrix::Bt601 => (0.299, 0.114),
            YuvMatrix::Bt709 => (0.2126, 0.0722),
            YuvMatrix::Bt2020 => (0.2627, 0.0593),
        };
        let green = 1. - red - blue;
        let (black, luma, chroma) = match color.range {
            YuvRange::Limited => (16, 255. / 219., 255. / 224.),
            YuvRange::Full => (0, 1., 1.),
        };
        let fixed = |factor: f64| (factor * 65536.).round() as i32;
        Self {
            black,
            luma: fixed(luma),
            red_from_red: fixed(2. * (1. - red) * chroma),
            green_from_blue: fixed(-2. * blue * (1. - blue) / green * chroma),
            green_from_red: fixed(-2. * red * (1. - red) / green * chroma),
            blue_from_blue: fixed(2. * (1. - blue) * chroma),
        }
    }

    fn rgba(&self, [y, u, v]: [u8; 3]) -> [u8; 4] {
        let y = (i32::from(y) - self.black) * self.luma + 32768;
        let (u, v) = (i32::from(u) - 128, i32::from(v) - 128);
        let byte = |value: i32| (value >> 16).clamp(0, 255) as u8;
        [
            byte(y + v * self.red_from_red),
            byte(y + u * self.green_from_blue + v * self.green_from_red),
            byte(y + u * self.blue_from_blue),
            255,
        ]
    }
}
