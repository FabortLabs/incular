#![cfg(all(feature = "vulkan", target_os = "linux"))]

use incular_config::{Constraints, TargetPlatform, TextDirection};
use incular_core::{Color, Size, time::Instant};
use incular_platform::{PlatformEvent, TextInputState};
use incular_runtime::Runtime;
use incular_text::{TextEditingController, TextStyle};
use incular_wgpu::WgpuRenderer;
use incular_widgets::{ColoredBox, EditableText, RepaintBoundary};

#[test]
fn password_echo_retires_the_visible_glyph_in_a_cached_wgpu_picture() {
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = match io.block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for password glyph readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let controller = TextEditingController::new();
    let field = EditableText::new(controller)
        .autofocus(true)
        .text_direction(TextDirection::Ltr)
        .style(TextStyle::default().size(28.).color(Color::BLACK))
        .show_cursor(false)
        .obscure_text(true);
    let root = RepaintBoundary::new(ColoredBox::new(Color::WHITE, field));
    let mut runtime = Runtime::new(root.into()).unwrap();
    runtime.set_text_target_platform(TargetPlatform::Android);
    let start = Instant::now();
    let boundary = runtime.tree().root().unwrap();
    let mut capture = |runtime: &mut Runtime, at| {
        runtime
            .run_frame_at(Constraints::tight(Size::new(128., 40.)), at)
            .unwrap();
        let scene = runtime
            .tree_mut()
            .record_repaint_boundary_for_image(boundary, 1.)
            .unwrap();
        let pixels = renderer.capture_layer_image(&scene).unwrap();
        assert_eq!((pixels.width, pixels.height), (128, 40));
        pixels.rgba8
    };
    let edit = |runtime: &mut Runtime, text: &str| {
        let _ = runtime.handle_platform_event(PlatformEvent::TextEditingState(TextInputState {
            text: text.to_owned(),
            selection_start: text.len(),
            selection_end: text.len(),
            composing: None,
        }));
    };
    let empty = capture(&mut runtime, start);
    let field = runtime.focused_element().unwrap();
    edit(&mut runtime, "AAW");
    let baseline = capture(&mut runtime, start);
    assert_ne!(baseline, empty, "masked glyphs must produce visible pixels");

    runtime.set_briefly_show_password(true);
    edit(&mut runtime, "AA");
    capture(&mut runtime, start);
    edit(&mut runtime, "AAW");
    let revealed = capture(&mut runtime, start);
    assert_ne!(revealed, baseline);
    let expiry = runtime.tree().text_field_password_deadline(field).unwrap();
    let retired = capture(&mut runtime, expiry);
    assert_eq!(retired, baseline, "no ghost pixels from the revealed glyph");
}
