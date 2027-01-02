//! Canvas text must use the same shaped glyphs and paint order as Text.
use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Offset, Size};
use incular_rendering::{Canvas, DisplayList, PaintCommand};
use incular_text::{TextDecoration, TextPainter, TextPainterError, TextSpan, TextStyle};
use incular_widgets::{CanvasTextExt, CustomPaint, CustomPainter, Text, internal::WidgetTree};

const RED: Color = Color::rgba(230, 12, 25, 255);
const BLUE: Color = Color::rgba(10, 30, 210, 255);

fn span() -> TextSpan {
    TextSpan::new("שלום ")
        .style(TextStyle::default().color(RED).font_size(18.))
        .child(
            TextSpan::new("🙂 abc").style(
                TextStyle::default()
                    .color(BLUE)
                    .decoration(TextDecoration::UNDERLINE)
                    .decoration_color(BLUE),
            ),
        )
}

// Compare visible positions, not how either recorder factorizes its transforms.
// TextPainter compensates for aligning a shrink-wrapped paragraph inside max_width.
fn positioned_ink(list: &DisplayList) -> Vec<(incular_core::Transform, PaintCommand)> {
    let mut ink = Vec::new();
    let mut transform = incular_core::Transform::IDENTITY;
    let mut stack = Vec::new();
    for command in list.expanded().commands() {
        match command {
            PaintCommand::PushTransform { transform: local } => {
                stack.push(transform);
                transform = local.then(transform);
            }
            PaintCommand::PopTransform => transform = stack.pop().unwrap(),
            PaintCommand::Rect { .. } | PaintCommand::GlyphRun { .. } => {
                ink.push((transform, command.clone()));
            }
            _ => (),
        }
    }
    ink
}

fn near(a: Offset, b: Offset) {
    assert!(
        (a.x - b.x).abs() < 0.001 && (a.y - b.y).abs() < 0.001,
        "{a:?} differs from {b:?}"
    );
}

#[test]
fn rtl_emoji_span_colors_and_decoration_match_mounted_text() {
    let mut tree = WidgetTree::new();
    tree.mount(Text::rich(span()).text_direction(TextDirection::Rtl).into())
        .unwrap();
    tree.layout(Constraints::loose(Size::new(300., 100.)))
        .unwrap();
    let widget = positioned_ink(&tree.try_paint().unwrap());
    struct Label;
    impl CustomPainter for Label {
        fn paint(&self, size: Size) -> DisplayList {
            let mut canvas = Canvas::default();
            canvas
                .draw_text(span(), TextDirection::Rtl, size.width, Offset::ZERO)
                .unwrap();
            canvas.finish()
        }
        fn should_repaint(&self, _old: &Self) -> bool {
            false
        }
    }
    let mut custom = WidgetTree::new();
    let size = Size::new(300., 100.);
    custom
        .mount(CustomPaint::from_painter(size, Label).into())
        .unwrap();
    custom.layout(Constraints::loose(size)).unwrap();
    let drawn = positioned_ink(&custom.try_paint().unwrap());
    for color in [RED, BLUE] {
        assert!(
            drawn
                .iter()
                .any(|(_, cmd)| matches!(cmd, PaintCommand::GlyphRun{color:c,..} if *c == color))
        );
    }
    assert!(
        drawn
            .iter()
            .any(|(_, cmd)| matches!(cmd, PaintCommand::Rect { color: BLUE, .. }))
    );
    // Fonts, glyph IDs, positions, advances, clusters, run colors and decoration geometry.
    assert_eq!(drawn.len(), widget.len());
    for ((ta, a), (tb, b)) in drawn.iter().zip(&widget) {
        match (a, b) {
            (
                PaintCommand::GlyphRun { run: a, color: ca },
                PaintCommand::GlyphRun { run: b, color: cb },
            ) => {
                assert_eq!(
                    (ca, a.font.id(), a.font_size),
                    (cb, b.font.id(), b.font_size)
                );
                assert_eq!(a.glyphs.len(), b.glyphs.len());
                for (ga, gb) in a.glyphs.iter().zip(b.glyphs.iter()) {
                    assert_eq!(
                        (ga.id, ga.cluster, ga.advance),
                        (gb.id, gb.cluster, gb.advance)
                    );
                    near(
                        ta.transform_point(a.origin + ga.offset),
                        tb.transform_point(b.origin + gb.offset),
                    );
                }
            }
            (
                PaintCommand::Rect { rect: a, color: ca },
                PaintCommand::Rect { rect: b, color: cb },
            ) => {
                assert_eq!(ca, cb);
                let (a, b) = (ta.transform_rect_bbox(*a), tb.transform_rect_bbox(*b));
                near(a.origin, b.origin);
                near(
                    Offset::new(a.size.width, a.size.height),
                    Offset::new(b.size.width, b.size.height),
                );
            }
            _ => panic!("paragraph paint order changed"),
        }
    }
}

