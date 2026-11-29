#![cfg(all(feature = "vulkan", target_os = "linux"))]

use incular_config::{Constraints, RuntimeEnvironment, TextDirection};
use incular_core::{Color, Size, time::Instant};
use incular_text::{TextEditingController, TextEngine, TextSelection, TextStyle};
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    Center, Directionality, EditableText, RepaintBoundary, Widget,
    internal::{Key, WidgetTree},
};

#[test]
fn capture_original_default_selection_width_scene() {
    let Some(directory) = std::env::var_os("INCULAR_ORIGINAL_SELECTION_CAPTURE_DIR") else {
        return;
    };
    let font = std::env::var_os("INCULAR_FLUTTER_TEST_FONT_PATH")
        .expect("pinned embedded FlutterTest face");
    let mut engine = TextEngine::with_system_fonts(false);
    assert!(engine.register_font_bytes_as("FlutterTest", std::fs::read(font).unwrap()));

    const SOURCE: &str = "a b c\na b c d e f g";
    let controller = TextEditingController::with_text(SOURCE);
    let editor = EditableText::new(controller.clone())
        .text_direction(TextDirection::Ltr)
        .max_lines(None)
        .style(
            TextStyle::new()
                .font_family("FlutterTest")
                .font_size(14.)
                .color(Color::BLACK)
                .line_height_multiplier(2.),
        )
        .selection_color(Color::from_argb32(0xffffff00));
    let editor_key = Key::from("original selection editor");
    let root = Directionality::new(
        TextDirection::Ltr,
        Center::new(Widget::from(editor).with_key(editor_key.clone())),
    );
    let mut tree = WidgetTree::with_text_engine(engine);
    let _ = tree.set_environment(RuntimeEnvironment {
        viewport: Size::new(800., 600.),
        physical_width: 2400,
        physical_height: 1800,
        scale_factor: 3.,
        ..RuntimeEnvironment::default()
    });
    let boundary = tree.mount(RepaintBoundary::new(root).into()).unwrap();
    let constraints = Constraints::tight(Size::new(800., 600.));
    tree.layout(constraints).unwrap();
    controller.set_selection(TextSelection::new(0, SOURCE.len()));
    tree.layout(constraints).unwrap();
    assert_eq!(tree.focused_keyboard_element(), None);
    tree.update_compositor(Instant::now()).unwrap();
    let _ = tree.paint();

    let scene = tree
        .record_repaint_boundary_for_image(boundary, 3.)
        .unwrap();
    use incular_core::{Offset, Rect};
    use incular_rendering::PaintCommand;
    let editor = tree.element_with_key(&editor_key).unwrap();
    assert_eq!(
        tree.element_bounds(editor),
        Some(Rect::from_origin_size(
            Offset::new(0., 272.),
            Size::new(800., 56.)
        )),
    );
    let selection: Vec<_> = scene
        .display_list()
        .commands()
        .iter()
        .filter_map(|op| match op {
            PaintCommand::Rect { rect, color } if *color == Color::from_argb32(0xffffff00) => {
                Some(*rect)
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        selection,
        [
            Rect::from_origin_size(Offset::new(0., 10.5), Size::new(70., 22.75)),
            Rect::from_origin_size(Offset::new(0., 33.25), Size::new(182., 22.75)),
        ]
    );
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = io.block_on(WgpuRenderer::new_headless()).unwrap();
    let frame = renderer.capture_layer_image(&scene).unwrap();
    assert_eq!((frame.width, frame.height), (2400, 1800));
    let directory = std::path::PathBuf::from(directory);
    std::fs::write(directory.join("incular_selection.rgba"), frame.rgba8).unwrap();
}
