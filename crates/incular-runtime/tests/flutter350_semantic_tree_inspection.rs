//! Read the actual retained semantics, including the last sibling and optional attributes.
use incular_config::{Constraints, TextDirection};
use incular_core::{Offset, Rect, Size};
use incular_runtime::Runtime;
use incular_semantics::{AttributedString, SemanticActionKind, StringAttribute};
use incular_text::{RichText, TextSpan, TextSpanGesture, TextSpanGestureKind};
use incular_widgets::{RichParagraph, Semantics, SizedBox, Widget};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};

fn mounted(child: impl Into<Widget>) -> Runtime {
    let mut runtime = Runtime::new(child.into()).unwrap();
    runtime.set_platform_semantics_enabled(true);
    runtime.run_frame(Constraints::tight(VIEW)).unwrap();
    runtime
}

#[test]
fn the_last_literal_fragment_has_its_own_label_direction_and_action() {
    let text = RichText::new(TextSpan::empty().child(TextSpan::new("hello")).child(
        TextSpan::new("world").recognizer(TextSpanGesture::new(TextSpanGestureKind::Tap, || {})),
    ))
    .max_lines(Some(1));
    let runtime = mounted(RichParagraph::new(text).text_direction(TextDirection::Ltr));
    let graph = runtime.tree().semantics();
    let [root] = graph.roots() else {
        panic!("one paragraph")
    };
    let node = graph.node(*root).unwrap();
    let [first, last] = node.children.as_slice() else {
        panic!("two literal ranges")
    };
    let (first, last) = (graph.node(*first).unwrap(), graph.node(*last).unwrap());
    assert_eq!(first.label.as_deref(), Some("hello"));
    assert_eq!(first.state.text_direction, Some(TextDirection::Ltr));
    assert!(first.actions.is_empty());
    assert_eq!(last.label.as_deref(), Some("world"));
    assert_eq!(last.state.text_direction, Some(TextDirection::Ltr));
    assert_eq!(last.actions, [SemanticActionKind::Activate]);
}

#[test]
fn selected_state_distinguishes_true_false_and_omitted_under_a_container() {
    for selected in [Some(true), Some(false), None] {
        let child = Semantics::new(SizedBox::expand())
            .label("test1")
            .text_direction(TextDirection::Ltr);
        let child = selected.map_or(child.clone(), |value| child.selected(value));
        let runtime = mounted(Semantics::new(child).container(true));
        let graph = runtime.tree().semantics();
        let matches: Vec<_> = graph
            .iter()
            .map(|(_, node)| node)
            .filter(|node| node.label.as_deref() == Some("test1"))
            .collect();
        let [node] = matches.as_slice() else {
            panic!(
                "expected one labeled node, got {}",
                runtime.tree().semantics_debug_dump()
            )
        };
        assert_eq!(node.bounds, Rect::from_origin_size(Offset::ZERO, VIEW));
        assert_eq!(node.state.has_selected_state, selected.is_some());
        assert_eq!(node.state.selected, selected.unwrap_or_default());
    }
}

#[test]
fn actual_controlled_identifiers_are_exposed_in_the_retained_graph() {
    let runtime = mounted(
        Semantics::new(SizedBox::expand())
            .container(true)
            .controls_nodes(["actual"]),
    );
    let graph = runtime.tree().semantics();
    let [root] = graph.roots() else {
        panic!("one node declaring its relationships")
    };
    let node = graph.node(*root).unwrap();
    let controls = node.state.controls_nodes.as_deref().unwrap();
    assert_eq!(controls, ["actual"]);
    assert_ne!(controls, ["expected"]);
}

#[test]
fn equal_spoken_labels_with_different_locales_are_not_the_same_semantic_value() {
    let attributed = |locale| {
        AttributedString::try_with_attributes("label", [StringAttribute::locale(0..5, locale)])
            .unwrap()
    };
    let runtime = mounted(
        Semantics::new(SizedBox::expand())
            .container(true)
            .text_direction(TextDirection::Ltr)
            .attributed_label(attributed("en")),
    );
    let graph = runtime.tree().semantics();
    let [root] = graph.roots() else {
        panic!("one attributed node")
    };
    let node = graph.node(*root).unwrap();
    let actual = AttributedString::try_with_attributes(
        node.label.as_ref().unwrap(),
        node.state.text_attributes.as_ref().unwrap().label.clone(),
    )
    .unwrap();
    assert_eq!(actual, attributed("en"));
    assert_ne!(actual, attributed("es"));
}

#[test]
fn textual_bounds_and_their_numeric_projection_can_be_matched_independently() {
    let runtime = mounted(
        Semantics::new(SizedBox::expand())
            .container(true)
            .text_direction(TextDirection::Ltr)
            .value("5")
            .min_value("0")
            .max_value("10"),
    );
    let graph = runtime.tree().semantics();
    let [root] = graph.roots() else {
        panic!("one bounded semantic node")
    };
    let node = graph.node(*root).unwrap();
    let bounds = node.state.value_bounds_text.as_ref().unwrap();
    assert_eq!(node.value.as_deref(), Some("5"));
    assert_eq!(bounds.min.as_deref(), Some("0"));
    assert_eq!(bounds.max.as_deref(), Some("10"));
    assert_eq!(node.state.numeric_min, Some(0.));
    assert_eq!(node.state.numeric_max, Some(10.));
}

#[test]
fn an_attributed_phrase_without_ranges_retains_its_text_in_each_field() {
    let runtime = mounted(
        Semantics::new(SizedBox::expand())
            .container(true)
            .text_direction(TextDirection::Ltr)
            .attributed_label(AttributedString::new("label"))
            .attributed_value(AttributedString::new("value"))
            .attributed_hint(AttributedString::new("hint")),
    );
    let graph = runtime.tree().semantics();
    let [root] = graph.roots() else {
        panic!("one attributed semantic node")
    };
    let node = graph.node(*root).unwrap();
    for (actual, expected) in [
        (&node.label, "label"),
        (&node.value, "value"),
        (&node.description, "hint"),
    ] {
        assert_eq!(actual.as_deref(), Some(expected));
    }
    assert!(
        node.state
            .text_attributes
            .as_ref()
            .is_none_or(|attrs| attrs.is_empty())
    );
}
