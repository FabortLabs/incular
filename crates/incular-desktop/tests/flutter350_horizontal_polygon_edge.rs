#![cfg(target_os = "linux")]

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{Canvas, FillRule, LayerTree, PathBuilder};
use incular_wgpu::WgpuRenderer;

#[test]
fn horizontal_polygon_edge_coverage() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(_) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => return,
        Err(error) => panic!("Required WGPU renderer unavailable: {error}"),
    };
    let fractions = [
        0., 0.0625, 0.125, 0.1875, 0.25, 0.375, 0.5, 0.625, 0.75, 0.8125, 0.875, 0.9, 0.9375,
        0.96875,
    ];
    let mut canvas = Canvas::default();
    for (i, fraction) in fractions.into_iter().enumerate() {
        let y = i as f32 * 12. + 2. + fraction;
        let mut polygon = PathBuilder::default();
        polygon
            .move_to(Offset::new(4., y))
            .line_to(Offset::new(24., y))
            .line_to(Offset::new(27., y + 5.))
            .line_to(Offset::new(1., y + 5.))
            .close();
        canvas.fill_path(
            std::sync::Arc::new(polygon.build()),
            Color::WHITE,
            FillRule::NonZero,
        );
        canvas.rect(
            Rect::from_origin_size(Offset::new(34., y), Size::new(20., 5.)),
            Color::WHITE,
        );
    }
    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(60., 12. * fractions.len() as f32));
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let picture = tree.create_picture(canvas.finish(), bounds);
    tree.set_root(root);
    tree.set_children(root, vec![picture]);
    // Pinned alpha rows at 1x and 2x, immediately above and below each edge.
    let pinned = [
        [
            ([0, 255, 255, 255, 0, 0], [0, 255, 255, 255, 0, 0]),
            ([0, 255, 255, 255, 0, 0], [0, 240, 255, 255, 16, 0]),
            ([0, 191, 255, 255, 64, 0], [0, 224, 255, 255, 32, 0]),
            ([0, 191, 255, 255, 64, 0], [0, 208, 255, 255, 48, 0]),
            ([0, 191, 255, 255, 64, 0], [0, 192, 255, 255, 64, 0]),
            ([0, 128, 255, 255, 128, 0], [0, 160, 255, 255, 96, 0]),
            ([0, 128, 255, 255, 128, 0], [0, 128, 255, 255, 128, 0]),
            ([0, 64, 255, 255, 191, 0], [0, 96, 255, 255, 160, 0]),
            ([0, 64, 255, 255, 191, 0], [0, 64, 255, 255, 192, 0]),
            ([0, 64, 255, 255, 191, 0], [0, 48, 255, 255, 208, 0]),
            ([0, 0, 255, 255, 255, 0], [0, 32, 255, 255, 224, 0]),
            ([0, 0, 255, 255, 255, 0], [0, 26, 255, 255, 230, 0]),
            ([0, 0, 255, 255, 255, 0], [0, 16, 255, 255, 240, 0]),
            ([0, 0, 255, 255, 255, 0], [0, 8, 255, 255, 248, 0]),
        ],
        [
            ([0, 255, 255, 255, 0, 0], [0, 255, 255, 255, 0, 0]),
            ([0, 191, 255, 255, 64, 0], [0, 224, 255, 255, 32, 0]),
            ([0, 191, 255, 255, 64, 0], [0, 192, 255, 255, 64, 0]),
            ([0, 128, 255, 255, 128, 0], [0, 160, 255, 255, 96, 0]),
            ([0, 128, 255, 255, 128, 0], [0, 128, 255, 255, 128, 0]),
            ([0, 64, 255, 255, 191, 0], [0, 64, 255, 255, 192, 0]),
            ([0, 0, 255, 255, 255, 0], [0, 0, 255, 255, 255, 0]),
            ([0, 0, 191, 255, 255, 64], [0, 0, 192, 255, 255, 64]),
            ([0, 0, 128, 255, 255, 128], [0, 0, 128, 255, 255, 128]),
            ([0, 0, 64, 255, 255, 191], [0, 0, 96, 255, 255, 160]),
            ([0, 0, 64, 255, 255, 191], [0, 0, 64, 255, 255, 192]),
            ([0, 0, 64, 255, 255, 191], [0, 0, 51, 255, 255, 205]),
            ([0, 0, 0, 255, 255, 255], [0, 0, 32, 255, 255, 224]),
            ([0, 0, 0, 255, 255, 255], [0, 0, 16, 255, 255, 240]),
        ],
    ];
    for ratio in [1_usize, 2] {
        let scene = tree
            .record_offset_layer_for_image(root, bounds, ratio as f64)
            .unwrap();
        let image = renderer.capture_layer_image(&scene).unwrap();
        assert_eq!(image.width as usize, 60 * ratio);
        assert_eq!(image.height as usize, 12 * fractions.len() * ratio);
        let sample = |i: usize, x| {
            [
                2 * ratio - 1,
                2 * ratio,
                2 * ratio + 1,
                7 * ratio - 1,
                7 * ratio,
                7 * ratio + 1,
            ]
            .map(|y| image.rgba8[((12 * i * ratio + y) * 60 * ratio + x * ratio) * 4 + 3])
        };
        for (i, fraction) in fractions.into_iter().enumerate() {
            assert_eq!(
                sample(i, 14),
                pinned[ratio - 1][i].0,
                "polygon at {ratio}x fraction {fraction}"
            );
            assert_eq!(
                sample(i, 44),
                pinned[ratio - 1][i].1,
                "rect at {ratio}x fraction {fraction}"
            );
        }
    }
}
