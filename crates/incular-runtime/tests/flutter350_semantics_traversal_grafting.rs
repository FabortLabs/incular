use incular_config::{Constraints, TextDirection};
use incular_core::{Offset, Rect, Size};
use incular_runtime::Runtime;
use incular_semantics::{SemanticAction, SemanticNodeId};
use incular_widgets::{
    Column, Directionality, GlobalKey, Semantics, SizedBox, Widget, internal::Key,
};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};

fn directional(child: impl Into<Widget>) -> Widget {
    Directionality::new(TextDirection::Ltr, child).into()
}

fn frame(runtime: &mut Runtime) {
    runtime.run_frame(Constraints::tight(VIEW)).unwrap();
}

#[test]
fn a_globally_keyed_box_semantics_node_reattaches_to_a_new_boundary() {
    let key = GlobalKey::new();
    let scene = |inside_middle| {
        let child = Widget::from(
            Semantics::new(SizedBox::shrink())
                .container(true)
                .label(if inside_middle { "test2b" } else { "test2a" }),
        )
        .with_key(key);
        let child = if inside_middle {
            Semantics::new(child).container(true).label("middle").into()
        } else {
            child
        };
        directional(Semantics::new(child).label("test1"))
    };

    let mut runtime = Runtime::new(scene(false)).unwrap();
    frame(&mut runtime);
    let root = runtime.tree().root().unwrap();
    let element = runtime.tree().element_with_key(&Key::Global(key)).unwrap();
    let retained = runtime.tree().semantic_node_for_element(element).unwrap();
    for nested in [false, true, false] {
        runtime.schedule_update(root, scene(nested)).unwrap();
        frame(&mut runtime);
        let tree = runtime.tree().semantics();
        let top = tree.node(tree.root().unwrap()).unwrap();
        assert_eq!(top.label.as_deref(), Some("test1"));
        let [subtree] = top.children.as_slice() else {
            panic!("expected exactly one branch")
        };
        let subtree = tree.node(*subtree).unwrap();
        let leaf = if nested {
            assert_eq!(subtree.label.as_deref(), Some("middle"));
            let [leaf] = subtree.children.as_slice() else {
                panic!("expected keyed label")
            };
            tree.node(*leaf).unwrap()
        } else {
            subtree
        };
        assert_eq!(
            leaf.label.as_deref(),
            Some(if nested { "test2b" } else { "test2a" })
        );
        assert_eq!(leaf.id, retained);
        assert!(leaf.children.is_empty());
        assert_eq!(tree.iter().count(), if nested { 3 } else { 2 });
        assert_eq!(
            runtime.tree().element_with_key(&Key::Global(key)),
            Some(element)
        );
        runtime.tree().verify_invariants().unwrap();
    }
}

fn assert_graft(count: usize, has_hit_actions: bool) {
    let first =
        Widget::from(Semantics::new(SizedBox::square(10.)).traversal_parent_identifier("111"))
            .with_key("parent");
    let children = std::iter::once(first)
        .chain((0..count).map(|i| {
            let mut child = Semantics::new(SizedBox::square(10.)).traversal_child_identifier("111");
            if has_hit_actions {
                child = child.on_tap(|| {});
            }
            Widget::from(child).with_key(1 + i as u64)
        }))
        .chain([SizedBox::square(10.).into()]);
    let mut runtime = Runtime::new(directional(Column::new(children))).unwrap();
    frame(&mut runtime);
    let tree = runtime.tree();
    let graph = tree.semantics();
    let semantic_for = |key| {
        let element = tree.element_with_key(&key).unwrap();
        tree.semantic_node_for_element(element).unwrap()
    };
    let parent = semantic_for(Key::from("parent"));
    let descendants: Vec<SemanticNodeId> = (0..count)
        .map(|i| semantic_for(Key::from(1 + i as u64)))
        .collect();
    assert_eq!(graph.roots(), [parent]);
    assert_eq!(graph.node(parent).unwrap().children, descendants);
    assert_eq!(graph.iter().count(), count + 1);
    assert_eq!(
        tree.semantic_inverse_hit_test_children(parent),
        Some(Vec::new())
    );
    for (i, id) in descendants.iter().enumerate() {
        let graph_node = graph.node(*id).unwrap();
        assert!(graph_node.children.is_empty() && graph_node.label.is_none());
        assert_eq!(
            graph_node.bounds,
            Rect::from_origin_size(Offset::new(395., (i + 1) as f32 * 10.), Size::new(10., 10.),)
        );
        assert_eq!(
            tree.semantic_action_target_at(
                Offset::new(400., (i + 1) as f32 * 10. + 5.),
                &SemanticAction::Activate
            ),
            has_hit_actions.then_some(*id),
        );
    }
    let mut physical = vec![parent];
    physical.extend(descendants);
    assert_eq!(tree.semantic_inverse_hit_test_roots(), physical);
}

