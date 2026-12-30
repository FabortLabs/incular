//! Brings frames into the one layout that every encoder takes: NV12, upright,
//! in the size and the colors of the video.

use incular_platform::PhysicalSize;
use incular_video::{
    FramePixels, PixelLayout, RgbLayout, Rotation, VideoFrame, YuvColor, YuvLayout, YuvMatrix,
    YuvRange,
};
use std::ops::Range;

/// The size in which `frame` is encoded unless the app chose another: as it is
/// seen, less a last odd row or column. `None` if nothing is left.
pub(crate) fn encoded_size(frame: &VideoFrame) -> Option<PhysicalSize> {
    even(frame.size())
}

/// `size` less a last odd row or column. `None` if nothing is left.
pub(crate) fn even(size: PhysicalSize) -> Option<PhysicalSize> {
    let size = PhysicalSize::new(size.width & !1, size.height & !1);
    (!size.is_zero()).then_some(size)
}

/// The colors of a video whose first frame has these pixels.
pub(crate) fn encoded_color(pixels: &FramePixels) -> YuvColor {
    match pixels.layout() {
        PixelLayout::Yuv(_) => pixels.color(),
        PixelLayout::Rgb(_) => YuvColor {
            matrix: YuvMatrix::Bt709,
            range: YuvRange::Limited,
        },
    }
}

/// A part of the picture of a video, in pixels. All numbers are even.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Area {
    pub(crate) left: u32,
    pub(crate) top: u32,
    pub(crate) size: PhysicalSize,
}

/// Where a frame that is seen as `seen` goes in a video of `size`: in the
/// middle, as large as it fits. The rest is black.
pub(crate) fn placed(seen: PhysicalSize, size: PhysicalSize) -> Area {
    let across = f64::from(size.width) / f64::from(seen.width.max(1));
    let down = f64::from(size.height) / f64::from(seen.height.max(1));
    let scale = across.min(down);
    let fit = |seen: u32, whole: u32| {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a positive number, and no larger than the whole"
        )]
        let side = (f64::from(seen) * scale).round() as u32 & !1;
        // What a rounded crop lacks is not worth a black line.
        if whole.saturating_sub(side) <= (whole / 64).max(2) {
            whole
        } else {
            side.max(2)
        }
    };
    let part = PhysicalSize::new(fit(seen.width, size.width), fit(seen.height, size.height));
    Area {
        left: ((size.width - part.width) / 2) & !1,
        top: ((size.height - part.height) / 2) & !1,
        size: part,
    }
}

/// Memory for a picture: `size.height` rows of brightness in `luma`, and half
/// as many of blue and red in turns in `chroma`. `stride` is from one row to the
/// next in both. `size` is even.
pub(crate) struct Nv12<'a> {
    pub(crate) luma: &'a mut [u8],
    pub(crate) chroma: &'a mut [u8],
    pub(crate) stride: usize,
    pub(crate) size: PhysicalSize,
    pub(crate) color: YuvColor,
}

