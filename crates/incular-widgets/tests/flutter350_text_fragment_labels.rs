use incular_config::{Constraints, TextDirection};
use incular_core::Size;
use incular_semantics::{Role, SemanticActionKind, SemanticNode};
use incular_text::{RichText, TextSpan, TextSpanGesture, TextSpanGestureKind};
use incular_widgets::{Directionality, SizedBox, Text, Widget, internal::WidgetTree};

fn link(text: &str) -> TextSpan {
    TextSpan::new(text).recognizer(TextSpanGesture::new(TextSpanGestureKind::Tap, || {}))
}

fn mount(widget: impl Into<Widget>) -> WidgetTree {
    let mut tree = WidgetTree::new();
    tree.mount(widget.into()).unwrap();
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    tree.update_semantics();
    tree
}

fn pieces(tree: &WidgetTree) -> Vec<&SemanticNode> {
    let graph = tree.semantics();
    let [root] = graph.roots() else {
        panic!("expected one paragraph root");
    };
    let root = graph.node(*root).unwrap();
    assert!(root.label.is_none());
    root.children
        .iter()
        .map(|&id| {
            let child = graph.node(id).unwrap();
            assert_eq!(child.state.text_direction, Some(TextDirection::Ltr));
            child
        })
        .collect()
}

fn compare(pieces: &[&SemanticNode], expected: &[&str], link: usize) {
    assert_eq!(
        pieces
            .iter()
            .map(|node| node.label.as_deref().unwrap_or_default())
            .collect::<Vec<_>>(),
        expected
    );
    for (index, piece) in pieces.iter().enumerate() {
        assert_eq!(piece.role == Role::Link, index == link);
        assert_eq!(
            piece.supports_action(SemanticActionKind::Activate),
            index == link
        );
    }
}

#[test]
fn shorter_semantic_label_does_not_eat_adjacent_link_geometry() {
    let span = TextSpan::new("")
        .child(TextSpan::new("Some Text").semantics_label(""))
        .child(link("Clickable"));
    let tree = mount(Directionality::new(TextDirection::Ltr, RichText::new(span)));
    let nodes = pieces(&tree);
    compare(&nodes, &["", "Clickable"], 1);
    assert!(nodes[0].bounds.origin.x < nodes[1].bounds.origin.x);
}

#[test]
fn normal_texts_merge_but_do_not_cross_a_link_node() {
    let span = TextSpan::new("")
        .child(TextSpan::new("hello "))
        .child(link("world"))
        .child(TextSpan::new(" this is a "))
        .child(TextSpan::new("cat-astrophe"));
    let tree = mount(Text::rich(span).text_direction(TextDirection::Ltr));
    compare(
        &pieces(&tree),
        &["hello ", "world", " this is a cat-astrophe"],
        1,
    );
}

#[test]
fn label_alias_keeps_literal_span_positions_and_link_boundary() {
    let span = TextSpan::new("")
        .child(TextSpan::new("hello "))
        .child(link("world"))
        .child(TextSpan::new(" this is a "))
        .child(TextSpan::new("cat-astrophe").semantics_label("regrettable event"));
    let tree = mount(Text::rich(span).text_direction(TextDirection::Ltr));
    compare(
        &pieces(&tree),
        &["hello ", "world", " this is a regrettable event"],
        1,
    );
}

#[test]
fn blank_lines_still_contribute_a_semantic_fragment_before_a_link() {
    const BLANK: &str = "\n\n\n\n\n\n\n\n\n\n\n\n\n\n\n\n\n";
    let span = TextSpan::new("")
        .child(TextSpan::new(BLANK))
        .child(link("world"));
    let tree = mount(
        SizedBox::new()
            .height(10.)
            .child(Text::rich(span).text_direction(TextDirection::Ltr)),
    );
    compare(&pieces(&tree), &[BLANK, "world"], 1);
}

#[test]
fn hard_line_breaks_keep_the_pinned_zero_width_accessibility_geometry() {
    use incular_core::{Offset, Rect};
    use incular_text::{TextEngine, TextStyle};
    use incular_widgets::{Center, internal::Key};
    let Some(font) = std::env::var_os("INCULAR_FLUTTER_TEST_FONT_PATH") else {
        return;
    };
    let mut engine = TextEngine::with_system_fonts(false);
    assert!(engine.register_font_bytes_as("FlutterTest", std::fs::read(font).unwrap()));
    let style = TextStyle::default()
        .font_family("FlutterTest")
        .font_size(14.);
    let mut tree = WidgetTree::with_text_engine(engine);
    let key = Key::from("measurement paragraph");
    for (source, direction, left, width) in [
        ("\n\n", TextDirection::Ltr, -4., 8.),
        ("\n\n", TextDirection::Rtl, 66., 8.),
        ("onscreen\n\n", TextDirection::Ltr, -4., 120.),
    ] {
        let span = TextSpan::new(source).child(link("world"));
        let widget = Widget::from(
            Text::rich(span)
                .style(style.clone())
                .text_direction(direction),
        )
        .with_key(key.clone());
        tree.mount(Center::new(widget).into()).unwrap();
        tree.layout(Constraints::tight(Size::new(800., 600.)))
            .unwrap();
        tree.update_semantics();
        let paragraph = tree.element_with_key(&key).unwrap();
        let origin = tree.element_bounds(paragraph).unwrap().origin;
        let (_, part) = tree
            .semantics()
            .iter()
            .find(|(_, node)| node.label.as_deref() == Some(source))
            .unwrap();
        assert_eq!(
            part.bounds,
            Rect::from_origin_size(origin + Offset::new(left, -4.), Size::new(width, 36.)),
            "{source:?} {direction:?}"
        );
    }
}
