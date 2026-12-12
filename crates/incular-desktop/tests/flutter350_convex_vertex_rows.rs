//! Runs complete pinned alpha samples as well as embedded apex controls through Vulkan.
#![cfg(target_os = "linux")]

use std::sync::Arc;

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{Canvas, FillRule, LayerTree, PathBuilder};
use incular_wgpu::WgpuRenderer;

#[test]
fn fractional_vertex_rows_preserve_mask_and_wide_path_endpoints() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(_) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => return,
        Err(error) => panic!("Required WGPU renderer unavailable: {error}"),
    };
    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(100., 80.));
    let mut layers = LayerTree::new();
    let root = layers.create_transform(Transform::IDENTITY);
    layers.set_root(root);
    let expected_rows = std::env::var_os("INCULAR_CONVEX_VERTEX_REFERENCE")
        .map(|path| std::fs::read(path).unwrap());
    if let Some(expected) = &expected_rows {
        assert_eq!(expected.len(), 6 * 4 * 9);
    }
    for (case, (name, apex_x, height, slope, first, second)) in [
        (
            "small",
            50.4375,
            10.,
            1.,
            [0, 12, 129, 4, 0],
            [12, 197, 255, 174, 4],
        ),
        (
            "narrow",
            50.4375,
            15.5,
            1.,
            [0, 12, 129, 4, 0],
            [12, 197, 255, 174, 4],
        ),
        (
            "wide",
            50.4375,
            16.5,
            1.,
            [0, 12, 127, 0, 0],
            [12, 195, 255, 171, 4],
        ),
        (
            "wide-tall",
            50.4375,
            31.,
            1.,
            [0, 12, 127, 0, 0],
            [12, 195, 255, 171, 4],
        ),
        (
            "short-mask",
            50.125,
            36.,
            0.22,
            [0, 2, 33, 0, 0],
            [0, 40, 104, 0, 0],
        ),
        (
            "large-mask",
            50.125,
            62.,
            0.22,
            [0, 0, 33, 0, 0],
            [0, 40, 104, 0, 0],
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let mut path = PathBuilder::default();
        path.move_to(Offset::new(apex_x, 4.25))
            .line_to(Offset::new(apex_x + slope * height, 4.25 + height))
            .line_to(Offset::new(apex_x - slope * height, 4.25 + height))
            .close();
        let mut canvas = Canvas::default();
        canvas.fill_path(Arc::new(path.build()), Color::WHITE, FillRule::NonZero);
        let picture = layers.create_picture(canvas.finish(), bounds);
        layers.set_children(root, vec![picture]);
        let scene = layers
            .record_offset_layer_for_image(root, bounds, 1.)
            .unwrap();
        let image = renderer.capture_layer_image(&scene).unwrap();
        let sample = |y: usize| [48, 49, 50, 51, 52].map(|x| image.rgba8[(y * 100 + x) * 4 + 3]);
        assert_eq!(sample(4), first, "{name} apex row");
        assert_eq!(sample(5), second, "{name} following full row");
        if let Some(bytes) = &expected_rows {
            for y in 4..8 {
                for x in 46..55 {
                    assert_eq!(
                        image.rgba8[(y * 100 + x) * 4 + 3],
                        bytes[case * 36 + (y - 4) * 9 + x - 46],
                        "pinned {name} at ({x},{y})"
                    );
                }
            }
        }
    }
    assert_eq!(renderer.counters().path_fill_tessellations, 0);
}
