#![cfg(all(not(incular_d3d11), any(target_os = "linux", target_os = "windows")))]

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{Canvas, FillRule, GradientStops, LayerTree, LinearGradient, PathBuilder};
use incular_wgpu::WgpuRenderer;

/// Whether a driver may store `exact` as `observed`: Direct3D and Vulkan let
/// one miss the exact value by 0.6 of a step.
fn rounds_to(exact: f64, observed: u8) -> bool {
    (f64::from(observed) - exact).abs() <= 0.6
}

/// The bytes a driver may store for `exact`.
fn stored(exact: f64) -> impl Iterator<Item = f64> {
    [exact.floor(), exact.ceil()]
        .into_iter()
        .filter(move |&byte| rounds_to(exact, byte as u8))
}

/// Whether a driver may store `color`, in steps at `alpha`, over `destination`
/// as `observed`. One that blends in 8 bits, as Mesa's software renderer does,
/// rounds the color, the alpha and both products first.
fn blends_to(color: f64, alpha: f64, destination: f64, observed: u8) -> bool {
    rounds_to(color * alpha + destination * (1. - alpha), observed)
        || stored(color).any(|color| {
            stored(alpha * 255.).any(|alpha| {
                stored(color * alpha / 255.).any(|source| {
                    stored(destination * (255. - alpha) / 255.)
                        .any(|destination| source + destination == f64::from(observed))
                })
            })
        })
}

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
                let (observed, exact) = (alpha(4, x), 102. * t.clamp(0., 1.));
                assert!(
                    rounds_to(exact, observed),
                    "column {x}, scale {ratio}, rotated {rotated}: {observed} vs {exact}"
                );
                assert_eq!(alpha(12, x), 255);
            }
        }
    }
    let cache = renderer.shared_context().diagnostics();
    assert_eq!(cache.shared_gradient_resources, 1);
    assert_eq!(cache.shared_gradient_texel_bytes, 8);
}

#[test]
fn constant_hue_path_gradients_match_pinned_opaque_color_phase() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(_) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => return,
        Err(error) => panic!("Required WGPU renderer unavailable: {error}"),
    };
    let band = |y, height| Rect::from_origin_size(Offset::new(0., y), Size::new(64., height));
    let bounds = band(0., 32.);
    let backdrop = Color::rgba(1, 87, 155, 255);
    let gradient = LinearGradient::new(
        Offset::new(4.5, 0.),
        Offset::new(54.5, 0.),
        GradientStops::even(&[Color::rgba(26, 35, 126, 0), Color::rgba(26, 35, 126, 102)]),
    );
    let mut canvas = Canvas::default();
    canvas.rect(bounds, backdrop);
    let mut rect = PathBuilder::default();
    rect.move_to(Offset::ZERO)
        .line_to(Offset::new(64., 0.))
        .line_to(Offset::new(64., 16.))
        .line_to(Offset::new(0., 16.))
        .close();
    canvas.fill_path(
        std::sync::Arc::new(rect.build()),
        gradient,
        FillRule::NonZero,
    );
    canvas.rect(band(16., 16.), Color::rgba(26, 35, 126, 51));

    let mut layers = LayerTree::new();
    let root = layers.create_transform(Transform::IDENTITY);
    let picture = layers.create_picture(canvas.finish(), bounds);
    layers.set_root(root);
    layers.set_children(root, vec![picture]);
    let scene = layers
        .record_offset_layer_for_image(root, bounds, 1.)
        .unwrap();
    let image = renderer.capture_layer_image(&scene).unwrap();
    let mut wrong = 0;
    let mut first_diff = None;
    for (index, observed) in image.rgba8.as_chunks::<4>().0.iter().enumerate() {
        let (x, y) = (index % 64, index / 64);
        let expected = if y >= 16 {
            [6., 77., 149., 255.].map(|exact| (exact, 1., 0.))
        } else {
            let phase = y ^ x;
            let rank = ((phase & 1) << 5)
                | ((x & 1) << 4)
                | ((phase & 2) << 2)
                | ((x & 2) << 1)
                | ((phase & 4) >> 1)
                | ((x & 4) >> 2);
            let bias = (rank as f64 - 31.5) / 64.;
            let alpha = ((x as f64 - 4.) / 50.).clamp(0., 1.) * 102. / 255.;
            // The ordered dither moves the premultiplied color.
            let channel = |source: f64, destination: f64| {
                let color = (source + bias / alpha.max(1e-9)).clamp(0., 255.);
                (color, alpha, destination)
            };
            [
                channel(26., 1.),
                channel(35., 87.),
                channel(126., 155.),
                (255., 1., 0.),
            ]
        };
        if !observed
            .iter()
            .zip(expected)
            .all(|(&observed, (color, alpha, destination))| {
                blends_to(color, alpha, destination, observed)
            })
        {
            first_diff.get_or_insert((x, y, observed, expected));
            wrong += 1;
        }
    }
    assert_eq!(wrong, 0, "first pixel difference: {first_diff:?}");
}