/// Writes `frame`, whose pixels are `pixels`, as [`placed`] has it.
///
/// # Panics
///
/// If a plane is too short.
pub(crate) fn write_nv12(frame: &VideoFrame, pixels: &FramePixels, to: Nv12<'_>) {
    let Some(seen) = encoded_size(frame).filter(|_| !to.size.is_zero()) else {
        return;
    };
    let area = placed(seen, to.size);
    let Nv12 {
        luma,
        chroma,
        stride,
        ..
    } = to;
    let (width, height) = (to.size.width as usize, to.size.height as usize);
    if area.size != to.size {
        let black = match to.color.range {
            YuvRange::Limited => 16,
            YuvRange::Full => 0,
        };
        for row in luma.chunks_mut(stride).take(height) {
            row[..width].fill(black);
        }
        for row in chroma.chunks_mut(stride).take(height / 2) {
            row[..width].fill(128);
        }
    }
    let (left, top) = (area.left as usize, area.top as usize);
    let luma = &mut luma[top * stride + left..];
    let chroma = &mut chroma[top / 2 * stride + left..];
    let (width, height) = (area.size.width as usize, area.size.height as usize);
    let (seen_width, seen_height) = (seen.width as usize, seen.height as usize);
    let is_scaled = area.size != seen;
    let scale = |divisor: usize| {
        is_scaled.then(|| Scale {
            across: Axis::new(seen_width / divisor, width / divisor),
            down: Axis::new(seen_height / divisor, height / divisor),
        })
    };
    let (whole, half) = (scale(1), scale(2));
    let views = Source::new(frame, pixels).views();
    let whole_target = Target {
        stride,
        step: 1,
        width,
        height,
    };
    let is_yuv = matches!(pixels.layout(), PixelLayout::Yuv(_));
    if is_yuv && pixels.color() == to.color {
        let [bright, blue, red] = &views;
        whole_target.fill(luma, bright, whole.as_ref());
        if half.is_none() && blue.is_paired_with(red) {
            let both = Target {
                height: height / 2,
                ..whole_target
            };
            both.fill(chroma, &blue.of_bytes(), None);
        } else {
            let colors = Target {
                stride,
                step: 2,
                width: width / 2,
                height: height / 2,
            };
            colors.fill(chroma, blue, half.as_ref());
            colors.fill(&mut chroma[1..], red, half.as_ref());
        }
        return;
    }
    // The colors of YUV are in a grid of half the size.
    let divisors = if is_yuv { [1, 2, 2] } else { [1; 3] };
    let mut memory = [const { Vec::new() }; 3];
    if is_scaled {
        for ((memory, view), divisor) in memory.iter_mut().zip(&views).zip(divisors) {
            let (width, height) = (width / divisor, height / divisor);
            let packed = Target {
                stride: width,
                step: 1,
                width,
                height,
            };
            *memory = vec![0; width * height];
            let scale = if divisor == 1 { &whole } else { &half };
            packed.fill(memory, view, scale.as_ref());
        }
    }
    let mut views = views;
    if is_scaled {
        for ((view, memory), divisor) in views.iter_mut().zip(&memory).zip(divisors) {
            *view = View {
                data: memory,
                start: 0,
                across: 1,
                down: (width / divisor).cast_signed(),
            };
        }
    }
    let matrix = Matrix::new(is_yuv.then(|| pixels.color()), to.color);
    // Two rows of the three parts, laid out so that the compiler can calculate
    // several pixels at a time.
    let mut lines = [const { [const { Vec::new() }; 3] }; 2];
    for y in (0..height).step_by(2) {
        for (row, parts) in lines.iter_mut().enumerate() {
            for ((part, view), divisor) in parts.iter_mut().zip(&views).zip(divisors) {
                view.read_row((y + row) / divisor, width / divisor, divisor, part);
            }
            let [first, second, third] = &*parts;
            let pixels = first.iter().zip(second).zip(third);
            let row = luma[(y + row) * stride..][..width].iter_mut();
            for (to, ((first, second), third)) in row.zip(pixels) {
                *to = matrix.part(0, [*first, *second, *third]);
            }
        }
        let row = chroma[y / 2 * stride..][..width].as_chunks_mut::<2>().0;
        for (index, to) in row.iter_mut().enumerate() {
            let mean = [0, 1, 2].map(|part| {
                let [upper, lower] = [&lines[0][part], &lines[1][part]];
                let x = index * 2;
                (upper[x] + upper[x + 1] + lower[x] + lower[x + 1] + 2) / 4
            });
            *to = [matrix.part(1, mean), matrix.part(2, mean)];
        }
    }
}

/// Where to write one of the parts of a picture.
#[derive(Clone, Copy)]
struct Target {
    stride: usize,
    /// From one pixel to the next.
    step: usize,
    width: usize,
    height: usize,
}

impl Target {
    /// Goes through the picture in squares: the rows of a turned one are far
    /// apart in memory, and the cache cannot hold all of them.
    fn tiles(self, mut each: impl FnMut(Range<usize>, Range<usize>)) {
        const SIDE: usize = 32;
        for top in (0..self.height).step_by(SIDE) {
            for left in (0..self.width).step_by(SIDE) {
                each(
                    left..self.width.min(left + SIDE),
                    top..self.height.min(top + SIDE),
                );
            }
        }
    }

