//! Native retained semantics for a visible or empty WidgetSpan.

use incular_config::{Alignment, Constraints, TextDirection};
use incular_core::Size;
use incular_semantics::{SemanticNodeId, SemanticsTree};
use incular_text::{RichText, TextSpan};
use incular_widgets::{
    Align, Directionality, RichParagraph, Semantics, SizedBox, Widget, WidgetSpan,
    internal::{Key, WidgetTree},
};

fn scene(size: f32) -> Widget {
    let text = TextSpan::new("")
        .child(TextSpan::new("A").semantics_identifier("leading"))
        .child(WidgetSpan::new(7))
        .child(TextSpan::new("C").semantics_identifier("trailing"));
    let inline = SizedBox::square(size).child(
        Semantics::new(SizedBox::expand())
            .label("inside")
            .container(true),
    );
    let paragraph = Widget::from(RichParagraph::new(RichText::new(text)).child(7, inline))
        .with_key(Key::from("paragraph"));
    Directionality::new(
        TextDirection::Ltr,
        Align::new(Alignment::TOP_LEFT, paragraph),
    )
    .into()
}

fn labels(tree: &SemanticsTree) -> Vec<(String, SemanticNodeId)> {
    fn visit(tree: &SemanticsTree, id: SemanticNodeId, out: &mut Vec<(String, SemanticNodeId)>) {
        let node = tree.node(id).unwrap();
        if let Some(label) = node.label.as_ref().filter(|label| !label.is_empty()) {
            out.push((label.clone(), id));
        }
        for &child in &node.children {
            visit(tree, child, out);
        }
    }
    let mut out = Vec::new();
    for &root in tree.roots() {
        visit(tree, root, &mut out);
    }
    out
}

#[test]
fn an_inline_semantics_child_is_hidden_only_while_its_placement_box_is_empty() {
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(18.)).unwrap();
    let view = Constraints::tight(Size::new(800., 600.));
    tree.layout(view).unwrap();
    tree.update_semantics();
    let initial = labels(tree.semantics());
    assert_eq!(
        initial
            .iter()
            .map(|(label, _)| label.as_str())
            .collect::<Vec<_>>(),
        ["A", "inside", "C"]
    );
    let a = initial[0].1;
    let c = initial[2].1;

    tree.update(root, scene(0.)).unwrap();
    tree.layout(view).unwrap();
    tree.update_semantics();
    assert_eq!(
        labels(tree.semantics()),
        [(String::from("A"), a), (String::from("C"), c)]
    );

    tree.update(root, scene(18.)).unwrap();
    tree.layout(view).unwrap();
    tree.update_semantics();
    let restored = labels(tree.semantics());
    assert_eq!(
        restored
            .iter()
            .map(|(label, _)| label.as_str())
            .collect::<Vec<_>>(),
        ["A", "inside", "C"]
    );
    assert_eq!((restored[0].1, restored[2].1), (a, c));
}

#[test]
fn a_text_span_without_a_retained_selection_box_is_not_exposed_for_accessibility() {
    let spans = TextSpan::new("")
        .child(TextSpan::new("B").semantics_identifier("b"))
        .child(TextSpan::new("C").semantics_identifier("c"))
        .child(TextSpan::new("\n"))
        .child(TextSpan::new("A").semantics_identifier("a"));
    let build = |lines| -> Widget {
        let paragraph = RichText::new(spans.clone()).max_lines(lines);
        Directionality::new(
            TextDirection::Ltr,
            Align::new(Alignment::TOP_LEFT, paragraph),
        )
        .into()
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(build(None)).unwrap();
    let view = Constraints::tight(Size::new(800., 600.));
    tree.layout(view).unwrap();
    tree.update_semantics();
    let visible_before = labels(tree.semantics());
    let expected: Vec<_> = visible_before
        .iter()
        .filter(|(label, _)| !label.trim().is_empty())
        .map(|(label, id)| (label.clone(), *id))
        .collect();
    assert_eq!(
        expected
            .iter()
            .map(|(label, _)| label.as_str())
            .collect::<Vec<_>>(),
        ["B", "C", "A"]
    );

    tree.update(root, build(Some(1))).unwrap();
    tree.layout(view).unwrap();
    tree.update_semantics();
    let now = labels(tree.semantics())
        .into_iter()
        .filter(|(label, _)| !label.trim().is_empty())
        .collect::<Vec<_>>();
    assert_eq!(now, expected[..2]);
}
