//! Retained boundary changes and descendant-only semantic property updates.
use incular_config::{Constraints, TextDirection};
use incular_core::Size;
use incular_semantics::{SemanticActionKind, SemanticNodeId, SemanticsTree};
use incular_widgets::{
    Column, Directionality, ExcludeSemantics, Semantics, Widget, internal::WidgetTree,
};

fn update(tree: &mut WidgetTree) {
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    tree.try_update_semantics().unwrap();
}

fn singleton(nodes: &[SemanticNodeId]) -> SemanticNodeId {
    let &[only] = nodes else {
        panic!("expected one semantic node, got {nodes:?}")
    };
    only
}

fn action_chain(graph: &SemanticsTree, label: &str) -> [SemanticNodeId; 3] {
    let top = singleton(graph.roots());
    let middle = singleton(&graph.node(top).unwrap().children);
    let leaf = singleton(&graph.node(middle).unwrap().children);
    for id in [top, middle, leaf] {
        assert!(
            graph
                .node(id)
                .unwrap()
                .actions
                .contains(&SemanticActionKind::Activate)
        );
    }
    assert_eq!(graph.node(leaf).unwrap().label.as_deref(), Some(label));
    [top, middle, leaf]
}

#[test]
fn a_leaf_label_change_updates_two_nonboundary_levels_without_losing_actions() {
    let scene = |label| {
        Widget::from(
            Semantics::new(
                Semantics::new(
                    Semantics::builder()
                        .build()
                        .label(label)
                        .text_direction(TextDirection::Ltr)
                        .on_tap(|| {}),
                )
                .on_tap(|| {}),
            )
            .container(true)
            .on_tap(|| {}),
        )
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene("foo")).unwrap();
    update(&mut tree);
    let initial = action_chain(tree.semantics(), "foo");
    tree.update(root, scene("bar")).unwrap();
    update(&mut tree);
    assert_eq!(action_chain(tree.semantics(), "bar"), initial);
}

#[test]
fn an_excluded_widget_can_drop_its_dirty_boundary_in_the_same_update() {
    let scene = |excluded, boundary, label| {
        let children = Column::new([
            Semantics::builder().build().label("child1"),
            Semantics::builder().build().label("child2"),
        ]);
        let mut widget = Semantics::new(children).container(boundary);
        if boundary {
            widget = widget.label(label);
        }
        Directionality::new(
            TextDirection::Ltr,
            Semantics::new(
                ExcludeSemantics::new(Widget::from(widget).with_key("retained boundary"))
                    .excluding(excluded),
            )
            .label("container")
            .container(true),
        )
        .into()
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(false, true, "label")).unwrap();
    update(&mut tree);
    let mut labels = tree
        .semantics()
        .iter()
        .filter_map(|(_, node)| node.label.clone())
        .collect::<Vec<_>>();
    assert!(labels.iter().any(|label| label.contains("label")));
    let boundary = tree.element_with_key(&"retained boundary".into()).unwrap();
    let render = tree.render_id(boundary).unwrap();
    assert!(tree.mark_needs_semantics_update(render));
    tree.update(root, scene(true, false, "label CHANGED"))
        .unwrap();
    update(&mut tree);
    let forest = tree.semantics();
    let root_semantic = singleton(forest.roots());
    assert!(forest.node(root_semantic).unwrap().children.is_empty());
    assert_eq!(
        forest.node(root_semantic).unwrap().label.as_deref(),
        Some("container")
    );
    assert_eq!(
        tree.element_with_key(&"retained boundary".into()),
        Some(boundary)
    );
    assert_eq!(tree.render_id(boundary), Some(render));

    tree.update(root, scene(false, false, "not applied"))
        .unwrap();
    update(&mut tree);
    labels = tree
        .semantics()
        .iter()
        .filter_map(|(_, node)| node.label.clone())
        .collect();
    let content = labels.join("\n");
    assert!(content.contains("child1") && content.contains("child2"));
    assert!(!content.contains("label") && !content.contains("not applied"));
}

#[test]
fn an_empty_annotation_is_omitted_but_its_explicit_empty_boundary_survives() {
    use incular_config::StackFit;
    use incular_widgets::Stack;

    let mut tree = WidgetTree::new();
    let children = [
        Widget::from(Semantics::builder().build()),
        Widget::from(Semantics::builder().build().container(true)),
        Widget::from(
            Semantics::builder()
                .build()
                .label("label")
                .text_direction(TextDirection::Ltr),
        ),
    ];
    tree.mount(
        Stack::new(children)
            .text_direction(TextDirection::Ltr)
            .fit(StackFit::Expand)
            .into(),
    )
    .unwrap();
    update(&mut tree);
    let graph = tree.semantics();
    let [empty, label] = graph.roots() else {
        panic!("expected two semantic roots: {:?}", graph.roots())
    };
    assert_eq!(graph.node(*empty).unwrap().label, None);
    assert_eq!(graph.node(*label).unwrap().label.as_deref(), Some("label"));
    for node in [*empty, *label] {
        assert_eq!(graph.node(node).unwrap().bounds.size, Size::new(800., 600.));
    }
}

#[test]
fn a_blocked_list_can_relabel_its_child_and_publish_the_latest_value_when_unblocked() {
    use incular_config::StackFit;
    use incular_widgets::{BlockSemantics, ListView, Stack, Text};

    let scene = |text, blocking| -> Widget {
        let list = Semantics::new(ListView::new([Text::new(text)])).container(true);
        let overlay =
            BlockSemantics::new(Semantics::builder().build().container(true).label("hello"))
                .blocking(blocking);
        Directionality::new(
            TextDirection::Ltr,
            Stack::new([Widget::from(list), overlay.into()]).fit(StackFit::Expand),
        )
        .into()
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene("one", true)).unwrap();
    update(&mut tree);
    let front = singleton(tree.semantics().roots());
    assert_eq!(
        tree.semantics().node(front).unwrap().label.as_deref(),
        Some("hello")
    );
    assert_eq!(tree.semantics().len(), 1);
    tree.update(root, scene("two", true)).unwrap();
    update(&mut tree);
    assert_eq!(tree.semantics().roots(), &[front]);
    assert_eq!(tree.semantics().len(), 1);
    tree.update(root, scene("two", false)).unwrap();
    update(&mut tree);
    assert!(
        tree.semantics()
            .iter()
            .any(|(_, node)| node.label.as_deref() == Some("two"))
    );
    assert!(
        !tree
            .semantics()
            .iter()
            .any(|(_, node)| node.label.as_deref() == Some("one"))
    );
    assert_eq!(
        tree.semantics().node(front).unwrap().label.as_deref(),
        Some("hello")
    );
}
