use std::time::{Duration, Instant};

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Size};
use incular_text::{
    FontWeight, TextAlign, TextHeightBehavior, TextOverflow, TextStyle, TextWidthBasis,
};
use incular_widgets::{
    AnimatedDefaultTextStyle, DefaultTextStyle, Text, Widget,
    internal::{Key, RenderKind, WidgetTree},
};

fn constraints() -> Constraints {
    Constraints::loose(Size::new(800., 600.))
}

fn hello(key: &Key) -> Widget {
    Widget::from(Text::new("Hello").text_direction(TextDirection::Ltr)).with_key(key.clone())
}

#[derive(Debug, PartialEq)]
struct Paragraph {
    style: TextStyle,
    align: TextAlign,
    wrap: bool,
    overflow: TextOverflow,
    lines: Option<usize>,
    width: TextWidthBasis,
    height: TextHeightBehavior,
}

fn paragraph(tree: &WidgetTree, key: &Key) -> Paragraph {
    let id = tree.element_with_key(key).unwrap();
    let Some(RenderKind::Text {
        style,
        align,
        width_policy,
        overflow,
        max_lines,
        height_behavior,
        ..
    }) = tree.render_object_kind(tree.render_id(id).unwrap())
    else {
        panic!("expected mounted Text");
    };
    Paragraph {
        style: (**style).clone(),
        align: *align,
        wrap: width_policy.soft_wrap(),
        overflow: *overflow,
        lines: *max_lines,
        width: width_policy.basis(),
        height: *height_behavior,
    }
}

fn first_style() -> TextStyle {
    TextStyle::default()
        .font_size(10.)
        .font_weight(FontWeight::W800)
        .line_height_multiplier(123.)
}

#[test]
fn default_text_style_changes_propagate_to_text() {
    let mut tree = WidgetTree::new();
    let key = Key::from("Hello");
    let style = first_style();
    let text = hello(&key);
    let root = tree
        .mount(DefaultTextStyle::new(style.clone(), text.clone()).into())
        .unwrap();
    tree.layout(constraints()).unwrap();
    let mounted = tree.element_with_key(&key);
    assert_eq!(paragraph(&tree, &key).style, style);
    tree.update(
        root,
        DefaultTextStyle::new(style.clone(), text)
            .text_align(TextAlign::Justify)
            .soft_wrap(false)
            .overflow(TextOverflow::Fade)
            .max_lines(3)
            .into(),
    )
    .unwrap();
    tree.layout(constraints()).unwrap();
    assert_eq!(tree.element_with_key(&key), mounted);
    let state = paragraph(&tree, &key);
    assert_eq!(
        (
            state.style,
            state.align,
            state.wrap,
            state.overflow,
            state.lines
        ),
        (
            style,
            TextAlign::Justify,
            false,
            TextOverflow::Fade,
            Some(3)
        )
    );
}

#[test]
fn animated_default_text_style_changes_propagate_to_text() {
    let mut tree = WidgetTree::new();
    let key = Key::from("Hello");
    let text = hello(&key);
    let first = first_style();
    let last = TextStyle::default()
        .font_size(20.)
        .font_weight(FontWeight::W200)
        .line_height_multiplier(1.);
    let duration = Duration::from_secs(1);
    let start = Instant::now();
    let root = tree
        .mount(AnimatedDefaultTextStyle::new(first.clone(), duration, text.clone()).into())
        .unwrap();
    let frame = |tree: &mut WidgetTree, elapsed| {
        tree.update_compositor(start + Duration::from_millis(elapsed))
            .unwrap();
        tree.layout(constraints()).unwrap();
        paragraph(tree, &key)
    };
    assert_eq!(
        frame(&mut tree, 0),
        Paragraph {
            style: first.clone(),
            align: TextAlign::Left,
            wrap: true,
            overflow: TextOverflow::Clip,
            lines: None,
            width: TextWidthBasis::Parent,
            height: TextHeightBehavior::default()
        }
    );
    let mounted = tree.element_with_key(&key);
    let height = TextHeightBehavior {
        apply_height_to_first_ascent: false,
        ..Default::default()
    };
    tree.update(
        root,
        AnimatedDefaultTextStyle::new(last.clone(), duration, text)
            .text_align(TextAlign::Justify)
            .soft_wrap(false)
            .overflow(TextOverflow::Fade)
            .max_lines(3)
            .text_width_basis(TextWidthBasis::LongestLine)
            .text_height_behavior(height)
            .into(),
    )
    .unwrap();
    let mut expected = Paragraph {
        style: first,
        align: TextAlign::Justify,
        wrap: false,
        overflow: TextOverflow::Fade,
        lines: Some(3),
        width: TextWidthBasis::LongestLine,
        height,
    };
    assert_eq!(frame(&mut tree, 0), expected);
    frame(&mut tree, 0);
    assert_eq!(frame(&mut tree, 500).style.size, 15.);
    expected.style = last;
    assert_eq!(frame(&mut tree, 1000), expected);
    assert_eq!(tree.element_with_key(&key), mounted);
}

