use incular_config::{Constraints, RuntimeEnvironment, TextDirection};
use incular_core::{Color, Size};
use incular_rendering::PaintCommand;
use incular_text::{RichText, StrutStyle, TextOverflow, TextSpan, TextStyle};
use incular_widgets::{
    Center, DefaultTextStyle, Directionality, MediaQuery, RichParagraph, SizedBox, Text, Widget,
    internal::{Key, RenderKind, WidgetTree},
};

fn viewport() -> Constraints {
    Constraints::tight(Size::new(800., 600.))
}

fn render<'a>(tree: &'a WidgetTree, key: &Key) -> &'a RenderKind {
    let leaf = tree.element_with_key(key).unwrap();
    tree.render_object_kind(tree.render_id(leaf).unwrap())
        .unwrap()
}

#[test]
fn raw_rich_text_ignores_media_spacing_and_the_default_text_style() {
    let mut tree = WidgetTree::new();
    let key = Key::from("Hello");
    let paragraph = RichParagraph::new(RichText::new(TextSpan::new("Hello")))
        .text_direction(TextDirection::Ltr)
        .strut_style(StrutStyle {
            height: Some(0.9),
            ..Default::default()
        });
    let data = RuntimeEnvironment {
        line_height_scale_factor_override: Some(2.),
        letter_spacing_override: Some(2.),
        word_spacing_override: Some(2.),
        text_scale: 1.5,
        ..Default::default()
    };
    let leaf = Widget::from(paragraph).with_key(key.clone());
    tree.mount(
        MediaQuery::new(
            data,
            Center::new(DefaultTextStyle::new(
                TextStyle::default()
                    .font_size(20.)
                    .color(Color::rgba(255, 0, 0, 255)),
                leaf,
            )),
        )
        .into(),
    )
    .unwrap();
    tree.layout(viewport()).unwrap();
    let RenderKind::Text {
        style,
        spans: Some(spans),
        strut: Some(strut),
        ..
    } = render(&tree, &key)
    else {
        panic!("expected raw RichText");
    };
    for run in [style.as_ref(), &spans[0].style] {
        assert_eq!(run.line_height, None);
        assert!(!run.has_explicit_letter_spacing);
        assert_eq!(run.word_spacing, None);
        assert_eq!(run.size, 14.);
        assert_eq!(run.color, TextStyle::default().color);
    }
    assert_eq!(strut.height, Some(0.9));
    let frame = tree.paint();
    assert!(frame.commands().iter().any(|op| matches!(op,
        PaintCommand::GlyphRun { run, color } if run.font_size == 14. && *color == TextStyle::default().color)));
}

#[test]
fn text_receives_package_qualified_font_families_from_default_style() {
    let mut tree = WidgetTree::new();
    let key = Key::from("foo");
    let style = TextStyle::default()
        .packaged_font_family("package_name", "fontFamily")
        .packaged_fallback_families("package_name", ["font", "family", "fallback"]);
    let leaf = Widget::from(Text::new("foo")).with_key(key.clone());
    tree.mount(
        Directionality::new(
            TextDirection::Ltr,
            DefaultTextStyle::new(style, Center::new(leaf)),
        )
        .into(),
    )
    .unwrap();
    tree.layout(viewport()).unwrap();
    let RenderKind::Text { style, .. } = render(&tree, &key) else {
        panic!("expected Text")
    };
    assert_eq!(style.family.name(), "packages/package_name/fontFamily");
    let names: Vec<_> = style
        .fallback_families
        .iter()
        .map(|family| family.name())
        .collect();
    assert_eq!(
        names,
        [
            "packages/package_name/font",
            "packages/package_name/family",
            "packages/package_name/fallback"
        ]
    );
}

#[test]
fn text_uses_style_overflow_before_the_inherited_paragraph_default() {
    let mut tree = WidgetTree::new();
    let key = Key::from("Hello World");
    let build = |explicit| -> Widget {
        let mut text = Text::new("Hello World")
            .text_direction(TextDirection::Ltr)
            .style(TextStyle::default().overflow(TextOverflow::Fade))
            .soft_wrap(false);
        if let Some(mode) = explicit {
            text = text.overflow(mode);
        }
        let leaf = Widget::from(text).with_key(key.clone());
        DefaultTextStyle::new(
            TextStyle::default(),
            Center::new(SizedBox::new().width(40.).height(30.).child(leaf)),
        )
        .overflow(TextOverflow::Ellipsis)
        .into()
    };
    let root = tree.mount(build(None)).unwrap();
    tree.layout(viewport()).unwrap();
    let RenderKind::Text {
        overflow, style, ..
    } = render(&tree, &key)
    else {
        panic!("expected Text")
    };
    assert_eq!(
        (style.overflow, *overflow),
        (Some(TextOverflow::Fade), TextOverflow::Fade)
    );
    assert!(
        tree.paint()
            .commands()
            .iter()
            .any(|op| matches!(op, PaintCommand::PushShaderMask { .. }))
    );
    tree.update(root, build(Some(TextOverflow::Visible)))
        .unwrap();
    tree.layout(viewport()).unwrap();
    let RenderKind::Text {
        overflow, style, ..
    } = render(&tree, &key)
    else {
        panic!("expected Text")
    };
    assert_eq!(
        (style.overflow, *overflow),
        (Some(TextOverflow::Fade), TextOverflow::Visible)
    );
    assert!(tree.paint().commands().iter().all(|op| !matches!(
        op,
        PaintCommand::PushClip { .. } | PaintCommand::PushShaderMask { .. }
    )));
}
