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
    assert!(frame.expanded().commands().iter().any(|op| matches!(op,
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
            .expanded()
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
    assert!(
        tree.paint()
            .expanded()
            .commands()
            .iter()
            .all(|op| !matches!(
                op,
                PaintCommand::PushClip { .. } | PaintCommand::PushShaderMask { .. }
            ))
    );
}

#[test]
fn rich_text_widget_inherits_default_size_and_keeps_span_styles() {
    use incular_text::{FontStyle, FontWeight};
    let mut tree = WidgetTree::new();
    let key = Key::from("rich default style");
    let span = TextSpan::new("Hello")
        .child(TextSpan::new(" beautiful ").style(TextStyle::default().italic()))
        .child(TextSpan::new("world").style(TextStyle::default().bold()));
    let child =
        Widget::from(Text::rich(span).text_direction(TextDirection::Ltr)).with_key(key.clone());
    tree.mount(DefaultTextStyle::new(TextStyle::default().font_size(20.), child).into())
        .unwrap();
    tree.layout(viewport()).unwrap();
    let RenderKind::Text {
        style,
        spans: Some(spans),
        ..
    } = render(&tree, &key)
    else {
        panic!("expected Text.rich")
    };
    assert_eq!(style.size, 20.);
    assert_eq!(
        spans
            .iter()
            .map(|run| (
                run.text.as_str(),
                run.style.size,
                run.style.style,
                run.style.weight
            ))
            .collect::<Vec<_>>(),
        [
            ("Hello", 20., FontStyle::Normal, FontWeight::NORMAL),
            (" beautiful ", 20., FontStyle::Italic, FontWeight::NORMAL),
            ("world", 20., FontStyle::Normal, FontWeight::BOLD)
        ]
    );
    let frame = tree.paint();
    let runs: Vec<_> = frame
        .expanded()
        .commands()
        .iter()
        .filter_map(|op| match op {
            PaintCommand::GlyphRun { run, .. } => Some(run.font_size),
            _ => None,
        })
        .collect();
    assert!(runs.len() >= 3 && runs.iter().all(|size| *size == 20.));
}

#[test]
fn rich_text_widget_applies_media_spacing_to_style_and_strut_until_removed() {
    use incular_text::LineHeight;
    let mut tree = WidgetTree::new();
    let key = Key::from("styled Hello");
    let leaf = Widget::from(
        Text::rich(TextSpan::new("Hello"))
            .text_direction(TextDirection::Ltr)
            .strut_style(StrutStyle {
                height: Some(0.9),
                ..Default::default()
            }),
    )
    .with_key(key.clone());
    let child = Widget::from(Center::new(leaf));
    let data = RuntimeEnvironment {
        line_height_scale_factor_override: Some(2.),
        letter_spacing_override: Some(2.),
        word_spacing_override: Some(2.),
        ..Default::default()
    };
    for (root, override_height, expected_strut_height) in [
        (MediaQuery::new(data, child.clone()).into(), Some(2.), 2.),
        (child, None, 0.9),
    ] {
        tree.mount(root).unwrap();
        tree.layout(viewport()).unwrap();
        let RenderKind::Text {
            style,
            spans: Some(spans),
            strut: Some(strut),
            ..
        } = render(&tree, &key)
        else {
            panic!("expected Text.rich and its explicit strut")
        };
        for run in [style.as_ref(), &spans[0].style] {
            assert_eq!(run.line_height, override_height.map(LineHeight::Multiplier));
            assert_eq!(
                run.has_explicit_letter_spacing
                    .then_some(run.letter_spacing),
                override_height
            );
            assert_eq!(run.word_spacing, override_height);
        }
        assert_eq!(strut.height, Some(expected_strut_height));
    }
}

#[test]
fn rich_text_ellipsis_disposes_no_widget_but_skips_its_paint_and_hit() {
    use incular_core::{Matrix4, Offset};
    use incular_text::{TextEngine, WidgetSpan};
    let Some(path) = std::env::var_os("INCULAR_FLUTTER_TEST_FONT_PATH") else {
        return;
    };
    let mut engine = TextEngine::with_system_fonts(false);
    assert!(engine.register_font_bytes_as("FlutterTest", std::fs::read(path).unwrap()));
    let style = TextStyle::default().font_family("FlutterTest");
    let widget_key = Key::from("widget should be truncated");
    let red = Color::rgba(255, 0, 0, 255);
    let inline = RichParagraph::new(RichText::new(
        TextSpan::new("widget should be truncated").style(style.clone().color(red)),
    ))
    .text_direction(TextDirection::Rtl);
    let child = SizedBox::new()
        .width(20.)
        .height(40.)
        .child(Widget::from(inline).with_key(widget_key.clone()));
    let inline_box_key = Key::from("inline box");
    let key = Key::from("paragraph");
    let span = TextSpan::new("")
        .child(TextSpan::new(
            "a very very very very very very very very very very long line",
        ))
        .child(WidgetSpan::new(7));
    let ui = Text::rich(span)
        .style(style)
        .text_direction(TextDirection::Ltr)
        .max_lines(Some(1))
        .overflow(TextOverflow::Ellipsis)
        .inline_child(7, Widget::from(child).with_key(inline_box_key.clone()));
    let mut tree = WidgetTree::with_text_engine(engine);
    tree.mount(Widget::from(ui).with_key(key.clone())).unwrap();
    tree.layout(viewport()).unwrap();
    let widget = tree.element_with_key(&widget_key).unwrap();
    let text = tree.element_with_key(&key).unwrap();
    assert_eq!(tree.element_layout_size(widget), Some(Size::new(20., 40.)));
    assert_eq!(tree.element_bounds(widget), None);
    let inline_box = tree.element_with_key(&inline_box_key).unwrap();
    let destination = tree.element_address(text);
    let inline_address = tree.element_address(inline_box);
    let parent_render = tree.render_id(text).unwrap();
    let span = tree.children(text).unwrap()[0];
    let box_render = tree.render_id(span).unwrap();
    let mut direct = Matrix4::translation(10., 20., 0.);
    assert!(tree.apply_child_paint_transform(parent_render, box_render, &mut direct));
    assert_eq!(direct, Matrix4::ZERO);
    assert_eq!(
        tree.element_paint_matrix_to(widget, inline_address)
            .unwrap(),
        Matrix4::IDENTITY,
    );
    assert_eq!(
        tree.element_paint_matrix_to(text, inline_address).unwrap(),
        Matrix4::ZERO
    );
    assert_eq!(
        tree.element_global_to_local(widget, Offset::new(20., 30.), None)
            .unwrap(),
        Offset::ZERO,
    );
    assert_eq!(
        tree.element_paint_matrix_to(widget, destination).unwrap(),
        Matrix4::ZERO
    );
    assert_eq!(
        tree.element_paint_matrix_to(widget, None).unwrap(),
        Matrix4::ZERO
    );
    let hidden = tree
        .element_local_to_global(widget, Offset::ZERO, None)
        .unwrap();
    assert!(hidden.x.is_nan() && hidden.y.is_nan(), "{hidden:?}");
    let frame = tree.paint();
    assert!(
        frame
            .expanded()
            .commands()
            .iter()
            .any(|op| matches!(op, PaintCommand::GlyphRun { .. }))
    );
    assert!(
        frame
            .expanded()
            .commands()
            .iter()
            .all(|op| !matches!(op, PaintCommand::GlyphRun { color, .. } if *color == red))
    );
    for point in [Offset::new(400., 300.), Offset::new(3., 3.)] {
        assert_eq!(tree.hit_test(point), tree.render_id(text));
    }

    tree.layout(Constraints::tight(Size::new(2000., 600.)))
        .unwrap();
    assert_eq!(tree.element_with_key(&widget_key), Some(widget));
    let mut direct = Matrix4::IDENTITY;
    assert!(tree.apply_child_paint_transform(parent_render, box_render, &mut direct));
    assert_ne!(direct, Matrix4::ZERO);
    let shown = tree
        .element_local_to_global(widget, Offset::ZERO, None)
        .unwrap();
    assert!(shown.x > 400. && shown.y.is_finite(), "{shown:?}");
    let placed_bounds = tree.element_bounds(widget).expect("visible paint bounds");
    assert_eq!(placed_bounds.origin, shown);
    assert_eq!(placed_bounds.size, Size::new(20., 40.));
    assert!(
        tree.paint()
            .commands()
            .iter()
            .any(|op| { matches!(op, PaintCommand::GlyphRun { color, .. } if *color == red) })
    );
    tree.layout(viewport()).unwrap();
    assert_eq!(tree.element_with_key(&widget_key), Some(widget));
    assert_eq!(tree.element_layout_size(widget), Some(Size::new(20., 40.)));
    assert_eq!(tree.element_bounds(widget), None);
    assert_eq!(
        tree.element_paint_matrix_to(widget, None).unwrap(),
        Matrix4::ZERO
    );
}
