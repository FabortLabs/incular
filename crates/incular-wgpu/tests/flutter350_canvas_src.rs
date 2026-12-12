#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{BlendMode, Canvas, ColorFilter, FillRule, LayerTree, Paint, Path};
use incular_wgpu::{CapturedFrame, WgpuRenderer};
use std::sync::Arc;

fn read(renderer: &mut WgpuRenderer, color: Color, filter: Option<ColorFilter>) -> CapturedFrame {
    let mut canvas = Canvas::default();
    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(32., 32.));
    canvas.rect(bounds, Color::rgba(48, 96, 144, 128));
    let mut path = Path::builder();
    path.move_to(Offset::new(8., 8.))
        .line_to(Offset::new(24., 8.))
        .line_to(Offset::new(8., 24.))
        .close();
    canvas.draw_path(
        Arc::new(path.build()),
        &Paint::new()
            .brush(color)
            .color_filter(filter)
            .blend_mode(BlendMode::Src),
        FillRule::NonZero,
    );
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let picture = tree.create_picture(canvas.finish(), bounds);
    tree.set_children(root, vec![picture]);
    tree.set_root(root);
    let image = tree
        .record_offset_layer_for_image(root, bounds, 1.)
        .unwrap();
    renderer.capture_layer_image(&image).unwrap()
}
fn sample(frame: &CapturedFrame, x: u32, y: u32) -> [u8; 4] {
    let index = ((y * frame.width + x) * 4) as usize;
    let alpha = frame.rgba8[index + 3];
    let premultiply = |offset: usize| {
        ((u32::from(frame.rgba8[index + offset]) * u32::from(alpha) + 127) / 255) as u8
    };
    [premultiply(0), premultiply(1), premultiply(2), alpha]
}

#[test]
fn transparent_src_erases_covered_pixels_without_clearing_the_bounding_box() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No WGPU renderer for Canvas Src readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let zero = ColorFilter::matrix([
        1., 0., 0., 0., 0., 0., 1., 0., 0., 0., 0., 0., 1., 0., 0., 0., 0., 0., 0., 0.,
    ]);
    for (color, filter, interior, edge) in [
        (Color::rgba(255, 0, 0, 0), None, [0; 4], [12, 24, 36, 64]),
        (
            Color::rgba(240, 32, 128, 96),
            None,
            [90, 12, 48, 96],
            [57, 30, 60, 112],
        ),
        (
            Color::rgba(255, 0, 0, 255),
            Some(zero),
            [0; 4],
            [12, 24, 36, 64],
        ),
    ] {
        let frame = read(&mut renderer, color, filter);
        assert_eq!(sample(&frame, 11, 11), interior);
        assert_eq!(sample(&frame, 22, 22), [24, 48, 72, 128]);
        assert_eq!(sample(&frame, 2, 2), [24, 48, 72, 128]);
        let actual = sample(&frame, 15, 16);
        assert!(
            actual
                .into_iter()
                .zip(edge)
                .all(|(a, b)| a.abs_diff(b) <= 1),
            "{actual:?} vs {edge:?}"
        );
    }
}
