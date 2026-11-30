#![cfg(target_os = "linux")]

use incular_config::Constraints;
use incular_core::Size;
use incular_wgpu::WgpuRenderer;
use incular_widgets::{Image, RepaintBoundary, Transform, internal::WidgetTree};

const BLUE_PNG: &[u8] = include_bytes!(
    "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/flutter_image_blue_rect.png"
);

#[test]
fn the_default_rotated_provider_image_uses_a_hard_geometric_edge() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for rotated image: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let angle = std::f32::consts::PI / 180.;
    let mut tree = WidgetTree::new();
    let boundary = tree
        .mount(RepaintBoundary::new(Transform::rotation(angle, Image::memory(BLUE_PNG))).into())
        .unwrap();
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    let _ = tree.paint();
    let record = tree
        .record_repaint_boundary_for_image(boundary, 1.)
        .unwrap();
    let image = renderer.capture_layer_image(&record).unwrap();
    assert_eq!((image.width, image.height), (800, 600));

    let (sin, cos) = f64::from(angle).sin_cos();
    let mut opaque = 0;
    for y in 0..600 {
        for x in 0..800 {
            let at = ((800 * y + x) * 4) as usize;
            let got: [u8; 4] = image.rgba8[at..at + 4].try_into().unwrap();
            assert!(
                got == [0, 0, 255, 255] || got == [0, 0, 0, 0],
                "pixel ({x},{y}): {got:?}"
            );
            opaque += usize::from(got[3] == 255);
            let dx = f64::from(x) + 0.5 - 400.;
            let dy = f64::from(y) + 0.5 - 300.;
            let distance = (dx * cos + dy * sin).abs().max((dy * cos - dx * sin).abs());
            // Avoid a half-open tie at the exact mathematical edge.
            if (distance - 50.).abs() > 0.001 {
                assert_eq!(got[3] == 255, distance < 50., "rotated footprint ({x},{y})");
            }
        }
    }
    assert!((9900..10_100).contains(&opaque));
}
