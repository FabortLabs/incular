//! Pixel-exact isolate of the focused bidi caret, using the production WGPU renderer.
#![cfg(all(target_os = "linux", feature = "vulkan"))]

use incular_config::{Alignment, Constraints, EdgeInsets, TargetPlatform, TextDirection};
use incular_core::{Color, Size};
use incular_runtime::Runtime;
use incular_text::{TextAffinity, TextEditingController, TextSelection, TextStyle};
use incular_wgpu::WgpuRenderer;
use incular_widgets::{Align, EditableText, Padding, RepaintBoundary};

#[test]
fn switching_bidi_affinity_moves_only_the_two_cursor_columns() {
    let required = std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_some();
    let Some(font) = std::env::var_os("INCULAR_FLUTTER_BIDI_HIT_FONT_PATH") else {
        assert!(!required, "need the pinned bidi font fixture");
        return;
    };
    const FONT: &str = "FlutterTest bidi cursor raster";
    incular_text::register_application_font_as(FONT, std::fs::read(font).unwrap());
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = match io.block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if !required => {
            eprintln!("No WGPU renderer for bidi cursor: {error}");
            return;
        }
        Err(error) => panic!("required WGPU renderer unavailable: {error}"),
    };
    for (direction, text, downstream, upstream) in [
        (TextDirection::Ltr, "ABCאבג", 84, 40),
        (TextDirection::Rtl, "אבגABC", 31, 75),
    ] {
        let controller = TextEditingController::with_text(text);
        let field = EditableText::new(controller.clone())
            .autofocus(true)
            .text_direction(direction)
            .style(
                TextStyle::new()
                    .font_family(FONT)
                    .font_size(14.)
                    .color(Color::TRANSPARENT),
            )
            .cursor_color(Color::rgba(255, 0, 0, 255));
        let editor = Align::new(
            Alignment::TOP_LEFT,
            Padding::new(EdgeInsets::only(0., 2., 0., 0.), field),
        );
        let mut runtime = Runtime::new(RepaintBoundary::new(editor).into()).unwrap();
        runtime.set_text_target_platform(TargetPlatform::Ios);
        runtime.set_debug_deterministic_cursor(true);
        let bounds = Constraints::tight(Size::new(120., 20.));
        for (affinity, expected_x) in [
            (TextAffinity::Downstream, downstream),
            (TextAffinity::Upstream, upstream),
            (TextAffinity::Downstream, downstream),
        ] {
            controller.set_selection_with_affinity(TextSelection::collapsed(text.len()), affinity);
            runtime.run_frame(bounds).unwrap();
            assert!(runtime.focused_element().is_some());
            let root = runtime.tree().root().unwrap();
            let scene = runtime
                .tree_mut()
                .record_repaint_boundary_for_image(root, 1.)
                .unwrap();
            let pixels = renderer.capture_layer_image(&scene).unwrap();
            assert_eq!((pixels.width, pixels.height), (120, 20));
            for (i, actual) in pixels.rgba8.chunks_exact(4).enumerate() {
                let (x, y) = (i % 120, i / 120);
                let inside = (expected_x..expected_x + 2).contains(&x) && (1..17).contains(&y);
                assert_eq!(
                    actual,
                    if inside {
                        [255, 0, 0, 255]
                    } else {
                        [0, 0, 0, 0]
                    },
                    "{direction:?} {affinity:?} ({x}, {y})"
                );
            }
        }
    }
}
