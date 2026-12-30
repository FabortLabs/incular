use crate::picture::{encoded_color, encoded_size, write_nv12};
use incular_platform::PhysicalSize;
use incular_video::{
    FramePlanes, PixelLayout, PixelPlane, RgbLayout, Rotation, VideoFrame, YuvColor, YuvLayout,
    YuvMatrix, YuvRange,
};
use pollster::block_on;
use proptest::prelude::*;

const LAYOUTS: [PixelLayout; 10] = [
    PixelLayout::Rgb(RgbLayout::Rgba),
    PixelLayout::Rgb(RgbLayout::Bgra),
    PixelLayout::Yuv(YuvLayout::Nv12),
    PixelLayout::Yuv(YuvLayout::Nv21),
    PixelLayout::Yuv(YuvLayout::P010),
    PixelLayout::Yuv(YuvLayout::I420),
    PixelLayout::Yuv(YuvLayout::I422),
    PixelLayout::Yuv(YuvLayout::I444),
    PixelLayout::Yuv(YuvLayout::Yuy2),
    PixelLayout::Yuv(YuvLayout::Uyvy),
];

/// Planes as drivers have them: rows with padding, and none after the last.
struct Padded(Vec<(Vec<u8>, u32)>);

impl FramePlanes for Padded {
    fn plane(&self, index: usize) -> PixelPlane<'_> {
        let (data, stride) = &self.0[index];
        PixelPlane {
            data,
            stride: *stride,
        }
    }
}

/// The byte `column` of a row of plane `index`. Each side of the picture gets
/// its own color, which changes little from pixel to pixel, as half the color
/// is thrown away.
fn sample(layout: PixelLayout, index: usize, column: usize, row: usize) -> u8 {
    let bright = |x: usize| (60 + 3 * x + 2 * row) as u8;
    let blue = |x: usize, y: usize| (90 + 2 * x + y) as u8;
    let red = |x: usize, y: usize| (170 - x - 2 * y) as u8;
    let pair = column / 2;
    match (layout, index) {
        (PixelLayout::Rgb(_), _) => match column % 4 {
            0 => (40 + 3 * (column / 4) + row) as u8,
            1 => (90 + (column / 4) + 2 * row) as u8,
            2 => (200 - 2 * (column / 4) - row) as u8,
            // Must not matter.
            _ => 7,
        },
        (PixelLayout::Yuv(YuvLayout::P010), _) if column.is_multiple_of(2) => 0xc0,
        (PixelLayout::Yuv(YuvLayout::P010), 0) => bright(pair),
        (PixelLayout::Yuv(YuvLayout::P010), _) if pair.is_multiple_of(2) => blue(pair, 2 * row),
        (PixelLayout::Yuv(YuvLayout::P010), _) => red(pair - 1, 2 * row),
        (PixelLayout::Yuv(layout @ (YuvLayout::Yuy2 | YuvLayout::Uyvy)), _) => {
            let place = if layout == YuvLayout::Yuy2 {
                column
            } else {
                column ^ 1
            };
            match place % 4 {
                1 => blue(column / 4 * 2, row),
                3 => red(column / 4 * 2, row),
                _ => bright(pair),
            }
        }
        (_, 0) => bright(column),
        (PixelLayout::Yuv(YuvLayout::Nv12 | YuvLayout::Nv21), _) => {
            let is_blue = column.is_multiple_of(2) == (layout == YuvLayout::Nv12.into());
            if is_blue {
                blue(pair * 2, 2 * row)
            } else {
                red(pair * 2, 2 * row)
            }
        }
        (_, plane) => {
            let x = if layout == YuvLayout::I444.into() {
                column
            } else {
                2 * column
            };
            let y = if layout == YuvLayout::I420.into() {
                2 * row
            } else {
                row
            };
            if plane == 1 { blue(x, y) } else { red(x, y) }
        }
    }
}

fn picture(layout: PixelLayout, size: PhysicalSize, padding: usize) -> VideoFrame {
    let planes = (0..layout.plane_count()).map(|index| {
        let (width, rows) = layout.plane_shape(size, index);
        let stride = width + padding;
        let mut data = vec![0; stride * (rows - 1) + width];
        for row in 0..rows {
            for column in 0..width {
                data[row * stride + column] = sample(layout, index, column, row);
            }
        }
        (data, stride as u32)
    });
    let planes = Padded(planes.collect());
    VideoFrame::from_planes(layout, size, planes).unwrap()
}

