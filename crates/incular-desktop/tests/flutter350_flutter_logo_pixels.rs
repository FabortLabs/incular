#![cfg(target_os = "linux")]

use incular_config::{Constraints, EdgeInsets};
use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{
    Brush, Canvas, FillRule, GradientStops, LayerTree, LinearGradient, PathBuilder, RRect,
    RadialGradient, SweepGradient,
};
use incular_runtime::Runtime;
use incular_wgpu::WgpuRenderer;
use incular_widgets::{DecorationPosition, FlutterLogoDecoration, SizedBox};

#[test]
fn opaque_beams_margin_and_group_alpha_reach_real_wgpu_pixels_at_two_dprs() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(_) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => return,
        Err(error) => panic!("Required WGPU renderer unavailable: {error}"),
    };
    let logo = FlutterLogoDecoration::new();
    let size = Size::new(200., 200.);
    let bounds = Rect::from_origin_size(Offset::ZERO, size);
    let faded = FlutterLogoDecoration::lerp_optional(None, Some(&logo), 0.5).unwrap();
    for (decoration, inside_y, alpha) in [
        (logo, 20, 255),
        (logo.margin(EdgeInsets::all(20.)), 40, 255),
        (*faded, 20, 128),
    ] {
        let mut runtime =
            Runtime::new(decoration.decorate(SizedBox::expand(), DecorationPosition::Background))
                .unwrap();
        let (display, _) = runtime.run_frame(Constraints::tight(size)).unwrap();
        let mut tree = LayerTree::new();
        let root = tree.create_transform(Transform::IDENTITY);
        let picture = tree.create_picture(display, bounds);
        tree.set_root(root);
        tree.set_children(root, vec![picture]);
        for scale in [1_u32, 2] {
            let scene = tree
                .record_offset_layer_for_image(root, bounds, f64::from(scale))
                .unwrap();
            let image = renderer.capture_layer_image(&scene).unwrap();
            let sample = |x, y| {
                let offset = ((y * scale * image.width + x * scale) * 4) as usize;
                <[u8; 4]>::try_from(&image.rgba8[offset..offset + 4]).unwrap()
            };
            assert_eq!(sample(130, inside_y)[3], alpha);
            if alpha == 255 {
                assert_eq!(sample(130, inside_y), [84, 197, 248, 255]);
            }
            if inside_y == 40 {
                assert_eq!(sample(130, 20), [0; 4]);
            }
            assert_eq!(sample(20, 180), [0; 4]);
        }
    }
}

#[test]
fn gradients_interpolate_transparent_stop_hue_before_compositing() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(_) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => return,
        Err(error) => panic!("Required WGPU renderer unavailable: {error}"),
    };
    let shared = renderer.shared_context();
    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(64., 64.));
    let center = Offset::new(32.5, 32.5);
    let opaque = GradientStops::even(&[Color::rgba(0, 0, 255, 255), Color::rgba(255, 0, 0, 255)]);
    let faded = GradientStops::even(&[Color::rgba(0, 0, 255, 0), Color::rgba(255, 0, 0, 255)]);
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    tree.set_root(root);
    for (stops, expected, count) in [
        (
            &opaque,
            [[64, 0, 191, 255], [128, 0, 128, 255], [191, 0, 64, 255]],
            1,
        ),
        (
            &faded,
            [[16, 0, 48, 255], [64, 0, 64, 255], [143, 0, 48, 255]],
            2,
        ),
    ] {
        let cases = [
            (
                "linear",
                Brush::from(LinearGradient::new(
                    Offset::new(8.5, 32.5),
                    Offset::new(56.5, 32.5),
                    stops.clone(),
                )),
                [(20, 32), (32, 32), (44, 32)],
            ),
            (
                "radial",
                Brush::from(RadialGradient::new(center, 16., stops.clone())),
                [(36, 32), (40, 32), (44, 32)],
            ),
            (
                "sweep",
                Brush::from(SweepGradient::new(center, 0., stops.clone())),
                [(32, 48), (16, 32), (32, 16)],
            ),
        ];
        for (name, brush, points) in cases {
            let mut canvas = Canvas::default();
            canvas.rect(bounds, Color::BLACK);
            match name {
                "linear" => canvas.rrect(RRect::uniform(bounds, 0.), brush),
                "radial" => canvas.rrect(RRect::uniform(bounds, 6.), brush),
                "sweep" => {
                    let mut path = PathBuilder::default();
                    path.move_to(Offset::ZERO)
                        .line_to(Offset::new(64., 0.))
                        .line_to(Offset::new(64., 64.))
                        .line_to(Offset::new(0., 64.))
                        .close();
                    canvas.fill_path(std::sync::Arc::new(path.build()), brush, FillRule::NonZero);
                }
                _ => unreachable!(),
            }
            let picture = tree.create_picture(canvas.finish(), bounds);
            tree.set_children(root, vec![picture]);
            let scene = tree
                .record_offset_layer_for_image(root, bounds, 1.)
                .unwrap();
            let image = renderer.capture_layer_image(&scene).unwrap();
            for ((x, y), expected) in points.into_iter().zip(expected) {
                let start = ((y * image.width + x) * 4) as usize;
                let observed = &image.rgba8[start..start + 4];
                assert!(
                    observed
                        .iter()
                        .zip(expected)
                        .all(|(a, b)| a.abs_diff(b) <= 1),
                    "{name} gradient at ({x}, {y}): {observed:?}, expected {expected:?}"
                );
            }
            // Changing geometry with identical stops reuses the uploaded texture.
            let cached = shared.diagnostics();
            assert_eq!(cached.shared_gradient_resources, count);
            assert_eq!(cached.shared_gradient_texel_bytes, 1024 * count as u64);
        }
    }
}