#[test]
fn traversal_grafts_one_child_without_moving_physical_hit_ancestry() {
    assert_graft(1, false);
    assert_graft(1, true);
}

#[test]
fn traversal_grafts_two_children_in_order_without_grafting_physical_hit_ancestry() {
    assert_graft(2, false);
    assert_graft(2, true);
}

#[test]
fn a_named_traversal_parent_inside_the_physical_child_is_a_reported_frame_error() {
    use incular_widgets::{GestureDetector, Text, internal::TreeError};
    let scene = |invalid| {
        let mut inner = Semantics::new(Text::new("Button Text")).label("parent_node");
        if invalid {
            inner = inner.traversal_parent_identifier("111");
        }
        let child = Widget::from(inner).with_key("named-parent");
        let button = GestureDetector::new(child).on_tap(|| {});
        let mut outer = Semantics::new(button).label("child_node");
        if invalid {
            outer = outer.traversal_child_identifier("111");
        }
        let branch = Widget::from(outer).with_key("named-child");
        directional(
            Semantics::new(Column::new([branch, SizedBox::square(10.).into()])).container(true),
        )
    };

    let mut runtime = Runtime::new(scene(true)).unwrap();
    let bounds = Constraints::tight(VIEW);
    let invalid = |runtime: &mut Runtime| match runtime.run_frame(bounds) {
        Err(error) => error,
        Ok(_) => panic!("a physical descendant cannot own its ancestor in traversal order"),
    };
    let error = invalid(&mut runtime);
    let tree = runtime.tree();
    let parent = tree.element_with_key(&Key::from("named-parent")).unwrap();
    let child = tree.element_with_key(&Key::from("named-child")).unwrap();
    assert_eq!(
        error,
        TreeError::InvalidSemanticTraversalParent { parent, child }
    );
    let message = error.to_string();
    let words: Vec<_> = message.split_whitespace().collect();
    assert_eq!(words[0..2], ["The", "traversalParent"]);
    assert!(words[2].parse::<u32>().is_ok());
    assert_eq!(
        words[3..10],
        [
            "cannot",
            "be",
            "the",
            "child",
            "of",
            "the",
            "traversalChild"
        ]
    );
    assert!(words[10].parse::<u32>().is_ok());
    assert_eq!(words[11..], ["in", "hit-test", "order"]);
    assert!(tree.semantic_node_for_element(child).is_none());
    assert_eq!(invalid(&mut runtime), error);

    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, scene(false)).unwrap();
    frame(&mut runtime);
    let tree = runtime.tree();
    assert!(
        tree.semantics()
            .iter()
            .any(|(_, node)| node.label.as_deref() == Some("child_node"))
    );
    assert!(tree.semantics().iter().any(|(_, node)| {
        node.label
            .as_deref()
            .is_some_and(|label| label.starts_with("parent_node"))
    }));
    tree.verify_invariants().unwrap();
}
