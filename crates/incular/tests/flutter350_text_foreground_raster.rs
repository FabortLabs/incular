//! Flutter 3.50.0 TextStyle foreground precedence, through actual wgpu ink.
#![cfg(all(target_os = "linux", feature = "vulkan"))]

use std::path::PathBuf;

use incular_config::{Alignment, Constraints, TextDirection};
use incular_core::{Color, Lerp, Size};
use incular_rendering::Paint;
use incular_text::{TextStyle, TextStyleApply, register_application_font_as};
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    Align, Directionality, Padding, RepaintBoundary, Text, Widget, internal::WidgetTree,
};

#[test]
fn merged_and_animated_foregrounds_keep_the_chosen_glyph_color() {
    let required = std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_some();
    let font = std::env::var_os("INCULAR_FLUTTER_TEST_FONT_PATH")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../incular"))
                .join("../../.tmp/FlutterTest.ttf")
        });
    let Ok(font) = std::fs::read(&font) else {
        assert!(!required, "missing pinned FlutterTest face");
        return;
    };
    let family = "Pinned Flutter foreground fixture";
    register_application_font_as(family, font);
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = match io.block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if !required => {
            eprintln!("No wgpu renderer for foreground paint: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let base = TextStyle::new().font_family(family).font_size(24.);
    let red = Color::from_argb32(0xffff0000);
    let blue = Color::from_argb32(0xff0000ff);
    let red_color = base.clone().color(red);
    let blue_color = base.clone().color(blue);
    let red_paint = base
        .clone()
        .try_foreground_paint(Paint::new().color(red))
        .unwrap();
    let blue_paint = base.try_foreground_paint(Paint::new().color(blue)).unwrap();
    let apply_blue = TextStyleApply {
        color: Some(blue),
        ..Default::default()
    };
    let cases = [
        ("merge colors", red_color.merge(&blue_color), blue),
        ("merge paints", red_paint.merge(&blue_paint), blue),
        ("merge paint then color", red_paint.merge(&blue_color), red),
        ("merge color then paint", blue_color.merge(&red_paint), red),
        (
            "apply to paint",
            red_paint.apply_options(apply_blue.clone()),
            red,
        ),
        ("apply to color", red_color.apply_options(apply_blue), blue),
        (
            "lerp colors",
            red_color.lerp(&blue_color, 0.25),
            Color::from_argb32(0xffbf0040),
        ),
        (
            "lerp color/paint before halfway",
            red_color.lerp(&blue_paint, 0.25),
            red,
        ),
        (
            "lerp color/paint after halfway",
            red_color.lerp(&blue_paint, 0.75),
            blue,
        ),
        (
            "lerp paints before halfway",
            red_paint.lerp(&blue_paint, 0.25),
            red,
        ),
        (
            "lerp paints at halfway",
            red_paint.lerp(&blue_paint, 0.5),
            blue,
        ),
        (
            "lerp paints after halfway",
            red_paint.lerp(&blue_paint, 0.75),
            blue,
        ),
    ];
    let paragraph = |style| Widget::from(Text::new("M").style(style)).with_key("ink");
    let scene = |style| {
        Widget::from(RepaintBoundary::new(Directionality::new(
            TextDirection::Ltr,
            Align::new(Alignment::TOP_LEFT, Padding::all(5., paragraph(style))),
        )))
    };
    for replace_scope in [false, true] {
        let mut tree = WidgetTree::new();
        let boundary = tree.mount(scene(red_color.clone())).unwrap();
        let limits = Constraints::tight(Size::new(48., 48.));
        tree.layout(limits).unwrap();
        let ink = tree.element_with_key(&"ink".into()).unwrap();
        let mut shape = None;
        let initial_layouts = tree.diagnostics().layouts;
        for (name, style, color) in &cases {
            if replace_scope {
                tree.update(boundary, scene(style.clone())).unwrap();
            } else {
                tree.update(ink, paragraph(style.clone())).unwrap();
            }
            tree.layout(limits).unwrap();
            assert_eq!(
                tree.diagnostics().layouts,
                initial_layouts,
                "{name} relaid out a paint-only update (new wrapper={replace_scope})"
            );
            assert_eq!(tree.element_with_key(&"ink".into()), Some(ink));
            let _ = tree.paint();
            let image = renderer
                .capture_layer_image(
                    &tree
                        .record_repaint_boundary_for_image(boundary, 1.)
                        .unwrap(),
                )
                .unwrap();
            assert_eq!((image.width, image.height), (48, 48));
            let mut opaque = 0;
            let mut coverage = Vec::new();
            for (i, pixel) in image.rgba8.chunks_exact(4).enumerate() {
                coverage.push(pixel[3]);
                if pixel[3] == 0 {
                    continue;
                }
                let rgb = [color.red, color.green, color.blue];
                if pixel[3] == 255 {
                    assert_eq!(&pixel[..3], &rgb, "{name} at pixel {i}");
                    opaque += 1;
                } else {
                    let premultiply = |v: u8| (u16::from(v) * u16::from(pixel[3]) + 127) / 255;
                    assert!(
                        pixel[..3]
                            .iter()
                            .zip(rgb)
                            .all(|(&a, e)| { premultiply(a).abs_diff(premultiply(e)) <= 1 }),
                        "{name} at fractional pixel {i}: {pixel:?}"
                    );
                }
            }
            assert!(opaque > 0, "{name} must actually paint text");
            match &shape {
                Some(shape) => assert_eq!(&coverage, shape, "{name} changed glyph geometry"),
                None => shape = Some(coverage),
            }
        }
    }
}
