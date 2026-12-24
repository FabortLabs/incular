//! Physical positioning shared by mask selection and quad placement.
use incular_core::{Offset, Transform};

/// `value.floor()`, which every glyph takes several times. Baseline x86-64
/// has no rounding instruction and calls the C library for it.
#[inline]
pub(crate) fn floor(value: f32) -> f32 {
    let software = cfg!(all(target_arch = "x86_64", not(target_feature = "sse4.1")));
    // From 2^23 on every value is whole; the comparison also leaves NaN out.
    if software && value.abs() < 8_388_608. {
        let truncated = value as i32 as f32;
        if truncated > value {
            truncated - 1.
        } else {
            truncated
        }
    } else {
        value.floor()
    }
}

pub(crate) fn device_origin(origin: Offset, transform: Transform, scale: f32) -> Option<Offset> {
    if !transform.is_translation() {
        return None;
    }
    let translation = transform.translation_offset();
    let x = (origin.x + translation.x) * scale;
    let y = (origin.y + translation.y) * scale;
    // Skia positions horizontal, axis-aligned text with subpixel precision
    // along x only: floor(x + 1/8) at quarter-pixel resolution (carrying
    // negative half-way positions toward +infinity), and y rounded to a whole
    // pixel (SkScalerContext::computeAxisAlignmentForHText).
    Some(Offset::new(floor(x * 4. + 0.5) / 4., floor(y + 0.5)))
}

pub(crate) fn phase(origin: Option<Offset>) -> [u8; 2] {
    origin.map_or([0, 0], |p| {
        [
            ((p.x - floor(p.x)) * 4.) as u8,
            // `device_origin` rounded y to a whole pixel.
            0,
        ]
    })
}