#[test]
fn default_text_style_merge_replaces_explicit_arguments_and_tracks_ambient_fields() {
    let mut tree = WidgetTree::new();
    let key = Key::from("Text");
    let first_height = TextHeightBehavior {
        apply_height_to_first_ascent: false,
        ..Default::default()
    };
    let next_height = TextHeightBehavior {
        apply_height_to_last_descent: false,
        ..Default::default()
    };
    let red = Color::rgba(255, 0, 0, 255);
    let child = DefaultTextStyle::new(
        TextStyle::default()
            .color(red)
            .font_weight(FontWeight::BOLD),
        Widget::from(Text::new("Text").text_direction(TextDirection::Ltr)).with_key(key.clone()),
    )
    .text_align(TextAlign::Center)
    .soft_wrap(true)
    .overflow(TextOverflow::Fade)
    .max_lines(3)
    .text_width_basis(TextWidthBasis::Parent)
    .text_height_behavior(next_height)
    .merge();
    let ambient = |size| {
        DefaultTextStyle::new(
            TextStyle::default().color(Color::BLACK).font_size(size),
            child.clone(),
        )
        .text_align(TextAlign::Left)
        .soft_wrap(false)
        .overflow(TextOverflow::Ellipsis)
        .max_lines(2)
        .text_width_basis(TextWidthBasis::LongestLine)
        .text_height_behavior(first_height)
        .into()
    };
    let root = tree.mount(ambient(20.)).unwrap();
    tree.layout(constraints()).unwrap();
    let mut expected = Paragraph {
        style: TextStyle::default()
            .color(red)
            .font_weight(FontWeight::BOLD)
            .font_size(20.),
        align: TextAlign::Center,
        wrap: true,
        overflow: TextOverflow::Fade,
        lines: Some(3),
        width: TextWidthBasis::Parent,
        height: next_height,
    };
    assert_eq!(paragraph(&tree, &key), expected);
    tree.update(root, ambient(24.)).unwrap();
    tree.layout(constraints()).unwrap();
    expected.style = expected.style.font_size(24.);
    assert_eq!(paragraph(&tree, &key), expected);
}

fn pinned_engine() -> Option<(incular_text::TextEngine, TextStyle)> {
    let font = std::env::var_os("INCULAR_FLUTTER_TEST_FONT_PATH")?;
    let mut engine = incular_text::TextEngine::with_system_fonts(false);
    assert!(engine.register_font_bytes_as("FlutterTest", std::fs::read(font).unwrap()));
    Some((
        engine,
        TextStyle::default()
            .font_family("FlutterTest")
            .font_size(14.),
    ))
}

#[test]
fn text_width_basis_affects_the_width_of_a_text_widget() {
    let Some((engine, style)) = pinned_engine() else {
        return;
    };
    let mut tree = WidgetTree::with_text_engine(engine);
    let key = Key::from("laid-out paragraph");
    let source =
        "twowordsthateachtakeupmorethanhalfof alineoftextsothattheywrapwithlotsofextraspace";
    let scoping = |basis| -> Widget {
        incular_widgets::Center::new(
            DefaultTextStyle::new(
                style.clone(),
                Widget::from(Text::new(source).text_direction(TextDirection::Ltr))
                    .with_key(key.clone()),
            )
            .text_width_basis(basis),
        )
        .into()
    };
    let root = tree.mount(scoping(TextWidthBasis::Parent)).unwrap();
    for (basis, width) in [
        (TextWidthBasis::Parent, 800.),
        (TextWidthBasis::LongestLine, 630.),
    ] {
        tree.update(root, scoping(basis)).unwrap();
        tree.layout(Constraints::tight(Size::new(800., 600.)))
            .unwrap();
        let element = tree.element_with_key(&key).unwrap();
        assert_eq!(
            tree.element_layout_size(element),
            Some(Size::new(width, 28.))
        );
        assert_eq!(
            tree.element_bounds(element).unwrap().origin.x,
            (800. - width) * 0.5
        );
    }
}

