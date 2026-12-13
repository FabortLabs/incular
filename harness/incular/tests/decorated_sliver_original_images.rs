//! WGPU readback of the pinned Flutter decorated sliver background and foreground.
#![cfg(not(target_arch = "wasm32"))]

use incular_config::{Constraints, EdgeInsets, TextDirection};
use incular_core::{Color, Size};
use incular_runtime::Runtime;
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    BoxDecoration, ColoredBox, CustomScrollView, DecoratedSliver, DecorationPosition,
    Directionality, RepaintBoundary, SizedBox, Sliver, SliverList, SliverPadding, Widget,
    internal::Key,
};

#[test]
fn opaque_decoration_layers_match_both_original_sliver_images() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for DecoratedSliver readback: {error}");
            return;
        }
        Err(error) => panic!("Required WGPU renderer unavailable: {error}"),
    };
    let red = Color::rgba(244, 67, 54, 255);
    let yellow = Color::rgba(255, 235, 59, 255);
    let blue = Color::rgba(33, 150, 243, 255);
    let cases: [(DecorationPosition, &str, &[u8]); 2] = [
        (
            DecorationPosition::Background,
            "background",
            include_bytes!(
                "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/decorated-sliver/decorated_sliver.moon.background.png"
            ),
        ),
        (
            DecorationPosition::Foreground,
            "foreground",
            include_bytes!(
                "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/decorated-sliver/decorated_sliver.moon.foreground.png"
            ),
        ),
    ];
    for (position, name, golden) in cases {
        let rows = SliverList::list(
            [red, yellow, red].map(|color| ColoredBox::new(color, SizedBox::new().height(100.))),
        );
        let sliver = DecoratedSliver::new_box(
            BoxDecoration::new().color(blue),
            SliverPadding::new(EdgeInsets::all(16.), rows),
        )
        .position(position);
        let viewport = CustomScrollView::new([Box::new(sliver) as Box<dyn Sliver>]);
        let key = Key::from("golden viewport boundary");
        let boundary = Widget::from(RepaintBoundary::new(viewport)).with_key(key.clone());
        let mut runtime =
            Runtime::new(Directionality::new(TextDirection::Ltr, boundary).into()).unwrap();
        runtime
            .run_frame(Constraints::tight(Size::new(800., 600.)))
            .unwrap();
        let boundary = runtime.tree().element_with_key(&key).unwrap();
        let scene = runtime
            .tree_mut()
            .record_repaint_boundary_for_image(boundary, 1.)
            .unwrap();
        let actual = renderer.capture_layer_image(&scene).unwrap();
        let expected = image::load_from_memory(golden).unwrap().into_rgba8();
        assert_eq!(
            (actual.width, actual.height),
            expected.dimensions(),
            "{name}"
        );
        if let Some(dir) = std::env::var_os("INCULAR_DECORATED_SLIVER_CAPTURE_DIR") {
            image::save_buffer(
                std::path::Path::new(&dir).join(format!("native-{name}.png")),
                &actual.rgba8,
                actual.width,
                actual.height,
                image::ColorType::Rgba8,
            )
            .unwrap();
        }
        let mut differences = actual
            .rgba8
            .as_chunks::<4>()
            .0
            .iter()
            .zip(expected.as_raw().as_chunks::<4>().0)
            .enumerate()
            .filter(|(_, (left, right))| left != right);
        if let Some((index, (left, right))) = differences.next() {
            let x = index % actual.width as usize;
            let y = index / actual.width as usize;
            panic!(
                "{name}: {} different pixels, first ({x}, {y}) {left:?} vs {right:?}",
                differences.count() + 1
            );
        }
    }
}
