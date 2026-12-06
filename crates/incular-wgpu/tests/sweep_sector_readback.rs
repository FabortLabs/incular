//! A sweep-gradient sector paints the same pinned axis samples through the
//! rectangle, rounded-rectangle and path pipelines, clamped and decal-tiled.
#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use std::{
    f32::consts::{FRAC_PI_2, FRAC_PI_4},
    sync::Arc,
};

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{
    Brush, Canvas, FillRule, GradientStops, LayerTree, Paint, Path, RRect, SweepGradient,
    TileMode,
};
use incular_wgpu::WgpuRenderer;

const SIDE: f32 = 64.;
const RED: [u8; 4] = [255, 0, 0, 255];
const MIDDLE: [u8; 4] = [131, 0, 123, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];
const CLEAR: [u8; 4] = [0; 4];
/// Right, bottom, left and top of the center, at angles 0, π/2, π and 3π/2.
const POINTS: [(u32, u32); 4] = [(52, 32), (32, 52), (12, 32), (32, 12)];

#[derive(Clone, Copy, Debug)]
enum Shape {
    Rectangle,
    Rounded,
    Path,
}

fn samples(renderer: &mut WgpuRenderer, shape: Shape, brush: &Brush) -> [[u8; 4]; 4] {
    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(SIDE, SIDE));
    let paint = Paint::new().brush(brush.clone());
    let mut canvas = Canvas::default();
    match shape {
        Shape::Rectangle => canvas.draw_rect(bounds, &paint),
        Shape::Rounded => canvas.draw_rrect(RRect::uniform(bounds, 8.), &paint),
        Shape::Path => {
            // A diamond around the square keeps every sample inside a
            // general path rather than a rectangle.
            let mut path = Path::builder();
            path.move_to(Offset::new(32., -40.))
                .line_to(Offset::new(104., 32.))
                .line_to(Offset::new(32., 104.))
                .line_to(Offset::new(-40., 32.))
                .close();
            canvas.draw_path(Arc::new(path.build()), &paint, FillRule::NonZero);
        }
    }
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let picture = tree.create_picture(canvas.finish(), bounds);
    tree.set_children(root, vec![picture]);
    tree.set_root(root);
    let scene = tree
        .record_offset_layer_for_image(root, bounds, 1.)
        .unwrap();
    let frame = renderer.capture_layer_image(&scene).unwrap();
    POINTS.map(|(x, y)| {
        let offset = ((y * frame.width + x) * 4) as usize;
        <[u8; 4]>::try_from(&frame.rgba8[offset..offset + 4]).unwrap()
    })
}

#[test]
fn sweep_sector_readback_matches_pinned_axis_samples() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No WGPU renderer for sweep sector readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let rect = Rect::from_origin_size(Offset::ZERO, Size::new(SIDE, SIDE));
    let mut sector = SweepGradient::new(
        Offset::new(32., 32.),
        FRAC_PI_4,
        GradientStops::even(&[Color::rgba(255, 0, 0, 255), Color::rgba(0, 0, 255, 255)]),
    )
    .with_end_angle(3. * FRAC_PI_4);
    let clamp = Brush::SweepGradient(sector.clone());
    sector.tile_mode = TileMode::Decal;
    let decal = Brush::SweepGradient(sector);
    let rotated = decal.rotated(FRAC_PI_2, rect);
    for shape in [Shape::Rectangle, Shape::Rounded, Shape::Path] {
        for (brush, expected) in [
            (&clamp, [RED, MIDDLE, BLUE, BLUE]),
            (&decal, [CLEAR, MIDDLE, CLEAR, CLEAR]),
            (&rotated, [CLEAR, CLEAR, MIDDLE, CLEAR]),
        ] {
            let found = samples(&mut renderer, shape, brush);
            assert!(
                found
                    .iter()
                    .flatten()
                    .zip(expected.iter().flatten())
                    .all(|(a, b)| a.abs_diff(*b) <= 2),
                "{shape:?}: {found:?} != {expected:?}"
            );
        }
    }
}
