//! What an app reads of a frame, whatever way its pixels lie.

use incular_platform::PhysicalSize;
use incular_video::{
    FramePixels, FramePlanes, InvalidFrame, PixelPlane, RgbLayout, Rotation, VideoFrame, YuvColor,
    YuvLayout, YuvMatrix, YuvRange,
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering::Relaxed},
    },
    time::Duration,
};

const FULL_601: YuvColor = YuvColor {
    matrix: YuvMatrix::Bt601,
    range: YuvRange::Full,
};

fn size(width: u32, height: u32) -> PhysicalSize {
    PhysicalSize::new(width, height)
}

fn read(frame: &VideoFrame) -> FramePixels {
    pollster::block_on(frame.read()).unwrap()
}

/// A picture of 3 by 2 whose pixels are told apart by their red.
fn numbered() -> VideoFrame {
    let pixels: Vec<u8> = (1..=6).flat_map(|red| [red, 0, 0, 0]).collect();
    VideoFrame::from_rgb(RgbLayout::Rgba, size(3, 2), pixels).unwrap()
}

fn reds(frame: &VideoFrame) -> Vec<u8> {
    let pixels = read(frame).to_rgba();
    pixels.as_chunks::<4>().0.iter().map(|p| p[0]).collect()
}

#[test]
fn copies_are_upright_and_cropped() {
    let frame = numbered();
    assert_eq!(reds(&frame), [1, 2, 3, 4, 5, 6]);
    for (rotation, seen, expected) in [
        (Rotation::Quarter, size(2, 3), [4, 1, 5, 2, 6, 3]),
        (Rotation::Half, size(3, 2), [6, 5, 4, 3, 2, 1]),
        (Rotation::ThreeQuarters, size(2, 3), [3, 6, 2, 5, 1, 4]),
    ] {
        let turned = frame.clone().with_rotation(rotation);
        assert_eq!(turned.size(), seen);
        assert_eq!(turned.stored_size(), size(3, 2));
        assert_eq!(read(&turned).size(), seen);
        assert_eq!(reds(&turned), expected, "{rotation:?}");
    }

    let right = frame.clone().with_crop(1, 0, size(2, 2)).unwrap();
    assert_eq!(reds(&right), [2, 3, 5, 6]);
    let turned = right.with_rotation(Rotation::Quarter);
    assert_eq!(reds(&turned), [5, 2, 6, 3]);
    let pixels = read(&turned);
    assert_eq!(pixels.stored_size(), size(3, 2));
    assert_eq!(pixels.plane(0).unwrap().data.len(), 24, "all of it");
    assert!(pixels.plane(1).is_none());

    for (x, y, area) in [
        (0, 0, size(0, 1)),
        (2, 0, size(2, 1)),
        (0, 1, size(1, 2)),
        (u32::MAX, 0, size(2, 1)),
    ] {
        assert_eq!(
            frame.clone().with_crop(x, y, area).err(),
            Some(InvalidFrame)
        );
    }
}

#[test]
fn rotations_come_from_angles() {
    for (degrees, rotation) in [
        (0, Rotation::None),
        (90, Rotation::Quarter),
        (-90, Rotation::ThreeQuarters),
        (540, Rotation::Half),
        (359, Rotation::None),
        (i32::MIN, Rotation::ThreeQuarters),
    ] {
        assert_eq!(Rotation::from_degrees(degrees), rotation, "{degrees}");
    }
    assert_eq!(Rotation::ThreeQuarters.degrees(), 270);
}

