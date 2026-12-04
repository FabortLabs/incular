use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Offset, Size};
use incular_rendering::PaintCommand;
use incular_text::{TextAlign, TextEngine, TextRange, TextStyle};
use incular_widgets::{
    Center, Directionality, Opacity, Semantics, SizedBox, Text, Widget,
    internal::{Key, WidgetTree},
};

fn viewport() -> Constraints {
    Constraints::tight(Size::new(800., 600.))
}

#[test]
fn paragraph_selection_of_a_zero_length_range_is_empty() {
    let mut engine = TextEngine::new();
    let paragraph = engine.layout(
        "hello",
        &TextStyle::default(),
        Some(1000.),
        TextAlign::Start,
    );
    assert!(
        paragraph
            .tight_selection_boxes(TextRange::new(2, 2))
            .is_empty()
    );
    assert!(
        !paragraph
            .tight_selection_boxes(TextRange::new(1, 3))
            .is_empty()
    );
}

#[test]
fn color_change_and_zero_opacity_leave_unpainted_text_hittable() {
    let key = Key::from("Hello World");
    let make = |alpha, argb| -> Widget {
        let text = Text::new("Hello World")
            .text_direction(TextDirection::Ltr)
            .style(TextStyle::default().color(Color::from_argb32(argb)));
        Opacity::new(alpha, Widget::from(text).with_key(key.clone())).into()
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(make(1., 0xff123456)).unwrap();
    tree.layout(viewport()).unwrap();
    assert!(
        tree.paint()
            .expanded()
            .commands()
            .iter()
            .any(|op| matches!(op, PaintCommand::GlyphRun { .. }))
    );
    let text = tree.element_with_key(&key).unwrap();
    let render = tree.render_id(text).unwrap();
    let old_layout = tree.text_layout(render).unwrap() as *const incular_text::TextLayout;
    let letter = Offset::new(4., 4.);
    let position = tree.selectable_text_position_at(text, letter);
    assert!(position.is_some());

    tree.update(root, make(0., 0x87654321)).unwrap();
    assert_eq!(tree.render_needs_layout(render), Some(false));
    assert_eq!(tree.hit_test(Offset::new(400., 300.)), Some(render));
    assert_eq!(tree.selectable_text_position_at(text, letter), position);
    assert_eq!(
        tree.text_layout(render).unwrap() as *const incular_text::TextLayout,
        old_layout
    );
    tree.layout(viewport()).unwrap();
    assert!(
        tree.paint()
            .expanded()
            .commands()
            .iter()
            .all(|op| !matches!(op, PaintCommand::GlyphRun { .. }))
    );
}

#[test]
fn mounted_heading_preserves_spoken_label_direction_and_level() {
    let mut tree = WidgetTree::new();
    let make = |label: u8, level: u8| -> Widget {
        Semantics::new(
            Text::new(format!("Heading level {label}")).text_direction(TextDirection::Ltr),
        )
        .heading_level(level)
        .into()
    };
    let root = tree.mount(make(1, 1)).unwrap();
    for (label, heading) in (1..=6)
        .map(|label| (label, 1))
        .chain((2..=6).map(|level| (level, level)))
    {
        tree.update(root, make(label, heading)).unwrap();
        tree.layout(viewport()).unwrap();
        tree.update_semantics();
        let expected = format!("Heading level {label}");
        let graph = tree.semantics();
        let (_, node) = graph
            .iter()
            .find(|(_, node)| node.label.as_deref() == Some(expected.as_str()))
            .unwrap();
        assert_eq!(node.state.heading_level, Some(heading));
        assert_eq!(node.state.text_direction, Some(TextDirection::Ltr));
    }
}

#[test]
fn mounted_text_accepts_a_zero_size_box() {
    let mut tree = WidgetTree::new();
    let key = Key::from("X");
    let child = Widget::from(Text::new("X")).with_key(key.clone());
    tree.mount(
        Directionality::new(
            TextDirection::Ltr,
            Center::new(SizedBox::shrink().child(child)),
        )
        .into(),
    )
    .unwrap();
    tree.layout(viewport()).unwrap();
    let element = tree.element_with_key(&key).unwrap();
    assert_eq!(tree.element_layout_size(element), Some(Size::ZERO));
    let _ = tree.paint();
}

#[test]
fn longest_line_counts_the_drawn_soft_hyphen_without_changing_selection() {
    use incular_core::Rect;
    use incular_text::{Hyphens, TextWidthBasis};
    let Some(font) = std::env::var_os("INCULAR_FLUTTER_TEST_FONT_PATH") else {
        return;
    };
    let mut engine = TextEngine::with_system_fonts(false);
    assert!(engine.register_font_bytes_as("FlutterTest", std::fs::read(font).unwrap()));
    let style = TextStyle::default()
        .font_family("FlutterTest")
        .font_size(10.);
    let key = Key::from("soft hyphen paragraph");
    let make = |hyphens, align, direction| -> Widget {
        let widget = Widget::from(
            Text::new("abc\u{00ad}de")
                .style(style.clone())
                .text_direction(direction)
                .text_width_basis(TextWidthBasis::LongestLine)
                .align(align)
                .hyphens(hyphens),
        )
        .with_key(key.clone());
        Center::new(SizedBox::new().width(49.).child(Center::new(widget))).into()
    };
    let mut tree = WidgetTree::with_text_engine(engine);
    let root = tree
        .mount(make(Hyphens::Hidden, TextAlign::Left, TextDirection::Ltr))
        .unwrap();
    tree.layout(viewport()).unwrap();
    let id = tree.element_with_key(&key).unwrap();
    for (align, factor) in [
        (TextAlign::Left, 0.),
        (TextAlign::Center, 0.5),
        (TextAlign::Right, 1.),
    ] {
        for direction in [TextDirection::Ltr, TextDirection::Rtl] {
            for (mode, width, glyph_count) in [(Hyphens::Hidden, 30., 3), (Hyphens::Manual, 40., 4)]
            {
                tree.update(root, make(mode, align, direction)).unwrap();
                tree.layout(viewport()).unwrap();
                assert_eq!(tree.element_with_key(&key), Some(id));
                assert_eq!(tree.element_layout_size(id), Some(Size::new(width, 20.)));
                let layout = tree.text_layout(tree.render_id(id).unwrap()).unwrap();
                assert_eq!(layout.lines.len(), 2);
                assert_eq!(layout.lines[0].width, 30.);
                assert_eq!(
                    layout.lines[0]
                        .glyphs
                        .iter()
                        .filter(|glyph| glyph.advance > 0.)
                        .count(),
                    glyph_count
                );
                let boxes = |start, end| {
                    tree.paragraph_selection_boxes(id, TextRange::new(start, end))
                        .unwrap()
                };
                assert_eq!(
                    boxes(0, 3)[0].rect,
                    Rect::from_origin_size(Offset::ZERO, Size::new(30., 10.)),
                    "{direction:?} {align:?} {mode:?}"
                );
                assert_eq!(
                    boxes(5, 7)[0].rect,
                    Rect::from_origin_size(
                        Offset::new((width - 20.) * factor, 10.),
                        Size::new(20., 10.)
                    ),
                    "{direction:?} {align:?} {mode:?}"
                );
            }
        }
    }
}