    fn fill(self, bytes: &mut [u8], view: &View<'_>, scale: Option<&Scale>) {
        let length = (self.width - 1) * self.step + 1;
        if let Some(scale) = scale {
            let mut line = Vec::new();
            for y in 0..self.height {
                scale.mix_rows(view, y, &mut line);
                let row = bytes[y * self.stride..][..length].iter_mut();
                scale.across.mix(&line, row.step_by(self.step));
            }
        } else if (self.step, view.across) == (1, 1) {
            for y in 0..self.height {
                let from = &view.data[view.place(0, y)..][..self.width];
                bytes[y * self.stride..][..self.width].copy_from_slice(from);
            }
        } else {
            self.tiles(|columns, rows| {
                for y in rows {
                    let row = &mut bytes[y * self.stride..][..length];
                    let row = row[columns.start * self.step..].iter_mut();
                    let row = row.step_by(self.step).take(columns.len());
                    let mut place = view.place(columns.start, y);
                    for to in row {
                        *to = view.data[place];
                        place = place.wrapping_add_signed(view.across);
                    }
                }
            });
        }
    }
}

/// One part of the pixels, like their brightness, in the order in which they are
/// seen.
#[derive(Clone, Copy)]
struct View<'a> {
    data: &'a [u8],
    /// The place of the first, and the ways to the next to the right and below.
    start: isize,
    across: isize,
    down: isize,
}

impl View<'_> {
    #[inline]
    const fn place(&self, x: usize, y: usize) -> usize {
        (self.start + x.cast_signed() * self.across + y.cast_signed() * self.down).cast_unsigned()
    }

    /// Puts `count` samples of row `y` in `line`, each `times` times.
    fn read_row(&self, y: usize, count: usize, times: usize, line: &mut Vec<i32>) {
        line.clear();
        let mut place = self.place(0, y);
        for _ in 0..count {
            let sample = i32::from(self.data[place]);
            line.extend(std::iter::repeat_n(sample, times));
            place = place.wrapping_add_signed(self.across);
        }
    }

    /// Whether the two are blue and red in turns, as the target has them.
    fn is_paired_with(&self, other: &View<'_>) -> bool {
        std::ptr::eq(self.data, other.data)
            && (self.across, other.across) == (2, 2)
            && other.start == self.start + 1
    }

    /// Both parts of a pair.
    const fn of_bytes(mut self) -> Self {
        self.across = 1;
        self
    }
}

/// What the weights of an output pixel come to in one direction.
const ONE: u32 = 256;

/// How the pixels of a picture of another size come out of this one.
struct Scale {
    across: Axis,
    down: Axis,
}

impl Scale {
    /// Makes the row `y` of the output, still as wide as the source, in `line`.
    fn mix_rows(&self, view: &View<'_>, y: usize, line: &mut Vec<u16>) {
        line.clear();
        line.resize(self.across.from, 0);
        for (y, weight) in self.down.at(y) {
            // At most `ONE`, and so is their sum.
            let weight = weight as u16;
            let mut place = view.place(0, y);
            if let 1 | 2 = view.across {
                // Without a check for each.
                let step = view.across.cast_unsigned();
                let row = &view.data[place..][..(line.len() - 1) * step + 1];
                if step == 1 {
                    for (sum, sample) in line.iter_mut().zip(row) {
                        *sum += u16::from(*sample) * weight;
                    }
                } else {
                    for (sum, sample) in line.iter_mut().zip(row.iter().step_by(2)) {
                        *sum += u16::from(*sample) * weight;
                    }
                }
                continue;
            }
            for sum in line.iter_mut() {
                *sum += u16::from(view.data[place]) * weight;
                place = place.wrapping_add_signed(view.across);
            }
        }
    }
}

/// The pixels of the source that make each of the output, in one direction: the
/// two next to it if the picture grows, and all that it covers if it shrinks.
struct Axis {
    /// The length of the source.
    from: usize,
    reach: usize,
    starts: Vec<usize>,
    /// `reach` for each start.
    weights: Vec<u32>,
}

