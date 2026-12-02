//! Actual wgpu ink extent for decorated text with hanging whitespace.
#![cfg(all(target_os = "linux", feature = "vulkan"))]

use std::path::PathBuf;

use incular_config::{Alignment, Constraints, TextDirection};
use incular_core::{Color, Size};
use incular_text::{TextDecoration, TextDecorationStyle, TextStyle, register_application_font_as};
use incular_wgpu::WgpuRenderer;
use incular_widgets::{Align, RepaintBoundary, SizedBox, Text, internal::WidgetTree};

const FAMILY: &str = "Pinned trailing decoration FlutterTest";

#[test]
fn wrapped_and_literal_trailing_breakable_spaces_have_no_decoration_ink() {
    let font = std::env::var_os("INCULAR_FLUTTER_TEST_FONT_PATH")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../.tmp/flutter/packages/flutter_tools/static/Ahem.ttf")
        });
    if !font.exists() && std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() {
        eprintln!("Set INCULAR_FLUTTER_TEST_FONT_PATH to the pinned Ahem font");
        return;
    }
    register_application_font_as(
        FAMILY,
        std::fs::read(font).expect("pinned FlutterTest font"),
    );
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = match io.block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for decoration readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let style = TextStyle::new()
        .font_family(FAMILY)
        .font_size(20.)
        .color(Color::from_argb32(0xffff0000))
        .decoration(TextDecoration::UNDERLINE)
        .decoration_color(Color::from_argb32(0xffffff00))
        .decoration_style(TextDecorationStyle::Double);
    let mut observed = Vec::new();
    for (text, width, direction, soft_wrap, expected) in [
        ("AAA B", 70., TextDirection::Ltr, true, Some((0, 60))),
        ("A A ", 120., TextDirection::Ltr, false, Some((0, 60))),
        ("A A \nA", 120., TextDirection::Ltr, true, Some((0, 60))),
        ("A A ", 120., TextDirection::Rtl, false, Some((20, 80))),
        (
            "A A\u{00a0}",
            120.,
            TextDirection::Ltr,
            false,
            Some((0, 80)),
        ),
        (" A ", 120., TextDirection::Ltr, false, Some((0, 40))),
        ("   ", 120., TextDirection::Ltr, false, None),
        ("A\u{2003}", 120., TextDirection::Ltr, false, Some((0, 20))),
    ] {
        let widget = Text::new(text)
            .style(style.clone())
            .text_direction(direction)
            .soft_wrap(soft_wrap);
        let root = RepaintBoundary::new(
            SizedBox::new()
                .width(width)
                .height(60.)
                .child(Align::new(Alignment::TOP_LEFT, widget)),
        );
        let mut tree = WidgetTree::new();
        let boundary = tree.mount(root.into()).unwrap();
        tree.layout(Constraints::tight(Size::new(width, 60.)))
            .unwrap();
        let _ = tree.paint();
        let scene = tree
            .record_repaint_boundary_for_image(boundary, 1.)
            .unwrap();
        let capture = renderer.capture_layer_image(&scene).unwrap();
        // The glyph is pure red. Nonzero green measures only the yellow
        // underline, including the part composited over a subsequent line.
        let (mut left, mut right) = (capture.width, 0);
        let (mut glyph_left, mut glyph_right) = (capture.width, 0);
        for (i, pixel) in capture.rgba8.chunks_exact(4).enumerate() {
            if pixel[3] == 0 {
                continue;
            }
            let x = i as u32 % capture.width;
            if pixel[1] > 0 {
                left = left.min(x);
                right = right.max(x + 1);
            } else if pixel[0] > 0 {
                glyph_left = glyph_left.min(x);
                glyph_right = glyph_right.max(x + 1);
            }
        }
        let actual = (left < right).then_some((left, right));
        if direction == TextDirection::Rtl {
            // Flutter and wgpu place this unbounded mixed-direction line
            // at different x origins. Compare the exact 60px decoration
            // relative to its own glyphs, not the unrelated origin.
            let (start, end) = expected.unwrap();
            assert_eq!(right - left, end - start);
            assert_eq!(actual, Some((glyph_left, glyph_right)));
        } else if actual != expected {
            observed.push((text, direction, soft_wrap, expected, actual));
        }
    }
    assert!(observed.is_empty(), "{observed:?}");
}