#[test]
fn retained_painter_honors_origin_and_preserves_canvas_state() {
    let mut painter = TextPainter::with_span(span(), TextDirection::Rtl);
    painter.set_text_align(incular_text::TextAlign::Center);
    painter.layout(0., 300.).unwrap();
    let paint_offset = painter.paint_offset().unwrap();
    assert_ne!(paint_offset, Offset::ZERO);
    let expected = incular_core::Transform::translation(Offset::new(12., 16.) + paint_offset);
    let mut canvas = Canvas::default();
    canvas.translate(9., 3.);
    let saved = canvas.current_transform();
    canvas
        .draw_text_painter(&painter, Offset::new(12., 16.))
        .unwrap();
    assert_eq!(canvas.current_transform(), saved);
    let list = canvas.try_finish().unwrap();
    assert!(list.commands().iter().any(
        |cmd| matches!(cmd, PaintCommand::PushTransform{transform} if *transform == expected)
    ));
}

#[test]
fn invalid_or_nonfinite_paints_emit_nothing() {
    let mut painter = TextPainter::with_span(span(), TextDirection::Rtl);
    let mut canvas = Canvas::default();
    assert_eq!(
        canvas.draw_text_painter(&painter, Offset::ZERO),
        Err(TextPainterError::PaintNeedsLayout)
    );
    assert_eq!(
        canvas.draw_text(span(), TextDirection::Ltr, -1., Offset::ZERO),
        Err(TextPainterError::InvalidWidth)
    );
    painter.layout(0., 200.).unwrap();
    canvas
        .draw_text_painter(&painter, Offset::new(f32::NAN, 0.))
        .unwrap();
    painter.dispose().unwrap();
    assert_eq!(
        canvas.draw_text_painter(&painter, Offset::ZERO),
        Err(TextPainterError::Disposed)
    );
    assert!(canvas.finish().commands().is_empty());
}

#[test]
fn styled_painter_relayout_picks_up_new_span_and_debug_boxes() {
    let mut painter = TextPainter::with_span(
        TextSpan::new("x").style(TextStyle::default().color(RED)),
        TextDirection::Ltr,
    );
    painter.layout(0., 200.).unwrap();
    let mut before = Canvas::default();
    before.draw_text_painter(&painter, Offset::ZERO).unwrap();
    assert!(
        before
            .finish()
            .commands()
            .iter()
            .any(|cmd| matches!(cmd, PaintCommand::GlyphRun { color: RED, .. }))
    );
    painter.set_text(Some(
        TextSpan::new("x").style(TextStyle::default().color(BLUE)),
    ));
    let mut after = Canvas::default();
    assert_eq!(
        after.draw_text_painter(&painter, Offset::ZERO),
        Err(TextPainterError::PaintNeedsLayout)
    );
    painter.layout(0., 200.).unwrap();
    painter.set_debug_paint_text_layout_boxes(true);
    after.draw_text_painter(&painter, Offset::ZERO).unwrap();
    let after = after.finish();
    let glyph = after
        .commands()
        .iter()
        .position(|cmd| matches!(cmd, PaintCommand::GlyphRun { color: BLUE, .. }))
        .unwrap();
    if cfg!(debug_assertions) {
        assert!(glyph > 0, "diagnostic box precedes the glyph");
    }
    assert!(
        !after
            .commands()
            .iter()
            .any(|cmd| matches!(cmd, PaintCommand::GlyphRun { color: RED, .. }))
    );
}
