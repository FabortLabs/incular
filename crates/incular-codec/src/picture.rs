//! Brings frames into the one layout that every encoder takes: NV12, upright,
//! with even sides.

use incular_platform::PhysicalSize;
use incular_video::{
    FramePixels, PixelLayout, PixelPlane, RgbLayout, Rotation, VideoFrame, YuvColor, YuvLayout,
    YuvMatrix, YuvRange,
};

/// The size in which `frame` is encoded: as it is seen, less a last odd row or
/// column. `None` if nothing is left.
pub(crate) fn encoded_size(frame: &VideoFrame) -> Option<PhysicalSize> {
    let size = frame.size();
    let size = PhysicalSize::new(size.width & !1, size.height & !1);
    (!size.is_zero()).then_some(size)
}

/// What the samples that [`write_nv12`] writes stand for.
pub(crate) fn encoded_color(pixels: &FramePixels) -> YuvColor {
    match pixels.layout() {
        PixelLayout::Yuv(_) => pixels.color(),
        PixelLayout::Rgb(_) => YuvColor {
            matrix: YuvMatrix::Bt709,
            range: YuvRange::Limited,
        },
    }
}

/// Writes the picture of [`encoded_size`]: `size.height` rows of brightness
/// into `luma`, and half as many of blue and red in turns into `chroma`.
/// `stride` is from one row to the next in both.
///
/// `pixels` are those of `frame`.
///
/// # Panics
///
/// If a plane is too short.
pub(crate) fn write_nv12(
    frame: &VideoFrame,
    pixels: &FramePixels,
    luma: &mut [u8],
    chroma: &mut [u8],
    stride: usize,
) {
    let Some(size) = encoded_size(frame) else {
        return;
    };
    let (left, top, stored) = frame.crop();
    let source = Source {
        planes: [0, 1, 2].map(|index| {
            pixels.plane(index).unwrap_or(PixelPlane {
                data: &[],
                stride: 0,
            })
        }),
        layout: pixels.layout(),
        left: left as usize,
        top: top as usize,
        width: stored.width as usize,
        height: stored.height as usize,
        rotation: frame.rotation(),
    };
    let (width, height) = (size.width as usize, size.height as usize);
    if source.copy_rows(luma, chroma, stride, width, height) {
        return;
    }
    let rgb = matches!(source.layout, PixelLayout::Rgb(_));
    for y in (0..height).step_by(2) {
        let (upper, lower) = luma[y * stride..].split_at_mut(stride);
        let colors = &mut chroma[y / 2 * stride..][..width];
        for x in (0..width).step_by(2) {
            if rgb {
                let mut sum = [0; 3];
                for (row, line) in [&mut *upper, &mut *lower].into_iter().enumerate() {
                    for column in 0..2 {
                        let pixel = source.rgb(source.place(x + column, y + row));
                        line[x + column] = brightness(pixel);
                        for (sum, part) in sum.iter_mut().zip(pixel) {
                            *sum += part;
                        }
                    }
                }
                let [blue, red] = color(sum.map(|sum| (sum + 2) / 4));
                colors[x] = blue;
                colors[x + 1] = red;
            } else {
                for (row, line) in [&mut *upper, &mut *lower].into_iter().enumerate() {
                    for column in 0..2 {
                        line[x + column] = source.luma(source.place(x + column, y + row));
                    }
                }
                let [blue, red] = source.color(source.place(x, y));
                colors[x] = blue;
                colors[x + 1] = red;
            }
        }
    }
}

struct Source<'a> {
    planes: [PixelPlane<'a>; 3],
    layout: PixelLayout,
    /// The part to show, in stored pixels.
    left: usize,
    top: usize,
    width: usize,
    height: usize,
    rotation: Rotation,
}