impl Axis {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        reason = "small and positive numbers"
    )]
    fn new(from: usize, to: usize) -> Self {
        let ratio = from as f64 / to as f64;
        let reach = if from > to {
            ratio.ceil() as usize + 1
        } else {
            2
        };
        // Each pixel covers as much of the source as a pixel of the larger side.
        let width = ratio.max(1.);
        let mut starts = Vec::with_capacity(to);
        let mut weights = Vec::with_capacity(to * reach);
        for index in 0..to {
            let middle = (index as f64 + 0.5) * ratio;
            let begin = (middle - width / 2.).clamp(0., from as f64 - width);
            let start = begin as usize;
            let mut spent = 0;
            for pixel in start..start + reach {
                let covered = ((pixel + 1) as f64 - begin).clamp(0., width) / width;
                let until = (covered * f64::from(ONE)).round() as u32;
                weights.push(until - spent);
                spent = until;
            }
            starts.push(start);
        }
        Self {
            from,
            reach,
            starts,
            weights,
        }
    }

    /// Makes a row of the output from a `line` of [`Scale::mix_rows`].
    fn mix<'a>(&self, line: &[u16], row: impl Iterator<Item = &'a mut u8>) {
        let weights = self.weights.chunks_exact(self.reach);
        for ((to, start), weights) in row.zip(&self.starts).zip(weights) {
            let mut sum = ONE * ONE / 2;
            for (sample, weight) in line[*start..].iter().zip(weights) {
                sum += u32::from(*sample) * weight;
            }
            *to = (sum / (ONE * ONE)) as u8;
        }
    }

    fn at(&self, index: usize) -> impl Iterator<Item = (usize, u32)> + '_ {
        let weights = &self.weights[index * self.reach..][..self.reach];
        (self.starts[index]..)
            .zip(weights.iter().copied())
            .filter(|(_, weight)| *weight > 0)
    }
}

/// Where a coordinate of the stored picture is: it grows by `x` and `y` with
/// those of the picture as it is seen.
#[derive(Clone, Copy)]
struct Way {
    start: isize,
    x: isize,
    y: isize,
}

impl Way {
    const fn new(start: u32, x: isize, y: isize) -> Self {
        Self {
            start: start as isize,
            x,
            y,
        }
    }

    /// For every other pixel that is seen, in a plane with half as many or with
    /// all.
    const fn of_colors(self, is_half: bool) -> Self {
        let shift = is_half as isize;
        Self {
            start: self.start >> shift,
            x: (self.x * 2) >> shift,
            y: (self.y * 2) >> shift,
        }
    }
}

struct Source<'a> {
    pixels: &'a FramePixels,
    column: Way,
    row: Way,
}

impl<'a> Source<'a> {
    fn new(frame: &VideoFrame, pixels: &'a FramePixels) -> Self {
        let (left, top, stored) = frame.crop();
        let right = (left + stored.width).saturating_sub(1);
        let bottom = (top + stored.height).saturating_sub(1);
        let (column, row) = match frame.rotation() {
            Rotation::None => (Way::new(left, 1, 0), Way::new(top, 0, 1)),
            Rotation::Quarter => (Way::new(left, 0, 1), Way::new(bottom, -1, 0)),
            Rotation::Half => (Way::new(right, -1, 0), Way::new(bottom, 0, -1)),
            Rotation::ThreeQuarters => (Way::new(right, 0, -1), Way::new(top, 1, 0)),
        };
        Self {
            pixels,
            column,
            row,
        }
    }