/// Flutter's default 800x600 test surface from the pinned golden fixture.
/// The reference is captured separately to avoid committing a binary blob.
#[test]
#[ignore = "requires the full pinned Flutter golden probe's raw RGBA capture"]
fn full_default_logo_golden_matches_pinned_flutter_pixels() {
    let reference = std::env::var_os("INCULAR_LOGO_REFERENCE_RGBA")
        .expect("set INCULAR_LOGO_REFERENCE_RGBA to the pinned reference capture");
    let expected = std::fs::read(reference).unwrap();
    assert_eq!(expected.len(), 800 * 600 * 4);

    let mut renderer = pollster::block_on(WgpuRenderer::new_headless()).unwrap();
    let size = Size::new(800., 600.);
    let mut runtime = Runtime::new(
        FlutterLogoDecoration::new().decorate(SizedBox::expand(), DecorationPosition::Background),
    )
    .unwrap();
    let (display, _) = runtime.run_frame(Constraints::tight(size)).unwrap();
    let bounds = Rect::from_origin_size(Offset::ZERO, size);
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let picture = tree.create_picture(display, bounds);
    tree.set_root(root);
    tree.set_children(root, vec![picture]);
    let scene = tree
        .record_offset_layer_for_image(root, bounds, 1.)
        .unwrap();
    let image = renderer.capture_layer_image(&scene).unwrap();
    assert_eq!((image.width, image.height), (800, 600));
    if let Some(path) = std::env::var_os("INCULAR_LOGO_NATIVE_RGBA") {
        std::fs::write(path, &image.rgba8).unwrap();
    }

    let mut changed = 0;
    let mut coverage_changed = 0;
    let mut opaque_color_changed = 0;
    for (expected, observed) in expected
        .as_chunks::<4>()
        .0
        .iter()
        .zip(image.rgba8.as_chunks::<4>().0.iter())
    {
        changed += usize::from(expected != observed);
        coverage_changed += usize::from((expected[3] == 0) != (observed[3] == 0));
        opaque_color_changed +=
            usize::from(expected[3] == 255 && observed[3] == 255 && expected != observed);
    }
    assert_eq!(
        changed, 0,
        "{changed} differing pixels of 480,000; {coverage_changed} transparency coverage differences; \
         {opaque_color_changed} differences where both samples are fully opaque",
    );
}

#[test]
fn mounted_logo_over_light_and_dark_mattes() {
    use incular_widgets::ColoredBox;

    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(_) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => return,
        Err(error) => panic!("Required WGPU renderer unavailable: {error}"),
    };
    let size = Size::new(800., 600.);
    let bounds = Rect::from_origin_size(Offset::ZERO, size);
    for (name, matte) in [
        ("light", Color::WHITE),
        ("dark", Color::rgba(22, 28, 39, 255)),
    ] {
        let logo = FlutterLogoDecoration::new()
            .decorate(SizedBox::expand(), DecorationPosition::Background);
        let mut runtime = Runtime::new(ColoredBox::new(matte, logo).into()).unwrap();
        let (display, _) = runtime.run_frame(Constraints::tight(size)).unwrap();
        let mut tree = LayerTree::new();
        let root = tree.create_transform(Transform::IDENTITY);
        let picture = tree.create_picture(display, bounds);
        tree.set_root(root);
        tree.set_children(root, vec![picture]);
        let scene = tree
            .record_offset_layer_for_image(root, bounds, 1.)
            .unwrap();
        let image = renderer.capture_layer_image(&scene).unwrap();
        assert_eq!((image.width, image.height), (800, 600));
        assert_eq!(image.rgba8[..4], [matte.red, matte.green, matte.blue, 255]);
        assert!(image.rgba8.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
        let pixel = |x: usize, y: usize| {
            let i = (y * 800 + x) * 4;
            &image.rgba8[i..i + 4]
        };
        for y in [30, 569] {
            assert_eq!(
                pixel(532, y),
                [matte.red, matte.green, matte.blue, 255],
                "{name} retains the untouched background outside the beam"
            );
        }
        assert_eq!(pixel(532, 31), [84, 197, 248, 255]);
        if let Some(path) = std::env::var_os("INCULAR_LOGO_MATTE_REFERENCE_DIR") {
            let file =
                std::path::Path::new(&path).join(format!("logo-matte-{name}-reference.rgba"));
            let expected = std::fs::read(file).unwrap();
            assert_eq!(expected.len(), image.rgba8.len());
            let different = expected
                .as_chunks::<4>()
                .0
                .iter()
                .zip(image.rgba8.as_chunks::<4>().0.iter())
                .filter(|(a, b)| a != b)
                .count();
            assert_eq!(different, 0, "{name} matte full-frame comparison");
        }
        if let Some(path) = std::env::var_os("INCULAR_LOGO_MATTE_OUTPUT_DIR") {
            std::fs::write(
                std::path::Path::new(&path).join(format!("logo-matte-{name}-native.rgba")),
                image.rgba8,
            )
            .unwrap();
        }
    }
}
