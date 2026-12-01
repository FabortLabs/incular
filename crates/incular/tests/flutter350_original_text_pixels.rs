//! Production wgpu captures of the original Flutter text goldens.
#![cfg(all(target_os = "linux", any(feature = "gl", feature = "vulkan")))]

use std::path::PathBuf;

use incular_config::{Alignment, Constraints, TextDirection};
use incular_core::{Color, Size, time::Instant};
use incular_text::{TextAlign, TextSpan, TextStyle, register_application_font_as};
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    Align, Center, ColoredBox, RepaintBoundary, SizedBox, Text, Widget, internal::WidgetTree,
};

const GREEN: Color = Color::rgba(0, 255, 0, 255);
const RED: Color = Color::rgba(255, 0, 0, 255);
const FAMILY: &str = "Pinned text golden Ahem";
const BOUNDARY: &str = "text-golden-boundary";

fn pane(text: impl Into<Widget>) -> Widget {
    let sized = SizedBox::new()
        .width(200.)
        .height(100.)
        .child(ColoredBox::new(GREEN, text));
    Widget::from(RepaintBoundary::new(sized)).with_key(BOUNDARY)
}

fn style() -> TextStyle {
    TextStyle::default().font_family(FAMILY).font_size(14.)
}

fn centered(label: &str) -> Widget {
    Center::new(pane(
        Text::new(label)
            .text_direction(TextDirection::Ltr)
            .style(style().color(RED))
            .align(TextAlign::Center),
    ))
    .into()
}

fn background() -> Widget {
    let first = TextSpan::new("text1 ").style(
        style()
            .color(Color::rgba(0, 240, 0, 80))
            .background(Color::rgba(255, 0, 0, 128)),
    );
    let second = TextSpan::new("text2").style(
        style()
            .color(Color::rgba(15, 0, 0, 80))
            .background(Color::rgba(0, 0, 255, 128)),
    );
    Align::new(
        Alignment::TOP_LEFT,
        pane(Text::rich(first.child(second)).text_direction(TextDirection::Ltr)),
    )
    .into()
}

#[test]
fn capture_original_centered_and_background_text() {
    let Some(directory) = std::env::var_os("INCULAR_TEXT_CAPTURE_DIR").map(PathBuf::from) else {
        return;
    };
    let font = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../.tmp/flutter/packages/flutter_tools/static/Ahem.ttf");
    register_application_font_as(
        FAMILY,
        std::fs::read(font).expect("pinned Flutter test face"),
    );
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = io.block_on(WgpuRenderer::new_headless()).unwrap();
    for (name, scene) in [
        ("Centered", centered("Hello")),
        ("Centered.wrap", centered("Hello world how are you today")),
        ("Background", background()),
    ] {
        let mut tree = WidgetTree::new();
        tree.mount(scene).unwrap();
        tree.layout(Constraints::tight(Size::new(800., 600.)))
            .unwrap();
        tree.update_compositor(Instant::now()).unwrap();
        tree.try_paint().unwrap();
        let boundary = tree.element_with_key(&BOUNDARY.into()).unwrap();
        let capture = tree
            .record_repaint_boundary_for_image(boundary, 1.)
            .unwrap();
        let pixels = renderer.capture_layer_image(&capture).unwrap();
        assert_eq!((pixels.width, pixels.height), (200, 100));
        assert_eq!(&pixels.rgba8[pixels.rgba8.len() - 4..], &[0, 255, 0, 255]);
        assert!(
            pixels
                .rgba8
                .chunks_exact(4)
                .any(|pixel| pixel != [0, 255, 0, 255]),
            "non-vacuous text readback"
        );
        std::fs::write(directory.join(format!("incular.{name}.rgba")), pixels.rgba8).unwrap();
    }
}
