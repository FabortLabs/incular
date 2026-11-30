#![cfg(target_os = "linux")]

use incular_config::{Constraints, EdgeInsets};
use incular_core::{Offset, Rect, Size, Transform};
use incular_rendering::LayerTree;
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
    for (expected, observed) in expected.chunks_exact(4).zip(image.rgba8.chunks_exact(4)) {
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
