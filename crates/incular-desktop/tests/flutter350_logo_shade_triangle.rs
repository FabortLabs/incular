//! Vulkan comparison for the constant-hue triangle in Flutter's default logo.
#![cfg(all(not(incular_d3d11), any(target_os = "linux", target_os = "windows")))]

use std::{path::PathBuf, sync::Arc};

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{Canvas, FillRule, GradientStops, LayerTree, LinearGradient, PathBuilder};
use incular_wgpu::WgpuRenderer;

#[test]
fn logo_shade_triangle_on_clear_and_opaque_surfaces() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(_) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => return,
        Err(error) => panic!("Required WGPU renderer unavailable: {error}"),
    };
    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(800., 600.));
    let transform = Transform::translation(Offset::new(100., 0.))
        .then(Transform::scale_non_uniform(600. / 202., 600. / 202.))
        .then(Transform::translation(Offset::new(18., 0.)));
    let reference = std::env::var_os("INCULAR_LOGO_SHADE_REFERENCE").map(PathBuf::from);
    let output = std::env::var_os("INCULAR_LOGO_SHADE_OUTPUT").map(PathBuf::from);
    let gradient = LinearGradient::new(
        Offset::new(125.1715, 152.2773),
        Offset::new(80.8297, 158.5341),
        GradientStops::even(&[Color::rgba(26, 35, 126, 0), Color::rgba(26, 35, 126, 102)]),
    );
    let mut path = PathBuilder::default();
    path.move_to(Offset::new(79.5, 170.7))
        .line_to(Offset::new(120.9, 156.4))
        .line_to(Offset::new(107.4, 142.8))
        .close();
    let path = Arc::new(path.build());
    for (name, opaque, mask) in [
        ("clear", false, false),
        ("opaque", true, false),
        ("mask", false, true),
    ] {
        let mut canvas = Canvas::default();
        if opaque {
            canvas.rect(bounds, Color::rgba(1, 87, 155, 255));
        }
        canvas.save_transform(transform);
        if mask {
            canvas.fill_path(path.clone(), Color::WHITE, FillRule::NonZero);
        } else {
            canvas.fill_path(path.clone(), gradient.clone(), FillRule::NonZero);
        }
        canvas.restore();
        let mut layers = LayerTree::new();
        let root = layers.create_transform(Transform::IDENTITY);
        let picture = layers.create_picture(canvas.finish(), bounds);
        layers.set_root(root);
        layers.set_children(root, vec![picture]);
        let scene = layers
            .record_offset_layer_for_image(root, bounds, 1.)
            .unwrap();
        let image = renderer.capture_layer_image(&scene).unwrap();
        assert_eq!((image.width, image.height), (800, 600));
        assert_eq!(image.rgba8[3], if opaque { 255 } else { 0 });
        let samples = if opaque {
            [
                (472, 424, [3, 83, 153, 255]),
                (423, 472, [2, 86, 154, 255]),
                (415, 481, [8, 73, 147, 255]),
                (391, 505, [9, 70, 146, 255]),
            ]
        } else {
            [
                (473, 425, [20, 29, 128, 26]),
                (454, 442, [25, 31, 124, 41]),
                (479, 475, [22, 37, 128, 34]),
                (392, 504, [25, 34, 126, 83]),
            ]
        };
        if mask {
            for (x, y, expected) in [
                (508, 465, 231),
                (487, 473, 44),
                (455, 484, 56),
                (424, 494, 235),
                (389, 506, 0),
                (390, 506, 127),
                (391, 506, 134),
            ] {
                assert_eq!(
                    image.rgba8[(y * 800 + x) * 4 + 3],
                    expected,
                    "pinned wide shade edge at {x},{y}"
                );
            }
        } else {
            for (x, y, expected) in samples {
                let offset = (y * 800 + x) * 4;
                let actual = &image.rgba8[offset..offset + 4];
                // Compare what the target stored, color times alpha. There a
                // graphics card may round a half the other way.
                let stored = |channel: u8| u16::from(channel) * u16::from(expected[3]) / 255;
                assert!(
                    actual[3] == expected[3]
                        && (0..3).all(|i| stored(actual[i]).abs_diff(stored(expected[i])) <= 1),
                    "{name} at {x},{y}: {actual:?} vs {expected:?}"
                );
            }
        }
        let filename = format!("logo-shade-{name}.rgba");
        if let Some(dir) = &output {
            std::fs::write(dir.join(&filename), &image.rgba8).unwrap();
        }
        if let Some(dir) = &reference {
            let expected = std::fs::read(dir.join(&filename)).unwrap();
            assert_eq!(image.rgba8.len(), expected.len());
            let first_difference = expected
                .as_chunks::<4>()
                .0
                .iter()
                .zip(image.rgba8.as_chunks::<4>().0.iter())
                .enumerate()
                .find(|(_, (a, b))| a != b);
            assert!(
                first_difference.is_none(),
                "{name} first differing pixel: {first_difference:?}"
            );
        }
    }
    assert_eq!(renderer.counters().path_fill_tessellations, 0);
    assert_eq!(
        renderer
            .shared_context()
            .diagnostics()
            .shared_gradient_resources,
        0
    );
}

#[test]
fn nonconstant_hue_and_repeating_triangle_gradients_keep_the_ordinary_path() {
    use incular_rendering::TileMode;

    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(_) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => return,
        Err(error) => panic!("Required WGPU renderer unavailable: {error}"),
    };
    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(32., 32.));
    let mut path = PathBuilder::default();
    path.move_to(Offset::new(2., 2.))
        .line_to(Offset::new(30., 2.))
        .line_to(Offset::new(2., 30.))
        .close();
    let path = Arc::new(path.build());
    let start = Offset::ZERO;
    let end = Offset::new(16., 0.);
    let mut repeated = LinearGradient::new(
        start,
        end,
        GradientStops::even(&[Color::rgba(26, 35, 126, 0), Color::rgba(26, 35, 126, 102)]),
    );
    repeated.tile_mode = TileMode::Repeated;
    let two_hues = LinearGradient::new(
        start,
        end,
        GradientStops::even(&[Color::rgba(255, 0, 0, 255), Color::rgba(0, 0, 255, 255)]),
    );
    let mut layers = LayerTree::new();
    let root = layers.create_transform(Transform::IDENTITY);
    layers.set_root(root);
    for (gradient, limit) in [(two_hues, 1), (repeated, 2)] {
        let mut canvas = Canvas::default();
        canvas.fill_path(path.clone(), gradient, FillRule::NonZero);
        let picture = layers.create_picture(canvas.finish(), bounds);
        layers.set_children(root, vec![picture]);
        let scene = layers
            .record_offset_layer_for_image(root, bounds, 1.)
            .unwrap();
        let image = renderer.capture_layer_image(&scene).unwrap();
        let sample = &image.rgba8[(4 * 32 + 8) * 4..(4 * 32 + 8) * 4 + 4];
        assert!(sample[3] > 0);
        assert_eq!(
            renderer
                .shared_context()
                .diagnostics()
                .shared_gradient_resources,
            limit
        );
    }
    assert_eq!(renderer.counters().path_fill_tessellations, 1);
}
