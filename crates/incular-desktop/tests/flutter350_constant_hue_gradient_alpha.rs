#![cfg(target_os = "linux")]

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{Canvas, FillRule, GradientStops, LayerTree, LinearGradient, PathBuilder};
use incular_wgpu::WgpuRenderer;

#[test]
fn path_gradient_samples_physical_pixels_without_shrinking_with_the_aa_mesh() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(_) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => return,
        Err(error) => panic!("Required WGPU renderer unavailable: {error}"),
    };
    let shade = LinearGradient::new(
        Offset::new(4.5, 0.),
        Offset::new(54.5, 0.),
        GradientStops::even(&[Color::rgba(26, 35, 126, 0), Color::rgba(26, 35, 126, 102)]),
    );
    for rotated in [false, true] {
        let mut canvas = Canvas::default();
        if rotated {
            canvas.save_transform(Transform::from_coefficients([0., 1., -1., 0., 16., 0.]));
        }
        for origin_y in [0., 8.] {
            if origin_y != 0. {
                canvas.rect(
                    Rect::from_origin_size(Offset::new(0., origin_y), Size::new(60., 8.)),
                    Color::rgba(1, 87, 155, 255),
                );
            }
            let mut polygon = PathBuilder::default();
            polygon
                .move_to(Offset::new(0., origin_y))
                .line_to(Offset::new(60., origin_y))
                .line_to(Offset::new(60., origin_y + 8.))
                .line_to(Offset::new(0., origin_y + 8.))
                .close();
            canvas.fill_path(
                std::sync::Arc::new(polygon.build()),
                shade.clone(),
                FillRule::NonZero,
            );
        }
        if rotated {
            canvas.restore();
        }
        let bounds = Rect::from_origin_size(
            Offset::ZERO,
            if rotated {
                Size::new(16., 60.)
            } else {
                Size::new(60., 16.)
            },
        );
        let mut layers = LayerTree::new();
        let root = layers.create_transform(Transform::IDENTITY);
        let picture = layers.create_picture(canvas.finish(), bounds);
        layers.set_root(root);
        layers.set_children(root, vec![picture]);

        for ratio in [1_usize, 2] {
            let scene = layers
                .record_offset_layer_for_image(root, bounds, ratio as f64)
                .unwrap();
            let image = renderer.capture_layer_image(&scene).unwrap();
            let alpha = |y: usize, x: usize| {
                let width = image.width as usize;
                let index = if rotated {
                    width * x + (16 - y) * ratio - 1
                } else {
                    width * y * ratio + x
                };
                image.rgba8[index * 4 + 3]
            };
            for x in 0..60 * ratio {
                let t = ((x as f64 + 0.5) / ratio as f64 - 4.5) / 50.;
                let expected = (102. * t.clamp(0., 1.)).round() as u8;
                assert_eq!(
                    alpha(4, x),
                    expected,
                    "column {x}, scale {ratio}, rotated {rotated}"
                );
                assert_eq!(alpha(12, x), 255);
            }
        }
    }
    let cache = renderer.shared_context().diagnostics();
    assert_eq!(cache.shared_gradient_resources, 1);
    assert_eq!(cache.shared_gradient_texel_bytes, 8);
}
