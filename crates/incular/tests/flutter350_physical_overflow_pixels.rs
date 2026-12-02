//! The unchanged Flutter physical-model overflow golden and a mounted capture.
#![cfg(all(target_os = "linux", feature = "vulkan", debug_assertions))]

use incular_config::{Axis, Constraints, RuntimeEnvironment, TextDirection};
use incular_core::{Color, DiagnosticLevel, Offset, Rect, Size, time::Instant};
use incular_text::{TextEngine, TextStyle};
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    DefaultTextStyle, Directionality, MediaQuery, Padding, PhysicalModel, RepaintBoundary, Row,
    Text, Widget,
    internal::{Key, WidgetTree},
};

const LABEL: &str = "A long long long long long long long string";
const FOREGROUND: Color = Color::from_argb32(0xdd000000);
const SURFACE: Color = Color::from_argb32(0xfffafafa);

#[test]
fn zero_elevation_physical_models_retain_overflow_geometry_and_capture_the_frame() {
    let Some(path) = std::env::var_os("INCULAR_FLUTTER_TEST_FONT_PATH") else {
        eprintln!("Set INCULAR_FLUTTER_TEST_FONT_PATH to the pinned flutter_tester font");
        return;
    };
    let mut text = TextEngine::with_system_fonts(false);
    assert!(text.register_font_bytes_as("Roboto", std::fs::read(path).unwrap()));
    let mut tree = WidgetTree::with_text_engine(text);
    let size = Size::new(800., 600.);
    let _ = tree.set_environment(RuntimeEnvironment {
        viewport: size,
        physical_width: 2400,
        physical_height: 1800,
        scale_factor: 3.,
        ..Default::default()
    });
    let surface_keys = std::array::from_fn::<_, 4, _>(|i| Key::from(i as u64));
    let surfaces = surface_keys
        .clone()
        .map(|key| Widget::from(PhysicalModel::new(SURFACE, Text::new(LABEL))).with_key(key));
    let row_key = Key::from("overflow row");
    let row = Widget::from(Row::new(surfaces)).with_key(row_key.clone());
    let content = MediaQuery::new(
        RuntimeEnvironment::default(),
        Directionality::new(
            TextDirection::Ltr,
            DefaultTextStyle::new(
                TextStyle::new().font_family("Roboto").color(FOREGROUND),
                Padding::all(50., row),
            ),
        ),
    );
    let root = tree.mount(RepaintBoundary::new(content).into()).unwrap();
    tree.layout(Constraints::tight(size)).unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    let _ = tree.paint();

    let bounds = |key| {
        tree.element_bounds(tree.element_with_key(key).unwrap())
            .unwrap()
    };
    assert_eq!(
        bounds(&row_key),
        Rect::from_origin_size(Offset::new(50., 50.), Size::new(700., 500.))
    );
    for (i, key) in surface_keys.iter().enumerate() {
        assert_eq!(
            bounds(key),
            Rect::from_origin_size(
                Offset::new(50. + 602. * i as f32, 293.),
                Size::new(602., 14.)
            )
        );
    }
    let reports = tree.take_flex_overflow_diagnostics();
    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0].axis, Axis::Horizontal);
    assert_eq!(reports[0].level(), DiagnosticLevel::Summary);
    assert_eq!(reports[0].pixels, 1708.);
    assert_eq!(
        reports[0].to_string(),
        "A RenderFlex overflowed by 1708 pixels on the right."
    );

    let capture = tree.record_repaint_boundary_for_image(root, 3.).unwrap();
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = io.block_on(WgpuRenderer::new_headless()).unwrap();
    let image = renderer.capture_layer_image(&capture).unwrap();
    assert_eq!((image.width, image.height), (2400, 1800));
    if let Some(directory) = std::env::var_os("INCULAR_PHYSICAL_OVERFLOW_DIR") {
        let directory = std::path::PathBuf::from(directory);
        std::fs::write(directory.join("incular.rgba"), &image.rgba8).unwrap();
    }
    let label_pixels: Vec<_> = image
        .rgba8
        .chunks_exact(4)
        .enumerate()
        .filter_map(|(i, rgba)| (rgba == [144, 0, 0, 255]).then_some((i % 2400, i / 2400)))
        .collect();
    assert!(
        !label_pixels.is_empty(),
        "overflow label was painted off-screen"
    );
    assert!(
        label_pixels
            .iter()
            .all(|&(x, y)| (2224..2248).contains(&x) && (500..1300).contains(&y))
    );
}
