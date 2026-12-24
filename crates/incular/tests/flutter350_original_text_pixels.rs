//! Production wgpu captures of the original Flutter text goldens.
#![cfg(all(target_os = "linux", any(feature = "gl", feature = "vulkan")))]

use std::path::PathBuf;

use incular_config::{Alignment, Constraints, TextDirection};
use incular_core::{Color, Offset, Size, time::Instant};
use incular_rendering::{GradientStops, LinearGradient, Paint};
use incular_text::{
    FontFamily, StrutStyle, TextAlign, TextDecoration, TextDecorationStyle, TextHeightBehavior,
    TextLeadingDistribution, TextOverflow, TextSpan, TextStyle, register_application_font_as,
};
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    Align, Center, ColoredBox, Column, RepaintBoundary, SizedBox, Text, Widget,
    internal::WidgetTree,
};

const GREEN: Color = Color::rgba(0, 255, 0, 255);
const RED: Color = Color::rgba(255, 0, 0, 255);
const FAMILY: &str = "Pinned text golden FlutterTest";
const RICH_STRUT_TEXT: &str = "rich-strut-text";
const BOUNDARY: &str = "text-golden-boundary";

fn pane(text: impl Into<Widget>, height: f32) -> Widget {
    pane_with_width(text, 200., height)
}

fn pane_with_width(text: impl Into<Widget>, width: f32, height: f32) -> Widget {
    let sized = SizedBox::new()
        .width(width)
        .height(height)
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
        100.,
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
        pane(
            Text::rich(first.child(second)).text_direction(TextDirection::Ltr),
            100.,
        ),
    )
    .into()
}

fn strut_text(label: &str, strut: StrutStyle) -> Widget {
    Center::new(pane(
        Text::new(label)
            .style(style().color(Color::WHITE))
            .text_direction(TextDirection::Ltr)
            .strut_style(strut),
        100.,
    ))
    .into()
}

fn strut_rich(force: bool) -> Widget {
    let (second_size, third_size, height) = if force {
        (9., 27., 100.)
    } else {
        (5., 25., 150.)
    };
    let blue = Color::rgba(0, 0, 255, 255);
    let span = TextSpan::new("Hello\n")
        .style(style().font_size(30.).color(RED))
        .child(TextSpan::new("Second line!\n").style(style().font_size(second_size).color(blue)))
        .child(
            TextSpan::new("Third line!\n").style(style().font_size(third_size).color(Color::WHITE)),
        );
    let strut = StrutStyle::new()
        .font_family(FAMILY)
        .font_size(14.)
        .height(1.1);
    let strut = if force {
        strut.force_strut_height(true)
    } else {
        strut.leading(0.1)
    };
    Center::new(pane(
        Widget::from(
            Text::rich(span)
                .text_direction(TextDirection::Ltr)
                .strut_style(strut),
        )
        .with_key(RICH_STRUT_TEXT),
        height,
    ))
    .into()
}

fn fade() -> Widget {
    let label = Text::new("Pp PPp PPPp PPPPp PPPPpp PPPPppp PPPPppppp ")
        .style(style().color(Color::BLACK))
        .text_direction(TextDirection::Ltr)
        .max_lines(Some(3))
        .overflow(TextOverflow::Fade);
    let strip = SizedBox::new()
        .width(100.)
        .child(ColoredBox::new(Color::rgba(0, 0, 255, 255), label));
    let inner = SizedBox::new()
        .width(200.)
        .height(200.)
        .child(ColoredBox::new(GREEN, Center::new(strip)));
    Widget::from(RepaintBoundary::new(Center::new(inner))).with_key(BOUNDARY)
}

fn text_height_behavior() -> Widget {
    let long = "Hello\nLine 2\nLine 3";
    let make = |label, first, last| {
        Widget::from(
            Text::new(label)
                .style(style().height(Some(5.)).color(Color::WHITE))
                .text_direction(TextDirection::Ltr)
                .text_height_behavior(TextHeightBehavior::new(
                    first,
                    last,
                    TextLeadingDistribution::Proportional,
                )),
        )
    };
    Center::new(pane(
        Column::new([
            make(long, true, true),
            make(long, false, false),
            make("Hello", false, true),
        ]),
        700.,
    ))
    .into()
}

fn decorated(wavy: bool) -> Widget {
    let style = style()
        .font_size(25.)
        .color(Color::WHITE)
        .decoration(
            TextDecoration::UNDERLINE | TextDecoration::OVERLINE | TextDecoration::LINE_THROUGH,
        )
        .decoration_color(Color::rgba(0, 0, 255, 255));
    let style = if wavy {
        style
            .decoration_style(TextDecorationStyle::Wavy)
            .decoration_thickness(4.)
    } else {
        style.decoration_style(TextDecorationStyle::Dashed)
    };
    Center::new(pane_with_width(
        Text::new("Hello, wor!\nabcd.")
            .style(style)
            .text_direction(TextDirection::Rtl),
        300.,
        100.,
    ))
    .into()
}

fn foreground(gradient: bool, stroke: bool) -> Widget {
    let mut paint = Paint::new();
    if gradient {
        let stops = GradientStops::from_colors(&[RED, Color::rgba(0, 0, 255, 255)], None).unwrap();
        paint = paint.brush(LinearGradient::new(
            Offset::ZERO,
            Offset::new(50., 0.),
            stops,
        ));
    }
    if stroke {
        paint = paint.stroke().stroke_width(2.);
    }
    let text = Text::new("Hello")
        .text_direction(TextDirection::Ltr)
        .style(style().try_foreground_paint(paint).unwrap());
    Align::new(
        Alignment::TOP_LEFT,
        Widget::from(RepaintBoundary::new(text)).with_key(BOUNDARY),
    )
    .into()
}

