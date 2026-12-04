#![cfg(target_os = "linux")]

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{Canvas, FillRule, LayerTree, PathBuilder};
use incular_wgpu::WgpuRenderer;

#[test]
#[ignore = "known Flutter diagonal path coverage gap; requires Vulkan readback"]
fn diagonal_polygon_edge_coverage() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(_) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => return,
        Err(error) => panic!("Required WGPU renderer unavailable: {error}"),
    };
    let fractions = [
        0., 0.0625, 0.125, 0.1875, 0.25, 0.375, 0.5, 0.625, 0.75, 0.875, 0.9, 0.9375,
    ];
    let mut canvas = Canvas::default();
    for (i, fraction) in fractions.into_iter().enumerate() {
        let start = 14. * i as f32 + fraction;
        let mut polygon = PathBuilder::default();
        polygon
            .move_to(Offset::new(4., start + 10.))
            .line_to(Offset::new(12., start + 2.))
            .line_to(Offset::new(20., start + 10.))
            .close();
        canvas.fill_path(
            std::sync::Arc::new(polygon.build()),
            Color::WHITE,
            FillRule::NonZero,
        );
    }
    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(24., 14. * fractions.len() as f32));
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let picture = tree.create_picture(canvas.finish(), bounds);
    tree.set_root(root);
    tree.set_children(root, vec![picture]);
    let scene = tree
        .record_offset_layer_for_image(root, bounds, 1.)
        .unwrap();
    let image = renderer.capture_layer_image(&scene).unwrap();
    let expected = [
        [0, 128, 255, 255, 255, 255, 128, 0],
        [0, 128, 255, 255, 255, 255, 128, 0],
        [0, 72, 247, 255, 255, 247, 72, 0],
        [0, 72, 247, 255, 255, 247, 72, 0],
        [0, 72, 247, 255, 255, 247, 72, 0],
        [0, 32, 223, 255, 255, 223, 32, 0],
        [0, 32, 223, 255, 255, 223, 32, 0],
        [0, 8, 183, 255, 255, 183, 8, 0],
        [0, 8, 183, 255, 255, 183, 8, 0],
        [0, 0, 128, 255, 255, 128, 0, 0],
        [0, 0, 128, 255, 255, 128, 0, 0],
        [0, 0, 128, 255, 255, 128, 0, 0],
    ];
    let mut mismatches = Vec::new();
    for (i, fraction) in fractions.into_iter().enumerate() {
        let alpha =
            [6, 7, 8, 9, 14, 15, 16, 17].map(|x| image.rgba8[((14 * i + 6) * 24 + x) * 4 + 3]);
        if alpha != expected[i] {
            mismatches.push((fraction, alpha, expected[i]));
        }
    }
    assert!(
        mismatches.is_empty(),
        "fraction, observed, pinned: {mismatches:?}"
    );
}
