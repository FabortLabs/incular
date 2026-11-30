#![cfg(target_os = "linux")]

use incular_config::Constraints;
use incular_core::Size;
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    Directionality, Image, MainAxisAlignment, RepaintBoundary, Row, TextDirection, Widget,
    internal::WidgetTree,
};

const BLUE_PNG: &[u8] = include_bytes!(
    "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/flutter_image_blue_rect.png"
);

#[test]
fn four_provider_opacities_keep_exact_straight_alpha_on_wgpu() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for image opacity: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let images =
        [0.25_f32, 0.5, 0.75, 1.].map(|alpha| Widget::from(Image::memory(BLUE_PNG).opacity(alpha)));
    let row = Row::new(images).main_axis_alignment(MainAxisAlignment::SpaceAround);
    let mut tree = WidgetTree::new();
    let boundary = tree
        .mount(RepaintBoundary::new(Directionality::new(TextDirection::Ltr, row)).into())
        .unwrap();
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    let _ = tree.paint();
    let record = tree
        .record_repaint_boundary_for_image(boundary, 1.)
        .unwrap();
    let frame = renderer.capture_layer_image(&record).unwrap();
    assert_eq!((frame.width, frame.height), (800, 600));
    for y in 0..600 {
        for x in 0..800 {
            let i = (4 * (y * 800 + x)) as usize;
            let expected = [50..150, 250..350, 450..550, 650..750]
                .iter()
                .position(|range| range.contains(&x))
                .filter(|_| (250..350).contains(&y))
                .map_or([0, 0, 0, 0], |image| {
                    [0, 0, 255, [64, 128, 191, 255][image]]
                });
            let actual: [u8; 4] = frame.rgba8[i..i + 4].try_into().unwrap();
            assert_eq!(actual, expected, "pixel ({x}, {y})");
        }
    }
}
