//! Flutter paint-versus-color precedence through retained glyph commands.

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Lerp, Size};
use incular_rendering::PaintCommand;
use incular_text::TextStyle;
use incular_widgets::{DefaultTextStyle, Text, Widget, internal::WidgetTree};

const RED: Color = Color::rgba(255, 0, 0, 255);
const BLUE: Color = Color::rgba(0, 0, 255, 255);

fn glyph_color(child: impl Into<Widget>) -> Color {
    let mut tree = WidgetTree::new();
    tree.mount(child.into()).unwrap();
    tree.layout(Constraints::loose(Size::new(600., 80.)))
        .unwrap();
    tree.paint()
        .expanded()
        .commands()
        .iter()
        .find_map(|cmd| match cmd {
            PaintCommand::GlyphRun { color, .. } => Some(*color),
            _ => None,
        })
        .expect("painted glyph color")
}

fn text(style: TextStyle) -> Text {
    Text::new("Foreground")
        .text_direction(TextDirection::Ltr)
        .style(style)
}

// painting/text_style_test.dart:506.
#[test]
fn foreground_beats_simple_color_when_merging_and_applying_styles() {
    let red = TextStyle::new().color(RED);
    let blue = TextStyle::new().color(BLUE);
    let red_paint = TextStyle::new().foreground(RED);
    let blue_paint = TextStyle::new().foreground(BLUE);
    for (style, outward) in [
        (red.merge(&blue), BLUE),
        (red_paint.merge(&blue_paint), BLUE),
        (red_paint.merge(&blue), RED),
        (blue.merge(&red_paint), RED),
        (
            red_paint.apply(Some(BLUE), None, None, None, None, None),
            RED,
        ),
        (red.apply(Some(BLUE), None, None, None, None, None), BLUE),
    ] {
        assert_eq!(glyph_color(text(style)), outward);
    }
}

#[test]
fn a_foreground_tween_selects_the_endpoint_at_half_instead_of_blending() {
    let red = TextStyle::new().color(RED);
    let blue = TextStyle::new().color(BLUE);
    let red_paint = TextStyle::new().foreground(RED);
    let blue_paint = TextStyle::new().foreground(BLUE);
    assert_eq!(
        glyph_color(text(red.lerp(&blue, 0.25))),
        RED.lerp(&BLUE, 0.25)
    );
    for start in [&red, &red_paint] {
        for (t, expected) in [(0.25, RED), (0.5, BLUE), (0.75, BLUE)] {
            let candidate = start.lerp(&blue_paint, t);
            assert_eq!(candidate.foreground, Some(expected));
            assert_eq!(glyph_color(text(candidate)), expected);
        }
    }
}

#[test]
fn an_applied_color_overrides_inherited_plain_color() {
    let overriding = TextStyle::new().apply(Some(BLUE), None, None, None, None, None);
    let scene = DefaultTextStyle::new(TextStyle::new().color(RED), text(overriding));
    assert_eq!(glyph_color(scene), BLUE);
}

#[test]
fn rich_spans_paint_their_own_explicit_foregrounds() {
    use incular_text::TextSpan;
    use incular_widgets::{Directionality, RichText};

    let span = TextSpan::new("").children([
        TextSpan::new("red").style(TextStyle::new().foreground(RED)),
        TextSpan::new("blue").style(TextStyle::new().foreground(BLUE)),
    ]);
    let mut tree = WidgetTree::new();
    tree.mount(Directionality::new(TextDirection::Ltr, RichText::new(span)).into())
        .unwrap();
    tree.layout(Constraints::loose(Size::new(600., 80.)))
        .unwrap();
    let colors: Vec<_> = tree
        .paint()
        .expanded()
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::GlyphRun { color, .. } => Some(*color),
            _ => None,
        })
        .collect();
    assert_eq!(colors, [RED, BLUE]);
}

#[test]
fn foreground_only_update_repaints_without_reshaping_or_replacing_text() {
    let mut tree = WidgetTree::new();
    let bounds = Constraints::loose(Size::new(600., 80.));
    let root = tree
        .mount(text(TextStyle::new().foreground(RED)).into())
        .unwrap();
    tree.layout(bounds).unwrap();
    let _ = tree.paint();
    let measured = tree.root_layout_size();
    let render = tree.render_id(root);
    let layouts = tree.diagnostics().layouts;
    tree.update(root, text(TextStyle::new().foreground(BLUE)).into())
        .unwrap();
    tree.layout(bounds).unwrap();
    let display = tree.paint();
    assert_eq!(tree.root_layout_size(), measured);
    assert_eq!(tree.render_id(root), render);
    assert_eq!(tree.diagnostics().layouts, layouts);
    assert!(display.expanded().commands().iter().any(|command| matches!(
        command, PaintCommand::GlyphRun { color, .. } if *color == BLUE
    )));
}

