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
fn capture_original_default_selection_style_scene() {
    let Some(directory) = std::env::var_os("INCULAR_ORIGINAL_SELECTION_CAPTURE_DIR") else {
        return;
    };
    let font = std::env::var_os("INCULAR_FLUTTER_TEST_FONT_PATH")
        .expect("pinned embedded FlutterTest face");
    let mut engine = TextEngine::with_system_fonts(false);
    assert!(engine.register_font_bytes_as("FlutterTest", std::fs::read(font).unwrap()));

    let height_case = std::env::var("INCULAR_ORIGINAL_SELECTION_STYLE").as_deref() == Ok("height");
    let (source, line_height, color, top, height) = if height_case {
        (
            "a b c d e f g",
            3.,
            Color::from_argb32(0x667c4dff),
            279.,
            42.,
        )
    } else {
        (
            "a b c\na b c d e f g",
            2.,
            Color::from_argb32(0xffffff00),
            272.,
            56.,
        )
    };
    let controller = TextEditingController::with_text(source);
    // The original height fixture uses a translucent 87%-black foreground.
    let text_color = if height_case {
        Color::from_argb32(0xdd000000)
    } else {
        Color::BLACK
    };
    let editor = EditableText::new(controller.clone())
        .text_direction(TextDirection::Ltr)
        .style(
            TextStyle::new()
                .font_family("FlutterTest")
                .font_size(14.)
                .color(text_color)
                .line_height_multiplier(line_height),
        )
        .selection_color(color);
    let editor = if height_case {
        editor
    } else {
        editor.max_lines(None)
    };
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
    controller.set_selection(TextSelection::new(0, source.len()));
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
            Offset::new(0., top),
            Size::new(800., height)
        )),
    );
    let selection: Vec<_> = scene
        .display_list()
        .commands()
        .iter()
        .filter_map(|op| match op {
            PaintCommand::Rect { rect, color: fill } if *fill == color => Some(*rect),
            _ => None,
        })
        .collect();
    if height_case {
        // The pinned image has purple coverage [0, 900]..[546, 963)
        // at device ratio 3, beneath the field's y=279 origin.
        assert_eq!(
            selection,
            [Rect::from_origin_size(
                Offset::new(0., 21.),
                Size::new(182., 21.)
            )]
        );
    } else {
        assert_eq!(
            selection,
            [
                Rect::from_origin_size(Offset::new(0., 10.5), Size::new(70., 22.75)),
                Rect::from_origin_size(Offset::new(0., 33.25), Size::new(182., 22.75)),
            ]
        );
    }
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = io.block_on(WgpuRenderer::new_headless()).unwrap();
    let frame = renderer.capture_layer_image(&scene).unwrap();
    assert_eq!((frame.width, frame.height), (2400, 1800));
    let directory = std::path::PathBuf::from(directory);
    std::fs::write(directory.join("incular_selection.rgba"), frame.rgba8).unwrap();
}
