//! Contrast histogram ordering, clipping and image validation.

use incular_core::{Color, Offset, Rect, Size};
use incular_semantics::{ContrastImage, InvalidContrastImage};

#[test]
fn mode_ties_use_column_order_and_raster_dimensions_are_checked() {
    assert_eq!(
        ContrastImage::from_rgba8(2, 2, &[0; 15]).err(),
        Some(InvalidContrastImage)
    );
    let bytes = [
        240, 240, 240, 255, 30, 30, 30, 255, 10, 10, 10, 255, 245, 245, 245, 255,
    ];
    let raster = ContrastImage::from_rgba8(2, 2, &bytes).unwrap();
    let out = raster
        .sample(Rect::from_origin_size(Offset::ZERO, Size::new(2., 2.)))
        .unwrap();
    assert_eq!(out.distinct_colors, 4);
    assert_eq!(out.dark, Color::rgba(10, 10, 10, 255));
    assert_eq!(out.light, Color::rgba(240, 240, 240, 255));
    assert!(out.ratio > 16.);
}

#[test]
fn pixel_bounds_include_fractional_edges_without_reading_outside_the_image() {
    let colors = [
        255, 255, 255, 255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255, 255,
    ];
    let raster = ContrastImage::from_rgba8(2, 2, &colors).unwrap();
    let screen =
        |x, y, width, height| Rect::from_origin_size(Offset::new(x, y), Size::new(width, height));
    let visible = raster.sample(screen(-1.2, 0.4, 2.3, 0.7)).unwrap();
    assert_eq!(visible.distinct_colors, 2);
    assert_eq!(visible.light, Color::WHITE);
    assert_eq!(visible.dark, Color::BLACK);
    assert_eq!(visible.ratio, 21.);
    let uniform = raster.sample(screen(0.0, 0.0, 0.9, 0.9)).unwrap();
    assert_eq!((uniform.distinct_colors, uniform.ratio), (1, 1.));
    assert_eq!(raster.sample(screen(2.5, 0., 2., 2.)), None);
    assert_eq!(raster.sample(screen(0., 0., 0., 4.)), None);
    assert_eq!(
        ContrastImage::from_rgba8(u32::MAX, u32::MAX, &[]).err(),
        Some(InvalidContrastImage)
    );
}
