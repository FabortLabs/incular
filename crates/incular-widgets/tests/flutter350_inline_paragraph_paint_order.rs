use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Offset, Rect, Size};
use incular_rendering::{DisplayList, PaintCommand};
use incular_text::{
    RichText, TextEngine, TextOverflow, TextSpan, TextStyle, WidgetSpan, WidgetSpanAlignment,
};
use incular_widgets::{
    CustomPaint, Directionality, GlobalKey, RichParagraph, Widget, internal::WidgetTree,
};

#[test]
fn overflowing_inline_paint_sits_above_glyphs_with_or_without_a_fade() {
    let Some(font) = std::env::var_os("INCULAR_FLUTTER_TEST_FONT_PATH") else {
        return;
    };
    const FONT: &str = "Pinned FlutterTest for inline paint order";
    let mut engine = TextEngine::with_system_fonts(false);
    assert!(engine.register_font_bytes_as(FONT, std::fs::read(font).unwrap()));
    let mut tree = WidgetTree::with_text_engine(engine);
    let paragraph_key = GlobalKey::new();
    let inline_key = GlobalKey::new();
    let marker = Color::from_argb32(0xffb93851);
    let build = |overflow| {
        let glyphs = TextSpan::new("A")
            .style(TextStyle::new().font_family(FONT).font_size(14.))
            .child(WidgetSpan::new(9).alignment(WidgetSpanAlignment::TextTop))
            .child(TextSpan::new("\nB\nC\nD"));
        let mut draw = DisplayList::new();
        draw.push(PaintCommand::Rect {
            rect: Rect::from_origin_size(Offset::new(-14., 0.), Size::new(24., 14.)),
            color: marker,
        });
        let painter =
            Widget::from(CustomPaint::new(Size::new(10., 14.), draw)).with_key(inline_key);
        let paragraph =
            RichParagraph::new(RichText::new(glyphs).max_lines(Some(3)).overflow(overflow))
                .child(9, painter);
        Widget::from(Directionality::new(
            TextDirection::Ltr,
            Widget::from(paragraph).with_key(paragraph_key),
        ))
    };
    let root = tree.mount(build(TextOverflow::Clip)).unwrap();
    let limits = Constraints::loose(Size::new(100., 600.));
    for overflow in [TextOverflow::Clip, TextOverflow::Fade] {
        tree.update(root, build(overflow)).unwrap();
        tree.layout(limits).unwrap();
        let paragraph = tree.element_with_key(&paragraph_key.into()).unwrap();
        let inline = tree.element_with_key(&inline_key.into()).unwrap();
        assert_eq!(
            tree.element_bounds(inline).unwrap().origin.x
                - tree.element_bounds(paragraph).unwrap().origin.x,
            14.,
            "the marker's -14px overflow reaches into the first glyph",
        );
        let frame = tree.paint();
        let commands = frame.commands();
        let glyphs = commands
            .iter()
            .rposition(|op| matches!(op, PaintCommand::GlyphRun { .. }))
            .unwrap();
        let child = commands
            .iter()
            .position(|op| matches!(op, PaintCommand::Rect { color, .. } if *color == marker))
            .unwrap();
        assert!(
            glyphs < child,
            "{overflow:?}: the real inline draw must cover the glyph"
        );
        if overflow == TextOverflow::Fade {
            let mask = commands
                .iter()
                .position(|op| matches!(op, PaintCommand::PushShaderMask { .. }))
                .unwrap();
            let end = commands
                .iter()
                .rposition(|op| matches!(op, PaintCommand::PopEffect))
                .unwrap();
            assert!(
                mask < glyphs && child < end,
                "both draws are under the same fade"
            );
        }
    }
}
