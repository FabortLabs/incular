//! The Incular brand mark, drawn natively at any size.
//!
//! The mark (`docs/public/incular.svg`) is two overlapping rounded squares in
//! a 32 x 32 view box, with a gap of 1.8 where the front one covers the other
//! and three 45 degree stripes cut out of the front one. It has no color of its
//! own: it is black on light surfaces and white on dark ones. [`covered`]
//! describes that shape analytically; [`mark`] and [`window_icon`] sample it.

use incular::prelude::*;

/// The mark fills the view box from 2 to 30, in both directions.
const VIEW_START: f32 = 2.;
const VIEW_SIZE: f32 = 28.;
const SIDE: f32 = 19.;
const RADIUS: f32 = 5.;
const BACK: f32 = 2.;
const FRONT: f32 = 11.;
/// Between the squares, and the width of a stripe.
const GAP: f32 = 1.8;
/// `y = x + c` intercepts of the three stripes.
const STRIPES: [f32; 3] = [5., -0.5, -6.];
/// The window icon's tile, and the mark on it.
const TILE: [u8; 3] = [24, 24, 27];
const ON_TILE: [u8; 3] = [250, 250, 250];

/// Whether the point is in the square from `start` to `start + side`, in both
/// directions, with rounded corners.
fn in_square(x: f32, y: f32, start: f32, side: f32, radius: f32) -> bool {
    let half = side / 2.;
    let center = start + half;
    let across = ((x - center).abs() - half + radius).max(0.);
    let down = ((y - center).abs() - half + radius).max(0.);
    (x - center).abs() <= half && (y - center).abs() <= half && across.hypot(down) <= radius
}

/// Whether the point `(x, y)`, in the SVG view box, is part of the mark.
pub fn covered(x: f32, y: f32) -> bool {
    if in_square(x, y, FRONT, SIDE, RADIUS) {
        let half = GAP / 2. * std::f32::consts::SQRT_2;
        return STRIPES.iter().all(|c| (y - x - c).abs() > half);
    }
    in_square(x, y, BACK, SIDE, RADIUS)
        && !in_square(x, y, FRONT - GAP, SIDE + GAP * 2., RADIUS + GAP)
}

/// Renders the mark as straight-alpha RGBA, `size` x `size` pixels, using
/// 4 x 4 supersampling. The mark fills the square.
pub fn rasterize(size: u32, color: [u8; 3]) -> Vec<u8> {
    const SAMPLES: u32 = 4;
    let scale = size as f32 / VIEW_SIZE;
    let mut pixels = Vec::with_capacity((size * size * 4) as usize);
    for row in 0..size {
        for column in 0..size {
            let mut hits = 0;
            for sy in 0..SAMPLES {
                for sx in 0..SAMPLES {
                    let px = column as f32 + (sx as f32 + 0.5) / SAMPLES as f32;
                    let py = row as f32 + (sy as f32 + 0.5) / SAMPLES as f32;
                    let x = px / scale + VIEW_START;
                    let y = py / scale + VIEW_START;
                    hits += u32::from(covered(x, y));
                }
            }
            pixels.extend_from_slice(&[
                color[0],
                color[1],
                color[2],
                (hits * 255 / (SAMPLES * SAMPLES)) as u8,
            ]);
        }
    }
    pixels
}

/// The mark as a native window icon, `size` x `size`: white on a dark tile,
/// because the bar that shows it can be light or dark.
pub fn window_icon(size: u32) -> Option<WindowIcon> {
    WindowIcon::from_rgba(tile(size), size, size).ok()
}

/// The pixels of [`window_icon`], as straight-alpha RGBA.
pub fn tile(size: u32) -> Vec<u8> {
    const SAMPLES: u32 = 4;
    /// How much of the tile the mark is wide, and the tile's corners.
    const MARK: f32 = 0.64;
    const CORNER: f32 = 0.22;
    let margin = (1. - MARK) / 2.;
    let mut pixels = Vec::with_capacity((size * size * 4) as usize);
    for row in 0..size {
        for column in 0..size {
            let (mut inside, mut marked) = (0, 0);
            for sample in 0..SAMPLES * SAMPLES {
                let at = |pixel: u32, step: u32| {
                    (pixel as f32 + (step as f32 + 0.5) / SAMPLES as f32) / size as f32
                };
                let (x, y) = (at(column, sample % SAMPLES), at(row, sample / SAMPLES));
                if in_square(x, y, 0., 1., CORNER) {
                    let view = |place: f32| (place - margin) / MARK * VIEW_SIZE + VIEW_START;
                    inside += 1;
                    marked += u32::from(covered(view(x), view(y)));
                }
            }
            for (tile, mark) in TILE.into_iter().zip(ON_TILE) {
                let sum = u32::from(tile) * (inside - marked) + u32::from(mark) * marked;
                pixels.push((sum / inside.max(1)) as u8);
            }
            pixels.push((inside * 255 / (SAMPLES * SAMPLES)) as u8);
        }
    }
    pixels
}

type CacheKey = (u32, [u8; 4]);

thread_local! {
    static CACHE: std::cell::RefCell<Vec<(CacheKey, ImageHandle)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// The mark rasterised at `pixels` x `pixels` in `color`, cached per size
/// and colour so rebuilding the header does not resample it.
fn image(pixels: u32, color: Color) -> Option<ImageHandle> {
    let key = (pixels, [color.red, color.green, color.blue, color.alpha]);
    CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        if let Some((_, image)) = cache.iter().find(|(existing, _)| *existing == key) {
            return Some(image.clone());
        }
        let image = ImageHandle::from_rgba8(
            pixels,
            pixels,
            rasterize(pixels, [color.red, color.green, color.blue]),
        )
        .ok()?;
        if cache.len() >= 8 {
            cache.remove(0);
        }
        cache.push((key, image.clone()));
        Some(image)
    })
}

/// The brand mark `size` logical pixels wide, painted in `color`.
///
/// It is sampled from [`covered`] at three times the logical size (enough
/// for 2x displays) and drawn as an image: the mark's cut-outs would
/// otherwise need nested even-odd clip paths.
pub fn mark(size: f32, color: Color) -> Widget {
    let pixels = (size * 3.).ceil().max(1.) as u32;
    let square = |side| incular::core::Rect::from_origin_size(Offset::ZERO, Size::new(side, side));
    let mut canvas = Canvas::default();
    if let Some(image) = image(pixels, color) {
        canvas.image(image, square(pixels as f32), square(size));
    }
    CustomPaint::new(Size::new(size, size), canvas.finish()).into()
}