#[test]
fn a_uniform_inline_span_foreground_overrides_the_inherited_widget_style() {
    use incular_text::{TextForegroundBlend, TextSpan, WidgetSpan};
    use incular_widgets::SizedBox;

    let inherited = TextStyle::new().color(RED);
    for blend in [TextForegroundBlend::SrcOver, TextForegroundBlend::Clear] {
        let label = Text::rich(
            TextSpan::new("Uniform ")
                .style(TextStyle::new().foreground_with_blend(BLUE, blend))
                .child(WidgetSpan::new(1))
                .child(TextSpan::new("style")),
        )
        .inline_child(1, SizedBox::square(20.))
        .text_direction(TextDirection::Ltr);
        let mut tree = WidgetTree::new();
        tree.mount(DefaultTextStyle::new(inherited.clone(), label).into())
            .unwrap();
        tree.layout(Constraints::loose(Size::new(600., 80.)))
            .unwrap();
        let display = tree.try_paint().unwrap();
        let runs: Vec<_> = display
            .expanded()
            .commands()
            .iter()
            .filter_map(|cmd| match cmd {
                PaintCommand::GlyphRun { color, .. } => {
                    Some((Some(*color), TextForegroundBlend::SrcOver))
                }
                PaintCommand::ClearGlyphRun { .. } => Some((None, TextForegroundBlend::Clear)),
                _ => None,
            })
            .collect();
        assert!(!runs.is_empty());
        assert!(
            runs.iter().all(|&(color, mode)| {
                mode == blend && color == (blend == TextForegroundBlend::SrcOver).then_some(BLUE)
            }),
            "{blend:?}: {runs:?}"
        );
    }
}

#[test]
fn brush_foreground_preserves_paint_precedence_and_uses_one_paragraph_coordinate_space() {
    use incular_core::Offset;
    use incular_rendering::{BlendMode, Brush, GradientStops, LinearGradient, Paint};
    use incular_text::{TextForegroundPaintError, TextSpan};

    let gradient = LinearGradient::new(
        Offset::ZERO,
        Offset::new(50., 0.),
        GradientStops::from_colors(&[RED, BLUE], None).unwrap(),
    );
    let paint = Paint::new()
        .brush(gradient.clone())
        .stroke()
        .stroke_width(2.);
    let outline = TextStyle::new()
        .try_foreground_paint(paint.clone())
        .unwrap();
    assert_eq!(outline.get_text_style().foreground_paint, Some(&paint));
    assert_eq!(
        outline
            .merge(&TextStyle::new().color(BLUE))
            .foreground_paint
            .as_deref(),
        Some(&paint),
    );
    assert!(outline.clone().color(BLUE).foreground_paint.is_none());
    assert!(
        outline
            .lerp(&TextStyle::new().color(BLUE), 0.5)
            .foreground_paint
            .is_none()
    );
    assert_eq!(
        TextStyle::new()
            .try_foreground_paint(Paint::new().blend_mode(BlendMode::Multiply))
            .err(),
        Some(TextForegroundPaintError::UnsupportedBlendMode),
    );

    let label = Text::rich(
        TextSpan::new("Outlines")
            .style(outline)
            .child(TextSpan::new(" solid").style(TextStyle::new().foreground(BLUE))),
    )
    .text_direction(TextDirection::Ltr);
    let mut tree = WidgetTree::new();
    tree.mount(label.into()).unwrap();
    tree.layout(Constraints::loose(Size::new(600., 80.)))
        .unwrap();
    let display = tree.try_paint().unwrap();
    assert!(display.expanded().commands().iter().any(|cmd| matches!(cmd,
        PaintCommand::StrokePath { path, brush: Brush::LinearGradient(actual), stroke }
            if **actual == gradient && stroke.width == 2. && path.bounds().unwrap().size.width > 20.
    )));
    assert!(display.expanded().commands().iter().any(|cmd| matches!(cmd,
        PaintCommand::GlyphRun { color, .. } if *color == BLUE
    )));
}
