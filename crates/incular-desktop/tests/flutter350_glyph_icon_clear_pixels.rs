#![cfg(target_os = "linux")]

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Size};
use incular_rendering::BlendMode;
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    Center, ColoredBox, Directionality, GlyphIcon, IconData, RepaintBoundary, SizedBox, Stack,
    Widget,
    internal::{Blend, WidgetTree},
};

const BACKGROUND: Color = Color::rgba(33, 165, 153, 255);

#[test]
fn opaque_glyph_destination_out_is_a_coverage_mask_on_wgpu() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No wgpu renderer for glyph clear: {error}");
            return;
        }
        Err(error) => panic!("required wgpu renderer unavailable: {error}"),
    };

    let sample = |renderer: &mut WgpuRenderer, clear| {
        let mut tree = WidgetTree::new();
        let icon = Center::new(
            GlyphIcon::new(IconData::new(0x48))
                .size(48.)
                .color(Color::WHITE),
        );
        let child = if clear {
            Stack::new([
                Widget::from(ColoredBox::new(BACKGROUND, SizedBox::expand())),
                Widget::from(Blend::new(BlendMode::DstOut, icon)),
            ])
            .into()
        } else {
            Widget::from(icon)
        };
        let boundary = tree
            .mount(RepaintBoundary::new(Directionality::new(TextDirection::Ltr, child)).into())
            .unwrap();
        tree.layout(Constraints::tight(Size::new(80., 80.)))
            .unwrap();
        let _ = tree.paint();
        let record = tree
            .record_repaint_boundary_for_image(boundary, 1.)
            .unwrap();
        let frame = renderer.capture_layer_image(&record).unwrap();
        assert_eq!((frame.width, frame.height), (80, 80));
        frame.rgba8
    };
    let cover = sample(&mut renderer, false);
    let clear = sample(&mut renderer, true);
    let mask: Vec<_> = cover.chunks_exact(4).map(|px| px[3]).collect();
    assert!(mask.iter().filter(|&&a| a == 255).count() > 50);
    assert!(mask.iter().filter(|&&a| a > 0 && a < 255).count() > 10);
    assert!(mask.iter().filter(|&&a| a == 0).count() > 1000);
    for (index, (&coverage, pixel)) in mask.iter().zip(clear.chunks_exact(4)).enumerate() {
        assert!(
            pixel[3].abs_diff(255 - coverage) <= 1,
            "pixel {index}: {pixel:?}, coverage {coverage}"
        );
        if coverage == 0 {
            assert_eq!(
                pixel,
                [BACKGROUND.red, BACKGROUND.green, BACKGROUND.blue, 255],
                "pixel {index}"
            );
        }
    }
}
