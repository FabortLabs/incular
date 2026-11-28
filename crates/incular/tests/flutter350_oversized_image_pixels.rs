#![cfg(all(debug_assertions, feature = "vulkan", target_os = "linux"))]

use incular_config::Constraints;
use incular_core::Size;
use incular_image::ImageHandle;
use incular_rendering::ImageSampling;
use incular_wgpu::WgpuRenderer;
use incular_widgets::{BoxFit, DebugOversizedImages, Image, RepaintBoundary, internal::WidgetTree};

#[test]
fn debug_oversized_image_inverts_and_flips_real_texture_pixels_without_changing_normal_paint() {
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = match io.block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for oversized image readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let top = [200, 20, 40, 255];
    let bottom = [20, 50, 180, 255];
    let mut source = Vec::with_capacity(300 * 300 * 4);
    for pixel in 0..300 * 300 {
        source.extend_from_slice(if pixel < 300 * 150 { &top } else { &bottom });
    }
    let bitmap = ImageHandle::from_rgba8(300, 300, source).unwrap();
    let mut tree = WidgetTree::new();
    let boundary = tree
        .mount(
            RepaintBoundary::new(
                Image::new(bitmap)
                    .fit(BoxFit::Fill)
                    .sampling(ImageSampling::Nearest),
            )
            .into(),
        )
        .unwrap();
    tree.layout(Constraints::tight(Size::new(100., 50.)))
        .unwrap();
    for enabled in [false, true, false] {
        tree.set_debug_invert_oversized_images(enabled.then(DebugOversizedImages::default));
        let _ = tree.paint();
        let scene = tree
            .record_repaint_boundary_for_image(boundary, 1.)
            .unwrap();
        let rgba = renderer.capture_layer_image(&scene).unwrap();
        for (row, expected) in [
            (5, if enabled { [235, 205, 75, 255] } else { top }),
            (45, if enabled { [55, 235, 215, 255] } else { bottom }),
        ] {
            let i = 4 * (row * 100 + 50);
            for (&actual, expected) in rgba.rgba8[i..i + 4].iter().zip(expected) {
                assert!(
                    actual.abs_diff(expected) <= 1,
                    "enabled={enabled}, row={row}, expected {expected}, got {actual}"
                );
            }
        }
    }
}