/// What an encoder would get, as a frame, from memory with `padding` after each
/// row that must stay as it is.
fn encoded(frame: &VideoFrame, padding: usize) -> VideoFrame {
    let size = encoded_size(frame).unwrap();
    let (width, height) = (size.width as usize, size.height as usize);
    let stride = width + padding;
    let (mut luma, mut chroma) = (vec![1; stride * height], vec![1; stride * height / 2]);
    let pixels = block_on(frame.read()).unwrap();
    write_nv12(frame, &pixels, &mut luma, &mut chroma, stride);
    let mut samples = Vec::new();
    for row in luma.chunks(stride).chain(chroma.chunks(stride)) {
        samples.extend_from_slice(&row[..width]);
        assert!(row[width..].iter().all(|byte| *byte == 1));
    }
    let encoded = VideoFrame::from_yuv(YuvLayout::Nv12, size, samples).unwrap();
    encoded.with_color(encoded_color(&pixels))
}

/// The largest difference of a channel between two pictures, of which the
/// second may lack the last row and column.
fn difference(whole: &VideoFrame, part: &VideoFrame) -> u8 {
    let rgba = |frame: &VideoFrame| block_on(frame.read()).unwrap().to_rgba();
    let row = |frame: &VideoFrame| frame.size().width as usize * 4;
    let (width, shorter) = (row(whole), row(part));
    let (whole, part) = (rgba(whole), rgba(part));
    let rows = whole.chunks(width).zip(part.chunks(shorter));
    let bytes = rows.flat_map(|(whole, part)| whole.iter().zip(part));
    bytes
        .map(|(one, other)| one.abs_diff(*other))
        .max()
        .unwrap()
}

#[test]
fn plain_colors_keep_their_value() {
    let color = |pixel: [u8; 4]| {
        let size = PhysicalSize::new(2, 2);
        let frame = VideoFrame::from_rgb(RgbLayout::Rgba, size, pixel.repeat(4)).unwrap();
        let encoded = block_on(encoded(&frame, 0).read()).unwrap();
        [0, 1].map(|plane| encoded.plane(plane).unwrap().data[..2].to_vec())
    };
    // The numbers that BT.709 lists for its color bars.
    assert_eq!(color([0, 0, 0, 0]), [[16, 16], [128, 128]]);
    assert_eq!(color([255, 255, 255, 0]), [[235, 235], [128, 128]]);
    assert_eq!(color([255, 0, 0, 0]), [[63, 63], [102, 240]]);
    assert_eq!(color([0, 255, 0, 0]), [[173, 173], [42, 26]]);
    assert_eq!(color([0, 0, 255, 0]), [[32, 32], [240, 118]]);
}

#[test]
fn yuv_colors_are_not_converted() {
    let color = YuvColor {
        matrix: YuvMatrix::Bt601,
        range: YuvRange::Full,
    };
    for layout in LAYOUTS {
        let frame = picture(layout, PhysicalSize::new(4, 4), 0).with_color(color);
        let kept = encoded_color(&block_on(frame.read()).unwrap());
        match layout {
            PixelLayout::Yuv(_) => assert_eq!(kept, color),
            PixelLayout::Rgb(_) => assert_eq!(kept, YuvColor::default()),
        }
    }
}

#[test]
fn the_last_odd_row_and_column_go() {
    let sizes = [
        (1, 5, None),
        (5, 1, None),
        (2, 2, Some((2, 2))),
        (7, 5, Some((6, 4))),
    ];
    for (width, height, even) in sizes {
        let frame = picture(LAYOUTS[0], PhysicalSize::new(width, height), 0);
        let even = even.map(|(width, height)| PhysicalSize::new(width, height));
        assert_eq!(encoded_size(&frame), even);
        let turned = frame.with_rotation(Rotation::Quarter);
        let turned_size = even.map(|size| PhysicalSize::new(size.height, size.width));
        assert_eq!(encoded_size(&turned), turned_size);
    }
    // Nothing to write is no reason to panic.
    let line = picture(LAYOUTS[2], PhysicalSize::new(1, 5), 0);
    write_nv12(&line, &block_on(line.read()).unwrap(), &mut [], &mut [], 0);
}

proptest! {
    #[test]
    fn a_picture_looks_the_same_however_it_is_stored(
        layout in prop::sample::select(LAYOUTS.to_vec()),
        degrees in prop::sample::select(vec![0, 90, 180, 270]),
        (width, height) in (4_u32..24, 4_u32..24),
        (left, right, top, bottom) in (0_u32..2, 0_u32..2, 0_u32..2, 0_u32..2),
        (padding, encoded_padding) in (0_usize..5, 0_usize..5),
    ) {
        let part = PhysicalSize::new(width - left - right, height - top - bottom);
        let frame = picture(layout, PhysicalSize::new(width, height), padding);
        let frame = frame.with_crop(left, top, part).unwrap();
        let frame = frame.with_rotation(Rotation::from_degrees(degrees));
        // A color may come from the pixels next to it, up to two away.
        let difference = difference(&frame, &encoded(&frame, encoded_padding));
        prop_assert!(difference <= 16, "{difference}");
    }
}