#[test]
fn every_yuv_layout_reads_the_same_picture() {
    // Two pairs of pixels: a red one and a blue one, over two rows.
    let (dark, light) = (76, 29);
    let (red, blue) = ([85, 255], [255, 107]);
    let luma = [dark, dark, light, light];
    let deep = |samples: &[u8]| samples.iter().flat_map(|&s| [0, s]).collect::<Vec<_>>();
    let pairs = [red[0], red[1], blue[0], blue[1]];
    let frames = [
        (YuvLayout::Nv12, [&luma[..], &luma, &pairs].concat()),
        (
            YuvLayout::Nv21,
            [&luma[..], &luma, &[red[1], red[0], blue[1], blue[0]]].concat(),
        ),
        (
            YuvLayout::P010,
            [deep(&luma), deep(&luma), deep(&pairs)].concat(),
        ),
        (
            YuvLayout::I420,
            [&luma[..], &luma, &[red[0], blue[0], red[1], blue[1]]].concat(),
        ),
        (
            YuvLayout::Yuy2,
            [dark, red[0], dark, red[1], light, blue[0], light, blue[1]].repeat(2),
        ),
        (
            YuvLayout::Uyvy,
            [red[0], dark, red[1], dark, blue[0], light, blue[1], light].repeat(2),
        ),
    ];
    for (layout, samples) in frames {
        let short = samples[1..].to_vec();
        assert!(VideoFrame::from_yuv(layout, size(4, 2), short).is_err());
        let frame = VideoFrame::from_yuv(layout, size(4, 2), samples)
            .unwrap()
            .with_color(FULL_601);
        let pixels = read(&frame);
        assert_eq!(pixels.color(), FULL_601);
        let rgba = pixels.to_rgba();
        let (rows, rest) = rgba.as_chunks::<4>().0.split_at(4);
        assert_eq!(rows, rest, "{layout:?}");
        for (pixel, expected) in rows.iter().zip([
            [254, 0, 0, 255],
            [254, 0, 0, 255],
            [0, 0, 254, 255],
            [0, 0, 254, 255],
        ]) {
            let is_close = pixel.iter().zip(expected).all(|(&a, b)| a.abs_diff(b) <= 1);
            assert!(is_close, "{layout:?}: {pixel:?} is not {expected:?}");
        }
        assert_eq!(pixels.to_luma(), luma.repeat(2), "{layout:?}");
    }
}

#[test]
fn limited_range_fills_the_whole_range_of_rgb() {
    let frame = VideoFrame::from_yuv(YuvLayout::I444, size(2, 1), [16, 235, 128, 128, 128, 128]);
    let pixels = read(&frame.unwrap());
    assert_eq!(pixels.color(), YuvColor::default());
    assert_eq!(pixels.to_rgba(), [0, 0, 0, 255, 255, 255, 255, 255]);
    assert_eq!(pixels.to_image().decoded().width(), 2);
}

/// Rows with padding, and a count of the buffers that came back.
struct Lent {
    memory: Vec<u8>,
    returned: Arc<AtomicU32>,
}

impl FramePlanes for Lent {
    fn plane(&self, _index: usize) -> PixelPlane<'_> {
        PixelPlane {
            data: &self.memory,
            stride: 6,
        }
    }
}

impl Drop for Lent {
    fn drop(&mut self) {
        self.returned.fetch_add(1, Relaxed);
    }
}

#[test]
fn a_buffer_goes_back_with_the_last_reader() {
    let returned = Arc::new(AtomicU32::new(0));
    let lent = |length| Lent {
        memory: (0..length).collect(),
        returned: returned.clone(),
    };
    // The last row needs no padding, but all of its pixels.
    assert!(VideoFrame::from_planes(RgbLayout::Bgra, size(1, 2), lent(9)).is_err());
    assert_eq!(returned.swap(0, Relaxed), 1);

    let frame = VideoFrame::from_planes(RgbLayout::Bgra, size(1, 2), lent(10))
        .unwrap()
        .with_timestamp(Duration::from_millis(40));
    let copy = frame.clone();
    assert_eq!(copy.timestamp(), Duration::from_millis(40));
    drop(frame);
    let pixels = read(&copy);
    drop(copy);
    assert_eq!(pixels.to_rgba(), [2, 1, 0, 255, 8, 7, 6, 255]);
    assert_eq!(returned.load(Relaxed), 0);
    drop(pixels);
    assert_eq!(returned.load(Relaxed), 1);
}
