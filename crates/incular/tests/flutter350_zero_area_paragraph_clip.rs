//! Mounted WGPU comparison of text paint through a zero-area transform box.
#![cfg(all(
    any(target_os = "linux", target_os = "windows"),
    any(feature = "gl", feature = "vulkan")
))]

use incular_config::{Alignment, Clip, Constraints, TextDirection};
use incular_core::{Color, Offset, Rect, Size, time::Instant};
use incular_rendering::PaintCommand;
use incular_text::TextStyle;
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    Center, ColoredBox, ConstraintsTransformBox, ConstraintsTransformPreset as Preset,
    RepaintBoundary, SizedBox, Text, Widget, internal::WidgetTree,
};

const INK: Color = Color::rgba(255, 0, 255, 255);

fn capture(
    renderer: &mut WgpuRenderer,
    text: &str,
    clip: Clip,
    remove_height: bool,
) -> (Vec<u8>, bool) {
    let (preset, alignment) = if remove_height {
        (Preset::Unconstrained, Alignment::TOP_LEFT)
    } else {
        (Preset::WidthUnconstrained, Alignment::CENTER)
    };
    let paragraph = Text::new(text)
        .text_direction(TextDirection::Ltr)
        .style(TextStyle::default().color(INK).font_size(16.));
    let transform = Widget::from(
        ConstraintsTransformBox::from_preset(preset)
            .alignment(alignment)
            .clip_behavior(clip)
            .child(paragraph),
    )
    .with_key("zero transform");
    let surface = ColoredBox::new(
        Color::WHITE,
        Center::new(SizedBox::shrink().child(transform)),
    );
    let mut tree = WidgetTree::new();
    let root = tree.mount(RepaintBoundary::new(surface).into()).unwrap();
    tree.layout(Constraints::tight(Size::new(100., 100.)))
        .unwrap();
    let zero = tree.element_with_key(&"zero transform".into()).unwrap();
    assert_eq!(
        tree.element_bounds(zero),
        Some(Rect::from_origin_size(Offset::new(50., 50.), Size::ZERO))
    );
    tree.update_compositor(Instant::now()).unwrap();
    let list = tree.try_paint().unwrap();
    let has_glyphs = list
        .expanded()
        .commands()
        .iter()
        .any(|cmd| matches!(cmd, PaintCommand::GlyphRun { color: INK, .. }));
    assert!(tree.take_constraint_overflow_diagnostics().is_empty());
    let region = tree.record_repaint_boundary_for_image(root, 1.).unwrap();
    let frame = renderer.capture_layer_image(&region).unwrap();
    assert_eq!((frame.width, frame.height), (100, 100));
    (frame.rgba8, has_glyphs)
}

#[test]
fn zero_area_parent_does_not_invent_glyphs_or_clip_ink_unless_requested() {
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = match io.block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No WGPU renderer for the zero-area paragraph capture: {error}");
            return;
        }
        Err(error) => panic!("Required WGPU renderer unavailable: {error}"),
    };
    let (empty, has_empty_glyphs) = capture(&mut renderer, "", Clip::None, false);
    assert!(!has_empty_glyphs);
    assert!(
        empty
            .as_chunks::<4>()
            .0
            .iter()
            .all(|rgba| *rgba == [255; 4])
    );

    let (visible, has_visible_glyphs) = capture(&mut renderer, "Ink", Clip::None, true);
    assert!(has_visible_glyphs);
    let magenta: Vec<_> = visible
        .as_chunks::<4>()
        .0
        .iter()
        .enumerate()
        .filter_map(|(i, rgba)| {
            (rgba[0] == 255 && rgba[1] < 128 && rgba[2] == 255 && rgba[3] == 255).then_some(i)
        })
        .collect();
    assert!(
        !magenta.is_empty(),
        "the nonempty paragraph should paint outside its zero-sized parent"
    );
    assert!(magenta.iter().all(|i| i % 100 >= 50 && i / 100 >= 50));

    let (clipped, _) = capture(&mut renderer, "Ink", Clip::HardEdge, true);
    assert_eq!(clipped, empty);
}
