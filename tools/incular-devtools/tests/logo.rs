use incular_devtools_ui::logo::{covered, rasterize, tile};

fn alpha(pixels: &[u8], size: u32, x: u32, y: u32) -> u8 {
    pixels[((y * size + x) * 4 + 3) as usize]
}

#[test]
fn raster_is_non_empty_and_uses_the_requested_colour() {
    let pixels = rasterize(64, [128, 0, 255]);
    assert_eq!(pixels.len(), 64 * 64 * 4);
    let opaque = pixels.chunks(4).filter(|px| px[3] == 255).count();
    // Two squares minus stripes and gaps still cover well over a third of the box.
    assert!(opaque > 64 * 64 / 3, "only {opaque} opaque pixels");
    assert!(
        pixels.chunks(4).any(|px| px[3] == 0),
        "corners must be clear"
    );
    assert!(pixels.chunks(4).all(|px| px[..3] == [128, 0, 255]));
}

#[test]
fn mark_bounds_are_symmetric_in_the_frame() {
    let size = 96;
    let pixels = rasterize(size, [0, 0, 0]);
    let (mut left, mut right, mut top, mut bottom) = (size, 0, size, 0);
    for y in 0..size {
        for x in 0..size {
            if alpha(&pixels, size, x, y) > 0 {
                left = left.min(x);
                right = right.max(x);
                top = top.min(y);
                bottom = bottom.max(y);
            }
        }
    }
    let (margin_left, margin_right) = (left, size - 1 - right);
    let (margin_top, margin_bottom) = (top, size - 1 - bottom);
    assert!(
        margin_left.abs_diff(margin_right) <= 1,
        "{margin_left} vs {margin_right}"
    );
    assert!(
        margin_top.abs_diff(margin_bottom) <= 1,
        "{margin_top} vs {margin_bottom}"
    );
    assert!(
        margin_left.abs_diff(margin_top) <= 2,
        "{margin_left} vs {margin_top}"
    );
}

#[test]
fn geometry_has_the_gap_and_the_stripes() {
    // Each square, away from any cut.
    assert!(covered(6., 6.));
    assert!(covered(14., 27.));
    // The gap between the squares, beside and above the front one.
    assert!(!covered(10., 18.));
    assert!(!covered(18., 10.));
    // Outside both squares, and their rounded corners.
    assert!(!covered(27., 5.));
    assert!(!covered(2.5, 2.5));
    assert!(!covered(29.5, 29.5));
    // On each stripe, and just beside it.
    for (x, y) in [(18., 23.), (20.5, 20.), (23., 17.)] {
        assert!(!covered(x, y), "a stripe goes through {x}, {y}");
        assert!(covered(x, y + 2.));
        assert!(covered(x, y - 2.));
    }
}

#[test]
fn the_window_icon_can_be_seen_on_any_color() {
    let pixels = tile(64);
    assert_eq!(alpha(&pixels, 64, 0, 0), 0, "corners must be clear");
    let has = |color: [u8; 4]| pixels.chunks(4).any(|pixel| pixel == color);
    assert!(has([24, 24, 27, 255]), "no dark tile");
    assert!(has([250, 250, 250, 255]), "no light mark");
}