#[test]
fn capture_original_text_goldens() {
    let Some(directory) = std::env::var_os("INCULAR_TEXT_CAPTURE_DIR").map(PathBuf::from) else {
        return;
    };
    let font = directory.join("FlutterTest-embedded.ttf");
    register_application_font_as(
        FAMILY,
        std::fs::read(font).expect("pinned embedded test face"),
    );
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = io.block_on(WgpuRenderer::new_headless()).unwrap();
    // flutter_tester substitutes its first test family (FlutterTest) for
    // unknown family names, including lowercase "ahem". Put the equivalent
    // locally registered fixture at the end of the original fallback list.
    let fallback_strut = StrutStyle {
        font_family_fallback: ["FakeFont 2", "EvilFont 3", "Nice Font 4", FAMILY]
            .map(FontFamily::named)
            .into(),
        ..StrutStyle::new().font_family("FakeFont 1").font_size(14.)
    };
    for (name, scene, height) in [
        ("Centered", centered("Hello"), 100),
        (
            "Centered.wrap",
            centered("Hello world how are you today"),
            100,
        ),
        ("Background", background(), 100),
        ("Foreground.gradient", foreground(true, false), 14),
        ("Foreground.stroke", foreground(false, true), 14),
        ("Foreground.stroke_and_gradient", foreground(true, true), 14),
        (
            "StrutDefault",
            strut_text("Hello\nLine 2\nLine 3", StrutStyle::new()),
            100,
        ),
        (
            "Strut.1",
            strut_text("Hello\nLine2\nLine3", StrutStyle::new().height(1.5)),
            100,
        ),
        (
            "Strut.2",
            strut_text(
                "Hello\nLine 2\nLine 3",
                StrutStyle::new().height(1.5).font_size(14.),
            ),
            100,
        ),
        ("Strut.3", strut_rich(false), 150),
        (
            "Strut.4",
            strut_text("Hello\nLine 2\nLine 3", fallback_strut),
            100,
        ),
        ("StrutForce.1", strut_rich(true), 100),
        ("Fade", fade(), 600),
        ("TextHeightBehavior.1", text_height_behavior(), 600),
        ("Decoration.1", decorated(false), 100),
        ("DecorationThickness.1", decorated(true), 100),
    ] {
        let mut tree = WidgetTree::new();
        tree.mount(scene).unwrap();
        tree.layout(Constraints::tight(Size::new(800., 600.)))
            .unwrap();
        if name == "Strut.3" {
            let text = tree.element_with_key(&RICH_STRUT_TEXT.into()).unwrap();
            let layout = tree.text_layout(tree.render_id(text).unwrap()).unwrap();
            let positions: Vec<_> = layout
                .lines
                .iter()
                .map(|line| (line.top, line.height, line.visible_advance))
                .collect();
            // The only enlarged line box is the 5 px run (30..47).
            // The first 30 px font is not a default minimum on later lines.
            assert_eq!(
                positions,
                [
                    (0., 30., 150.),
                    (30., 17., 60.),
                    (47., 25., 125.),
                    (72., 25., 125.),
                    (97., 25., 0.)
                ],
            );
        }
        tree.update_compositor(Instant::now()).unwrap();
        tree.try_paint().unwrap();
        let boundary = tree.element_with_key(&BOUNDARY.into()).unwrap();
        let capture = tree
            .record_repaint_boundary_for_image(boundary, 1.)
            .unwrap();
        let pixels = renderer.capture_layer_image(&capture).unwrap();
        if name.starts_with("Foreground") {
            assert_eq!((pixels.width, pixels.height), (70, 14));
            let sample = |x: usize, y: usize| &pixels.rgba8[(y * 70 + x) * 4..][..4];
            if name.contains("stroke") {
                assert_eq!(
                    sample(7, 7)[3],
                    0,
                    "the stroke leaves the glyph interior clear"
                );
                assert!(sample(14, 7)[3] > 200, "the glyph edge is stroked");
            } else {
                assert!(sample(7, 7)[0] > sample(7, 7)[2], "gradient start is red");
                assert!(
                    sample(51, 7)[2] > sample(51, 7)[0],
                    "gradient crosses glyph bounds"
                );
            }
        } else if name == "Fade" {
            assert_eq!((pixels.width, pixels.height), (800, height));
            let center = (300 * 800 + 449) * 4;
            assert_eq!(&pixels.rgba8[center..center + 4], &[0, 0, 255, 255]);
        } else {
            let width = if name.starts_with("Decoration") {
                300
            } else {
                200
            };
            assert_eq!((pixels.width, pixels.height), (width, height));
            assert_eq!(&pixels.rgba8[pixels.rgba8.len() - 4..], &[0, 255, 0, 255]);
        }
        assert!(
            pixels
                .rgba8
                .as_chunks::<4>()
                .0
                .iter()
                .any(|pixel| *pixel != [0, 255, 0, 255]),
            "non-vacuous text readback"
        );
        std::fs::write(directory.join(format!("incular.{name}.rgba")), pixels.rgba8).unwrap();
    }
}
