use incular_config::{Alignment, Constraints, RuntimeEnvironment, TextDirection};
use incular_core::{Color, Offset, Rect, Size};
use incular_semantics::{Role, SemanticActionKind, SemanticNode};
use incular_text::{
    RichText, TextEngine, TextSpan, TextSpanGesture, TextSpanGestureKind, TextStyle, WidgetSpan,
};
use incular_widgets::{
    Center, ClipRect, ColoredBox, Directionality, MediaQuery, OverflowBox, RichParagraph, Row,
    Semantics, SizedBox, Text, Widget,
    internal::{Key, WidgetTree},
};

const FAMILY: &str = "FlutterTest widget span elision";

/// The view of `flutter_tester`: three physical pixels per logical pixel.
fn environment() -> RuntimeEnvironment {
    RuntimeEnvironment {
        scale_factor: 3.,
        ..Default::default()
    }
}

fn tree() -> WidgetTree {
    let mut engine = TextEngine::with_system_fonts(false);
    assert!(engine.register_font_bytes_as(FAMILY, incular_tests::fonts::flutter_test()));
    let mut tree = WidgetTree::with_text_engine(engine);
    tree.set_environment(environment());
    tree
}

fn base() -> TextStyle {
    TextStyle::default().font_family(FAMILY)
}

fn link(text: &str) -> TextSpan {
    TextSpan::new(text)
        .style(base().color(Color::BLACK))
        .recognizer(TextSpanGesture::new(TextSpanGestureKind::Tap, || {}))
}

fn mount(tree: &mut WidgetTree, content: impl Into<Widget>) {
    let content = Directionality::new(TextDirection::Ltr, content);
    tree.mount(MediaQuery::new(environment(), content).into())
        .unwrap();
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    tree.update_semantics();
}

fn parts(tree: &WidgetTree) -> (&SemanticNode, Vec<&SemanticNode>) {
    let graph = tree.semantics();
    let [root] = graph.roots() else {
        panic!("expected a single visible paragraph")
    };
    let root = graph.node(*root).unwrap();
    let children = root
        .children
        .iter()
        .map(|&child| graph.node(child).unwrap())
        .collect();
    (root, children)
}

fn compare(parts: &[&SemanticNode], expected: &[&str], link_index: usize) {
    assert_eq!(
        parts
            .iter()
            .filter_map(|part| part.label.as_deref())
            .collect::<Vec<_>>(),
        expected
    );
    assert_eq!(parts.len(), expected.len());
    for (index, part) in parts.iter().enumerate() {
        assert_eq!(part.role == Role::Link, index == link_index);
        assert_eq!(
            part.supports_action(SemanticActionKind::Activate),
            index == link_index
        );
        assert!(!part.state.hidden);
    }
}

#[test]
fn a_leading_empty_widget_span_cannot_displace_a_link() {
    let mut tree = tree();
    let span = TextSpan::new("")
        .style(base())
        .child(WidgetSpan::new(1))
        .child(link("HELLO"));
    let key = Key::from("paragraph");
    let rich = RichParagraph::new(RichText::new(span)).child(1, SizedBox::shrink());
    mount(&mut tree, Widget::from(rich).with_key(key.clone()));
    let (root, nodes) = parts(&tree);
    assert_eq!(
        root.bounds,
        Rect::from_origin_size(Offset::ZERO, Size::new(800., 600.))
    );
    compare(&nodes, &["HELLO"], 0);
    assert_eq!(
        nodes[0].bounds,
        Rect::from_origin_size(Offset::new(-4., -4.), Size::new(78., 22.))
    );
    // Flutter's root applies the view scale to these same logical rectangles.
    let paragraph = tree.element_with_key(&key).unwrap();
    assert_eq!(tree.paragraph_device_pixel_ratio(paragraph), Some(3.));
}

#[test]
fn a_missing_first_widget_semantics_does_not_reorder_the_following_children() {
    let mut tree = tree();
    let span = TextSpan::new("")
        .style(base())
        .child(WidgetSpan::new(1))
        .child(WidgetSpan::new(2))
        .child(link("HELLO"))
        .child(WidgetSpan::new(3));
    let rich = RichParagraph::new(RichText::new(span))
        .child(1, SizedBox::shrink())
        .child(2, Text::new("included").style(base()))
        .child(3, Text::new("included2").style(base()));
    mount(&mut tree, rich);
    compare(&parts(&tree).1, &["included", "HELLO", "included2"], 1);
}

#[test]
fn multiple_semantics_children_keep_the_same_inline_slot() {
    let mut tree = tree();
    let span = TextSpan::new("")
        .style(base())
        .child(WidgetSpan::new(1))
        .child(WidgetSpan::new(2))
        .child(link("HELLO"));
    let row = Row::new(
        ["foo", "bar"].map(|label| Semantics::new(Text::new(label).style(base())).container(true)),
    );
    let rich = RichParagraph::new(RichText::new(span))
        .child(1, SizedBox::shrink())
        .child(2, row);
    mount(&mut tree, rich);
    compare(&parts(&tree).1, &["foo", "bar", "HELLO"], 2);
}

#[test]
fn a_widget_span_entirely_outside_an_ancestor_clip_is_not_announced() {
    let mut tree = tree();
    let span = TextSpan::new("")
        .style(base())
        .child(WidgetSpan::new(1))
        .child(link("next WS is clipped"))
        .child(WidgetSpan::new(2));
    let rich = RichParagraph::new(RichText::new(span))
        .child(
            1,
            Semantics::new(SizedBox::square(16.)).label("not clipped"),
        )
        .child(2, Semantics::new(SizedBox::square(16.)).label("clipped"));
    let overflow = OverflowBox::new(rich)
        .alignment(Alignment::TOP_LEFT)
        .max_width(f32::INFINITY);
    let color = ColoredBox::new(Color::rgba(0, 255, 0, 255), overflow);
    mount(
        &mut tree,
        Center::new(ClipRect::new(SizedBox::square(100.).child(color))),
    );
    compare(&parts(&tree).1, &["not clipped", "next WS is clipped"], 1);
    assert!(
        !tree
            .semantics()
            .iter()
            .any(|(_, node)| node.label.as_deref() == Some("clipped"))
    );
}