#[test]
fn text_width_basis_with_text_align_still_obeys_parent_alignment() {
    use incular_widgets::{Center, Column, CrossAxisAlignment, Directionality, MainAxisSize};
    let Some((engine, style)) = pinned_engine() else {
        return;
    };
    let mut tree = WidgetTree::with_text_engine(engine);
    let column = Key::from("column");
    let labels = [
        (
            "LEFT ALIGNED, PARENT",
            TextAlign::Left,
            TextWidthBasis::Parent,
        ),
        (
            "RIGHT ALIGNED, PARENT",
            TextAlign::Right,
            TextWidthBasis::Parent,
        ),
        (
            "LEFT ALIGNED, LONGEST LINE",
            TextAlign::Left,
            TextWidthBasis::LongestLine,
        ),
        (
            "RIGHT ALIGNED, LONGEST LINE",
            TextAlign::Right,
            TextWidthBasis::LongestLine,
        ),
    ];
    let children = labels.map(|(label, align, basis)| {
        Widget::from(Text::new(label).align(align).text_width_basis(basis)).with_key(label)
    });
    let children = Column::new(children)
        .main_axis_size(MainAxisSize::Min)
        .cross_axis_alignment(CrossAxisAlignment::Start);
    let frame = Center::new(Widget::from(children).with_key(column.clone()));
    tree.mount(Directionality::new(TextDirection::Ltr, DefaultTextStyle::new(style, frame)).into())
        .unwrap();
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    let column_el = tree.element_with_key(&column).unwrap();
    let bounds = tree.element_bounds(column_el).unwrap();
    for (index, (label, _, _)) in labels.into_iter().enumerate() {
        let text_el = tree.element_with_key(&Key::from(label)).unwrap();
        let rect = tree.element_bounds(text_el).unwrap();
        assert_eq!(rect.origin.x, bounds.origin.x);
        if index == 3 {
            assert_eq!(rect.size.width, bounds.size.width);
        } else {
            assert!(rect.size.width < bounds.size.width);
        }
    }
}

#[test]
fn longest_line_confines_rtl_rich_paragraph_under_loose_constraints() {
    use incular_text::{RichText, TextRange, TextSpan};
    use incular_widgets::{Center, RichParagraph, SizedBox};
    let Some((engine, style)) = pinned_engine() else {
        return;
    };
    let mut tree = WidgetTree::with_text_engine(engine);
    let key = Key::from("RTL rich text");
    let source = "fwefwefwewfefewfwe fwfwfwefweabcdefghijklmnopqrstuvwxyz";
    let rich = RichParagraph::new(
        RichText::new(TextSpan::new(source).style(style))
            .text_width_basis(TextWidthBasis::LongestLine),
    )
    .text_direction(TextDirection::Rtl);
    let frame = Center::new(
        SizedBox::new()
            .width(400.)
            .child(Center::new(Widget::from(rich).with_key(key.clone()))),
    );
    tree.mount(frame.into()).unwrap();
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    let element = tree.element_with_key(&key).unwrap();
    let rect = tree.element_bounds(element).unwrap();
    assert!(rect.size.height >= 28.);
    let boxes = tree
        .paragraph_selection_boxes(element, TextRange::new(0, source.len()))
        .unwrap();
    assert!(boxes.len() >= 2);
    assert!(
        boxes
            .iter()
            .all(|b| b.rect.origin.x + b.rect.size.width < 400.)
    );
    // Use the actual positions and advances that go to the renderer.
    let painted = tree.paint();
    let lines: Vec<_> = painted
        .commands()
        .iter()
        .filter_map(|command| match command {
            incular_rendering::PaintCommand::GlyphRun { run, .. } => Some(run),
            _ => None,
        })
        .collect();
    assert!(lines.len() >= 2);
    for run in lines {
        assert!(
            run.glyphs
                .iter()
                .all(|glyph| run.origin.x + glyph.offset.x + glyph.advance < 400.)
        );
    }
}

