//! Original Flutter neutral text/default-color scenes rendered through WGPU.
#![cfg(all(target_os = "linux", feature = "vulkan"))]

use incular_config::{Alignment, Constraints, TextDirection};
use incular_core::{Color, Size, time::Instant};
use incular_text::{TextEngine, TextStyle};
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    Align, ColoredBox, RepaintBoundary, SelectableRegion, Text, Widget,
    internal::{Key, WidgetTree},
};

const INK: [u8; 4] = [0x34, 0x56, 0x78, 0xff];
const BACKDROP: [u8; 4] = [0xab, 0xcd, 0xef, 0xff];
const CLEAR: [u8; 4] = [0, 0, 0, 0];
const WHITE: [u8; 4] = [255; 4];
const BLACK: [u8; 4] = [0, 0, 0, 255];
const SELECTED: [u8; 4] = [0xbf, 0xbf, 0xbf, 0xff];
const SPOTS: [(usize, usize); 7] = [
    (0, 0),
    (10, 10),
    (50, 95),
    (250, 50),
    (250, 95),
    (400, 400),
    (799, 599),
];

fn new_tree() -> Option<WidgetTree> {
    let Some(path) = std::env::var_os("INCULAR_FLUTTER_TEST_FONT_PATH") else {
        eprintln!("Set INCULAR_FLUTTER_TEST_FONT_PATH to the pinned Flutter Ahem font");
        return None;
    };
    let font = std::fs::read(path).expect("read pinned Ahem glyph data");
    let mut engine = TextEngine::with_system_fonts(false);
    assert!(engine.register_font_bytes_as("Ahem", font));
    Some(WidgetTree::with_text_engine(engine))
}

fn label(color: Option<Color>) -> Widget {
    let mut style = TextStyle::default().font_family("Ahem").font_size(100.);
    if let Some(color) = color {
        style = style.color(color);
    }
    Widget::from(
        Text::new("Éxp")
            .text_direction(TextDirection::Ltr)
            .style(style),
    )
    .with_key("default color paragraph")
}

fn top_left(child: impl Into<Widget>) -> Align {
    Align::new(Alignment::TOP_LEFT, child)
}

fn renderer() -> WgpuRenderer {
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    io.block_on(WgpuRenderer::new_headless())
        .expect("Vulkan WGPU for exact color readback")
}

fn mount(tree: &mut WidgetTree, scene: impl Into<Widget>) -> incular_widgets::internal::ElementId {
    tree.mount(RepaintBoundary::new(scene).into()).unwrap()
}

fn pixels(
    tree: &mut WidgetTree,
    boundary: incular_widgets::internal::ElementId,
    renderer: &mut WgpuRenderer,
) -> Vec<u8> {
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    let _ = tree.paint();
    let recording = tree
        .record_repaint_boundary_for_image(boundary, 1.)
        .unwrap();
    let capture = renderer.capture_layer_image(&recording).unwrap();
    assert_eq!((capture.width, capture.height), (800, 600));
    capture.rgba8
}

fn verify(frame: &[u8], expected: [[u8; 4]; 7], palette: &[[u8; 4]]) {
    let actual = SPOTS.map(|(x, y)| {
        let start = 4 * (800 * y + x);
        <[u8; 4]>::try_from(&frame[start..start + 4]).unwrap()
    });
    assert_eq!(actual, expected, "reference coordinates: {SPOTS:?}");
    let found: std::collections::BTreeSet<_> = frame
        .chunks_exact(4)
        .map(|rgba| <[u8; 4]>::try_from(rgba).unwrap())
        .collect();
    assert_eq!(found, palette.iter().copied().collect());
}

#[test]
fn the_default_background_is_transparent_around_the_real_glyph_raster() {
    let Some(mut tree) = new_tree() else { return };
    let root = mount(
        &mut tree,
        top_left(label(Some(Color::from_argb32(0xff345678)))),
    );
    let frame = pixels(&mut tree, root, &mut renderer());
    verify(
        &frame,
        [INK, INK, CLEAR, CLEAR, INK, CLEAR, CLEAR],
        &[CLEAR, INK],
    );
}

#[test]
fn unspecified_text_color_is_white_on_an_explicit_colored_background() {
    let Some(mut tree) = new_tree() else { return };
    let root = mount(
        &mut tree,
        ColoredBox::new(Color::from_argb32(0xffabcdef), top_left(label(None))),
    );
    let frame = pixels(&mut tree, root, &mut renderer());
    verify(
        &frame,
        [WHITE, WHITE, BACKDROP, BACKDROP, WHITE, BACKDROP, BACKDROP],
        &[WHITE, BACKDROP],
    );
}

#[test]
fn the_default_selection_blends_over_white_without_a_permanent_highlight() {
    let Some(mut tree) = new_tree() else { return };
    let root = mount(
        &mut tree,
        ColoredBox::new(
            Color::WHITE,
            SelectableRegion::new(top_left(label(Some(Color::BLACK)))),
        ),
    );
    let mut renderer = renderer();
    let initial = pixels(&mut tree, root, &mut renderer);
    verify(
        &initial,
        [BLACK, BLACK, WHITE, WHITE, BLACK, WHITE, WHITE],
        &[BLACK, WHITE],
    );

    let paragraph = tree
        .element_with_key(&Key::from("default color paragraph"))
        .unwrap();
    assert!(tree.selectable_text_select_all(paragraph));
    let selected = pixels(&mut tree, root, &mut renderer);
    verify(
        &selected,
        [BLACK, BLACK, SELECTED, SELECTED, BLACK, WHITE, WHITE],
        &[BLACK, WHITE, SELECTED],
    );
    assert!(tree.selectable_text_clear_selection(paragraph));
    let cleared = pixels(&mut tree, root, &mut renderer);
    assert_eq!(
        cleared, initial,
        "clearing selection must not leave a highlight"
    );
}