    /// Every `step`th byte of a plane, from `offset` on.
    fn view(&self, plane: usize, step: isize, offset: isize, column: Way, row: Way) -> View<'a> {
        let (data, stride) = self
            .pixels
            .plane(plane)
            .map_or((&[][..], 0), |plane| (plane.data, plane.stride as isize));
        View {
            data,
            start: column.start * step + row.start * stride + offset,
            across: column.x * step + row.x * stride,
            down: column.y * step + row.y * stride,
        }
    }

    /// Brightness, and blue and red for each square of four pixels; or red,
    /// green and blue for each.
    fn views(&self) -> [View<'a>; 3] {
        let all = |plane, step, offset| self.view(plane, step, offset, self.column, self.row);
        let layout = match self.pixels.layout() {
            PixelLayout::Rgb(RgbLayout::Bgra) => return [2, 1, 0].map(|part| all(0, 4, part)),
            PixelLayout::Rgb(_) => return [0, 1, 2].map(|part| all(0, 4, part)),
            PixelLayout::Yuv(layout) => layout,
        };
        // Whether there are half as many colors in a row, and in a column.
        let halves = match layout {
            YuvLayout::I444 => (false, false),
            YuvLayout::I422 | YuvLayout::Yuy2 | YuvLayout::Uyvy => (true, false),
            _ => (true, true),
        };
        let (column, row) = (
            self.column.of_colors(halves.0),
            self.row.of_colors(halves.1),
        );
        let color = |plane, step, offset| self.view(plane, step, offset, column, row);
        match layout {
            YuvLayout::Nv12 => [all(0, 1, 0), color(1, 2, 0), color(1, 2, 1)],
            YuvLayout::Nv21 => [all(0, 1, 0), color(1, 2, 1), color(1, 2, 0)],
            // The high bytes of little-endian samples.
            YuvLayout::P010 => [all(0, 2, 1), color(1, 4, 1), color(1, 4, 3)],
            YuvLayout::Yuy2 => [all(0, 2, 0), color(0, 4, 1), color(0, 4, 3)],
            YuvLayout::Uyvy => [all(0, 2, 1), color(0, 4, 0), color(0, 4, 2)],
            // I420, I422 and I444.
            _ => [all(0, 1, 0), color(1, 1, 0), color(2, 1, 0)],
        }
    }
}

/// Turns pixels into YUV of other colors, in fixed point with 16 bits behind the
/// point.
struct Matrix([[i32; 4]; 3]);

impl Matrix {
    /// `from` is `None` for RGB.
    #[expect(clippy::cast_possible_truncation, reason = "all are small")]
    fn new(from: Option<YuvColor>, to: YuvColor) -> Self {
        /// The shares of red and blue in the brightness.
        fn shares(color: YuvColor) -> [f64; 2] {
            match color.matrix {
                YuvMatrix::Bt601 => [0.299, 0.114],
                YuvMatrix::Bt709 => [0.2126, 0.0722],
                YuvMatrix::Bt2020 => [0.2627, 0.0593],
            }
        }
        /// Black, and how far brightness and colors go.
        fn range(color: YuvColor) -> [f64; 3] {
            match color.range {
                YuvRange::Limited => [16., 219., 224.],
                YuvRange::Full => [0., 255., 255.],
            }
        }
        // Rows of what each part of the source adds to red, green and blue, and
        // a constant, all from 0 to 1.
        let rgb = from.map_or_else(
            || [0, 1, 2].map(|row| [0, 1, 2, 3].map(|column| f64::from(row == column) / 255.)),
            |color| {
                let [red, blue] = shares(color);
                let green = 1. - red - blue;
                let [black, luma, chroma] = range(color);
                let row = |from_blue: f64, from_red: f64| {
                    let constant = -black / luma - (from_blue + from_red) * 128. / chroma;
                    [1. / luma, from_blue / chroma, from_red / chroma, constant]
                };
                [
                    row(0., 2. * (1. - red)),
                    row(
                        -2. * blue * (1. - blue) / green,
                        -2. * red * (1. - red) / green,
                    ),
                    row(2. * (1. - blue), 0.),
                ]
            },
        );
        let [red, blue] = shares(to);
        let green = 1. - red - blue;
        let [black, luma, chroma] = range(to);
        let (for_blue, for_red) = (0.5 / (1. - blue), 0.5 / (1. - red));
        let yuv = [
            ([red, green, blue], luma, black),
            ([-red * for_blue, -green * for_blue, 0.5], chroma, 128.),
            ([0.5, -green * for_red, -blue * for_red], chroma, 128.),
        ];
        Self(yuv.map(|(weights, reach, zero)| {
            [0, 1, 2, 3].map(|column| {
                let sum: f64 = weights
                    .iter()
                    .zip(&rgb)
                    .map(|(weight, row)| weight * row[column])
                    .sum();
                let constant = if column == 3 { zero + 0.5 } else { 0. };
                ((sum * reach + constant) * 65_536.).round() as i32
            })
        }))
    }

    #[inline]
    const fn part(&self, index: usize, [first, second, third]: [i32; 3]) -> u8 {
        let row = &self.0[index];
        let sum = (first * row[0] + second * row[1] + third * row[2] + row[3]) >> 16;
        if sum < 0 {
            0
        } else if sum > 255 {
            255
        } else {
            sum as u8
        }
    }
}