#[test]
fn original_text_overflow_fixtures_clip_only_the_expected_paragraphs() {
    use incular_core::{Offset, Rect};
    use incular_rendering::{BlendMode, Brush, PaintCommand};
    use incular_widgets::{Center, Directionality, SizedBox};
    let Some((engine, style)) = pinned_engine() else {
        return;
    };
    let mut tree = WidgetTree::with_text_engine(engine);
    let key = Key::from("original text overflow");
    let describe = |text: &str, mode| -> Widget {
        Directionality::new(
            TextDirection::Ltr,
            Center::new(
                SizedBox::new().width(50.).height(50.).child(
                    Widget::from(Text::new(text).style(style.clone()).overflow(mode))
                        .with_key(key.clone()),
                ),
            ),
        )
        .into()
    };

    const SHORT: &str = "Hi";
    const LONG: &str = "a long long long long text, should be clip";
    let root = tree.mount(describe(SHORT, TextOverflow::Clip)).unwrap();
    let mut retained = None;
    for (source, mode, clips, masks) in [
        (SHORT, TextOverflow::Clip, false, false),
        (LONG, TextOverflow::Ellipsis, true, false),
        (SHORT, TextOverflow::Ellipsis, false, false),
        (LONG, TextOverflow::Fade, true, true),
        (SHORT, TextOverflow::Fade, false, false),
        (LONG, TextOverflow::Visible, false, false),
        (SHORT, TextOverflow::Visible, false, false),
    ] {
        tree.update(root, describe(source, mode)).unwrap();
        tree.layout(Constraints::tight(Size::new(800., 600.)))
            .unwrap();
        let paragraph = tree.element_with_key(&key).unwrap();
        assert_eq!(paragraph, *retained.get_or_insert(paragraph));
        assert_eq!(
            tree.element_layout_size(paragraph),
            Some(Size::new(50., 50.))
        );
        let bounds = tree.element_bounds(paragraph).unwrap();
        assert_eq!(bounds.origin, Offset::new(375., 275.));
        let frame = tree.paint();
        let commands = frame.commands();
        let clip_indices: Vec<_> = commands
            .iter()
            .enumerate()
            .filter_map(|(index, op)| match op {
                PaintCommand::PushClip { rect } => {
                    assert_eq!(
                        *rect,
                        Rect::from_origin_size(bounds.origin, Size::new(50., 50.))
                    );
                    Some(index)
                }
                _ => None,
            })
            .collect();
        let glyph_index = commands
            .iter()
            .position(|op| matches!(op, PaintCommand::GlyphRun { .. }))
            .unwrap();
        assert_eq!(
            clip_indices.len(),
            usize::from(clips),
            "{source:?} {mode:?}"
        );
        if let Some(&index) = clip_indices.first() {
            assert!(index < glyph_index);
            assert!(
                commands[glyph_index..]
                    .iter()
                    .any(|op| matches!(op, PaintCommand::PopClip))
            );
        }
        let gradients: Vec<_> = commands
            .iter()
            .filter_map(|op| match op {
                PaintCommand::PushShaderMask {
                    shader,
                    blend_mode,
                    mask_size,
                    ..
                } if let Brush::LinearGradient(gradient) = &**shader => {
                    Some((gradient, *blend_mode, *mask_size))
                }
                _ => None,
            })
            .collect();
        assert_eq!(gradients.len(), usize::from(masks), "{source:?} {mode:?}");
        if let Some((gradient, blend, size)) = gradients.first() {
            assert_eq!(*blend, BlendMode::Modulate);
            assert_eq!(*size, Size::new(50., 50.));
            assert_eq!(gradient.start, Offset::new(0., 43.));
            assert_eq!(gradient.end, Offset::new(0., 50.));
        }
    }
}

#[test]
fn longest_line_does_not_clip_unpainted_trailing_spaces() {
    use incular_rendering::PaintCommand;
    use incular_text::TextRange;
    use incular_widgets::{Center, SizedBox};
    let Some((engine, style)) = pinned_engine() else {
        return;
    };
    let mut tree = WidgetTree::with_text_engine(engine);
    let key = Key::from("longest line with trailing whitespace");
    let make = |direction| -> Widget {
        let text = Text::new("Hi   ")
            .style(style.clone())
            .text_direction(direction)
            .soft_wrap(false)
            .overflow(TextOverflow::Fade)
            .text_width_basis(TextWidthBasis::LongestLine);
        Center::new(
            SizedBox::new()
                .width(200.)
                .child(Center::new(Widget::from(text).with_key(key.clone()))),
        )
        .into()
    };
    let root = tree.mount(make(TextDirection::Ltr)).unwrap();
    for direction in [TextDirection::Ltr, TextDirection::Rtl] {
        tree.update(root, make(direction)).unwrap();
        tree.layout(Constraints::tight(Size::new(800., 600.)))
            .unwrap();
        let element = tree.element_with_key(&key).unwrap();
        assert_eq!(tree.element_layout_size(element), Some(Size::new(28., 14.)));
        let boxes = tree
            .paragraph_selection_boxes(element, TextRange::new(0, 2))
            .unwrap();
        assert_eq!(boxes.len(), 1);
        assert_eq!(boxes[0].rect.origin.x + boxes[0].rect.size.width, 28.);
        let frame = tree.paint();
        assert!(frame.commands().iter().all(|op| !matches!(
            op,
            PaintCommand::PushClip { .. } | PaintCommand::PushShaderMask { .. }
        )));
    }
}
