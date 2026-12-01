//! Mounted inline WidgetSpan scenes from widgets/text_golden_test.dart.
#![cfg(all(target_os = "linux", any(feature = "gl", feature = "vulkan")))]

use std::path::PathBuf;

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Size, time::Instant};
use incular_text::{
    TextSpan, TextStyle, WidgetSpan, WidgetSpanAlignment, register_application_font_as,
};
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    Border, BorderSide, BoxDecoration, Center, ConstrainedBox, Container, DefaultTextStyle,
    RepaintBoundary, SizedBox, Text, Widget, internal::WidgetTree,
};

const FAMILY: &str = "Pinned inline golden FlutterTest";
const ROOT: &str = "inline-golden-boundary";
const YELLOW_CHILD: &str = "inline-golden-yellow";
const GREEN: Color = Color::rgba(0, 255, 0, 255);
const RED: Color = Color::rgba(255, 0, 0, 255);
const YELLOW: Color = Color::rgba(255, 255, 0, 255);

fn color_box(w: f32, h: f32, color: Color, child: impl Into<Widget>) -> Widget {
    Container::new()
        .width(w)
        .height(h)
        .decoration(BoxDecoration::new().color(color))
        .child(child)
        .into()
}

fn square(checked: bool, compact: bool) -> Widget {
    // TestCheckbox is a test-only 48 px hit target, not Material. It
    // paints an 18 px square with a one-pixel black border when unchecked.
    let mut decoration =
        BoxDecoration::new().color(if checked { Color::BLACK } else { Color::WHITE });
    if !checked {
        decoration = decoration.border(Border::all(BorderSide::solid(Color::BLACK, 1.)));
    }
    let square = Container::new()
        .width(18.)
        .height(18.)
        .decoration(decoration);
    let target = SizedBox::new()
        .width(48.)
        .height(48.)
        .child(Center::new(square));
    if compact {
        SizedBox::new().width(20.).height(20.).child(target).into()
    } else {
        target.into()
    }
}

fn fixture(alignment: Option<WidgetSpanAlignment>) -> Widget {
    use WidgetSpanAlignment::{Baseline, TextBottom};

    let span = |id| {
        let alignment = match (id, alignment) {
            (2, _) => TextBottom,
            (_, Some(alignment)) => alignment,
            (6, None) => Baseline,
            (_, None) => TextBottom,
        };
        WidgetSpan::new(id).alignment(alignment)
    };
    let mut text = TextSpan::new("C ")
        .style(TextStyle::default().font_size(16.))
        .child(span(1))
        .child(span(2))
        .child(TextSpan::new("He ").style(TextStyle::default().font_size(20.)))
        .child(span(3))
        .child(TextSpan::new("hello world! seize the day!"))
        .child(span(4))
        .child(span(5))
        .child(span(6))
        .child(span(7))
        .child(span(8));
    if alignment.is_some() {
        text = text.child(TextSpan::new("ref"));
    }
    let paragraph = Text::rich(text)
        .text_direction(TextDirection::Ltr)
        .inline_child(1, square(true, false))
        .inline_child(2, square(false, false))
        .inline_child(
            3,
            color_box(
                50.,
                55.,
                YELLOW,
                Center::new(color_box(10., 15., RED, SizedBox::new())),
            )
            .with_key(YELLOW_CHILD),
        )
        .inline_child(4, square(false, false))
        .inline_child(5, square(true, true))
        .inline_child(6, square(false, false))
        .inline_child(7, square(true, true))
        .inline_child(8, Text::new("embedded").text_direction(TextDirection::Ltr));
    let constrained = ConstrainedBox::new(Constraints::loose(Size::new(200., 100.)), paragraph);
    let pane = color_box(400., 200., GREEN, constrained);
    DefaultTextStyle::new(
        TextStyle::default()
            .font_family(FAMILY)
            .font_size(14.)
            .color(Color::rgba(0, 0, 0, 221)),
        Center::new(Widget::from(RepaintBoundary::new(pane)).with_key(ROOT)),
    )
    .into()
}

#[test]
fn capture_inline_alignment_goldens_on_the_retained_widget_tree() {
    let Some(directory) = std::env::var_os("INCULAR_INLINE_CAPTURE_DIR").map(PathBuf::from) else {
        return;
    };
    let bytes = std::fs::read(directory.join("FlutterTest-embedded.ttf"))
        .expect("extract the pinned embedded Flutter tester face first");
    register_application_font_as(FAMILY, bytes);
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = io.block_on(WgpuRenderer::new_headless()).unwrap();
    for (name, alignment) in [
        ("TextInlineWidget.1", None),
        (
            "TextInlineWidgetBaseline.1",
            Some(WidgetSpanAlignment::Baseline),
        ),
        (
            "TextInlineWidgetAboveBaseline.1",
            Some(WidgetSpanAlignment::AboveBaseline),
        ),
        (
            "TextInlineWidgetBelowBaseline.1",
            Some(WidgetSpanAlignment::BelowBaseline),
        ),
        ("TextInlineWidgetTop.1", Some(WidgetSpanAlignment::TextTop)),
        (
            "TextInlineWidgetMiddle.1",
            Some(WidgetSpanAlignment::Middle),
        ),
    ] {
        let mut tree = WidgetTree::new();
        tree.mount(fixture(alignment)).unwrap();
        tree.layout(Constraints::tight(Size::new(800., 600.)))
            .unwrap();
        tree.update_compositor(Instant::now()).unwrap();
        tree.try_paint().unwrap();
        let id = tree.element_with_key(&ROOT.into()).unwrap();
        if alignment == Some(WidgetSpanAlignment::Middle) {
            let child = tree.element_with_key(&YELLOW_CHILD.into()).unwrap();
            let child_rect = tree.element_bounds(child).unwrap();
            let panel_rect = tree.element_bounds(id).unwrap();
            assert_eq!(child_rect.origin.y - panel_rect.origin.y, 13.);
        }
        let record = tree.record_repaint_boundary_for_image(id, 1.).unwrap();
        let pixels = renderer.capture_layer_image(&record).unwrap();
        assert_eq!((pixels.width, pixels.height), (400, 200));
        assert_eq!(&pixels.rgba8[pixels.rgba8.len() - 4..], &[0, 255, 0, 255]);
        assert!(
            pixels.rgba8.chunks_exact(4).any(|p| p == [255, 0, 0, 255]),
            "the nested red child is visible in {name}"
        );
        std::fs::write(directory.join(format!("incular.{name}.rgba")), pixels.rgba8).unwrap();
    }
}