impl<'a> Source<'a> {
    fn row(&self, plane: usize, row: usize) -> &'a [u8] {
        let PixelPlane { data, stride } = self.planes[plane];
        &data[row * stride as usize..]
    }

    /// Where the pixel seen at `x` and `y` is stored.
    const fn place(&self, x: usize, y: usize) -> (usize, usize) {
        let (column, row) = match self.rotation {
            Rotation::None => (x, y),
            Rotation::Quarter => (y, self.height - 1 - x),
            Rotation::Half => (self.width - 1 - x, self.height - 1 - y),
            Rotation::ThreeQuarters => (self.width - 1 - y, x),
        };
        (self.left + column, self.top + row)
    }

    fn rgb(&self, (x, y): (usize, usize)) -> [i32; 3] {
        let pixel = &self.row(0, y)[x * 4..][..3];
        let [first, green, third] = [pixel[0], pixel[1], pixel[2]].map(i32::from);
        match self.layout {
            PixelLayout::Rgb(RgbLayout::Bgra) => [third, green, first],
            _ => [first, green, third],
        }
    }

    fn luma(&self, (x, y): (usize, usize)) -> u8 {
        let row = self.row(0, y);
        match self.layout {
            // The high byte of a little-endian sample.
            PixelLayout::Yuv(YuvLayout::P010 | YuvLayout::Uyvy) => row[x * 2 + 1],
            PixelLayout::Yuv(YuvLayout::Yuy2) => row[x * 2],
            _ => row[x],
        }
    }

    /// Blue and red.
    fn color(&self, (x, y): (usize, usize)) -> [u8; 2] {
        let PixelLayout::Yuv(layout) = self.layout else {
            return [128; 2];
        };
        let pair = x / 2;
        match layout {
            YuvLayout::Nv12 => {
                let row = &self.row(1, y / 2)[pair * 2..];
                [row[0], row[1]]
            }
            YuvLayout::Nv21 => {
                let row = &self.row(1, y / 2)[pair * 2..];
                [row[1], row[0]]
            }
            YuvLayout::P010 => {
                let row = &self.row(1, y / 2)[pair * 4..];
                [row[1], row[3]]
            }
            YuvLayout::I420 => [self.row(1, y / 2)[pair], self.row(2, y / 2)[pair]],
            YuvLayout::I422 => [self.row(1, y)[pair], self.row(2, y)[pair]],
            YuvLayout::I444 => [self.row(1, y)[x], self.row(2, y)[x]],
            YuvLayout::Yuy2 => {
                let row = &self.row(0, y)[pair * 4..];
                [row[1], row[3]]
            }
            YuvLayout::Uyvy => {
                let row = &self.row(0, y)[pair * 4..];
                [row[0], row[2]]
            }
            // `YuvLayout` may grow; such a frame is gray.
            _ => [128; 2],
        }
    }

    /// The quick way for what cameras and decoders have. `false` if the picture
    /// needs the slow one.
    fn copy_rows(
        &self,
        luma: &mut [u8],
        chroma: &mut [u8],
        stride: usize,
        width: usize,
        height: usize,
    ) -> bool {
        let PixelLayout::Yuv(layout) = self.layout else {
            return false;
        };
        let is_even = self.left.is_multiple_of(2) && self.top.is_multiple_of(2);
        if self.rotation != Rotation::None
            || !is_even
            || !matches!(layout, YuvLayout::Nv12 | YuvLayout::Nv21 | YuvLayout::I420)
        {
            return false;
        }
        for y in 0..height {
            let from = &self.row(0, self.top + y)[self.left..][..width];
            luma[y * stride..][..width].copy_from_slice(from);
        }
        for y in 0..height / 2 {
            let to = &mut chroma[y * stride..][..width];
            let row = self.top / 2 + y;
            match layout {
                YuvLayout::I420 => {
                    let half = self.left / 2;
                    let blue = &self.row(1, row)[half..][..width / 2];
                    let red = &self.row(2, row)[half..][..width / 2];
                    for ((to, blue), red) in to.as_chunks_mut::<2>().0.iter_mut().zip(blue).zip(red)
                    {
                        *to = [*blue, *red];
                    }
                }
                YuvLayout::Nv21 => {
                    let from = &self.row(1, row)[self.left..][..width];
                    for (to, from) in to
                        .as_chunks_mut::<2>()
                        .0
                        .iter_mut()
                        .zip(from.as_chunks::<2>().0)
                    {
                        *to = [from[1], from[0]];
                    }
                }
                _ => to.copy_from_slice(&self.row(1, row)[self.left..][..width]),
            }
        }
        true
    }
}

/// BT.709 with limited range, in fixed point with 16 bits behind the point.
const fn brightness([red, green, blue]: [i32; 3]) -> u8 {
    ((11_966 * red + 40_254 * green + 4_064 * blue + (16 << 16) + 32_768) >> 16) as u8
}

const fn color([red, green, blue]: [i32; 3]) -> [u8; 2] {
    let from_blue = (-6_596 * red - 22_189 * green + 28_784 * blue + (128 << 16) + 32_768) >> 16;
    let from_red = (28_784 * red - 26_145 * green - 2_639 * blue + (128 << 16) + 32_768) >> 16;
    [from_blue as u8, from_red as u8]
}
