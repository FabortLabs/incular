//! Pinned semantic tree fork, merge, identity, and no-op transitions.
use incular_accessibility::AccessKitProjection;
use incular_config::{Constraints, CrossAxisAlignment, StackFit, TextDirection};
use incular_core::{Offset, Rect, Size};
use incular_semantics::{CheckedState, SemanticNodeId};
use incular_widgets::{
    Column, Container, ExcludeSemantics, MergeSemantics, Semantics, SizedBox, Stack, Widget,
    internal::WidgetTree,
};

const SCREEN: Size = Size {
    width: 800.,
    height: 600.,
};
fn annotation() -> Semantics {
    Semantics::builder().build()
}

fn label(text: &str) -> Semantics {
    annotation().label(text).text_direction(TextDirection::Ltr)
}

fn stack(children: impl IntoIterator<Item = Widget>) -> Widget {
    Stack::new(children)
        .text_direction(TextDirection::Ltr)
        .fit(StackFit::Expand)
        .into()
}

fn layout(tree: &mut WidgetTree) {
    tree.layout(Constraints::tight(SCREEN)).unwrap();
    tree.try_update_semantics().unwrap();
}

fn one(tree: &WidgetTree) -> SemanticNodeId {
    let &[id] = tree.semantics().roots() else {
        panic!("exactly one root expected")
    };
    id
}

fn semantic(tree: &WidgetTree, id: SemanticNodeId) -> &incular_semantics::SemanticNode {
    tree.semantics().node(id).expect("published node")
}

fn frame_bounds() -> Rect {
    Rect::from_origin_size(Offset::ZERO, SCREEN)
}

fn projection(tree: &WidgetTree) -> AccessKitProjection {
    let mut bridge = AccessKitProjection::new();
    bridge.activate();
    assert!(bridge.sync(tree.semantics(), 3.).is_some());
    bridge
}

fn fork_tree(excluded: bool) -> Widget {
    let row = |text| label(text).selected(true);
    let tail = ExcludeSemantics::new(row("child2")).excluding(excluded);
    Semantics::new(
        Column::new([
            SizedBox::new().height(10.).child(row("child1")),
            SizedBox::new().height(10.).child(tail),
        ])
        .cross_axis_alignment(CrossAxisAlignment::Stretch),
    )
    .container(true)
    .into()
}

fn check_selected(tree: &WidgetTree, node: SemanticNodeId, label: &str, bounds: Rect) {
    let node = semantic(tree, node);
    assert_eq!(node.label.as_deref(), Some(label));
    assert_eq!(node.bounds, bounds);
    assert!(node.state.has_selected_state && node.state.selected);
}

fn children_in_fork(tree: &WidgetTree, parent: SemanticNodeId) -> [SemanticNodeId; 2] {
    let node = semantic(tree, parent);
    assert_eq!(node.label, None);
    assert_eq!(node.bounds, frame_bounds());
    assert!(!node.state.has_selected_state);
    let &[a, b] = node.children.as_slice() else {
        panic!("selected siblings should fork: {node:?}")
    };
    check_selected(
        tree,
        a,
        "child1",
        Rect::from_origin_size(Offset::ZERO, Size::new(800., 10.)),
    );
    check_selected(
        tree,
        b,
        "child2",
        Rect::from_origin_size(Offset::new(0., 10.), Size::new(800., 10.)),
    );
    [a, b]
}

fn check_conceal_reveal(tree: &mut WidgetTree, root: incular_widgets::internal::ElementId) {
    let id = one(tree);
    let mut bridge = projection(tree);
    let forked = children_in_fork(tree, id);
    let first_native = forked.map(|id| bridge.native_node_id(id).unwrap());
    assert_eq!(bridge.native_node_id(id), Some(1));

    tree.update(root, fork_tree(true)).unwrap();
    layout(tree);
    assert_eq!(one(tree), id);
    assert!(semantic(tree, id).children.is_empty());
    check_selected(tree, id, "child1", frame_bounds());
    assert!(bridge.sync(tree.semantics(), 3.).is_some());
    assert!(forked.iter().all(|&id| bridge.native_node_id(id).is_none()));

    tree.update(root, fork_tree(false)).unwrap();
    layout(tree);
    assert_eq!(one(tree), id);
    let again = children_in_fork(tree, id);
    assert!(bridge.sync(tree.semantics(), 3.).is_some());
    let second_native = again.map(|id| bridge.native_node_id(id).unwrap());
    eprintln!("selected fork: original {first_native:?}, returning {second_native:?}");
    assert_eq!(first_native, [2, 3]);
    assert!(
        second_native
            .into_iter()
            .all(|id| !first_native.contains(&id))
    );
}

#[test]
fn an_implicit_selected_annotation_forks_and_merges_around_exclusion() {
    let smoke = Semantics::new(
        Semantics::new(Container::empty())
            .label("test1")
            .text_direction(TextDirection::Ltr)
            .selected(true),
    )
    .container(true);
    let mut tree = WidgetTree::new();
    let root = tree.mount(smoke.into()).unwrap();
    layout(&mut tree);
    let id = one(&tree);
    check_selected(&tree, id, "test1", frame_bounds());
    tree.update(root, fork_tree(true)).unwrap();
    layout(&mut tree);
    assert_eq!(one(&tree), id);
    check_selected(&tree, id, "child1", frame_bounds());

    tree.update(root, fork_tree(false)).unwrap();
    layout(&mut tree);
    assert_eq!(one(&tree), id);
    check_conceal_reveal(&mut tree, root);
}

#[test]
fn initially_forked_selected_annotations_merge_when_a_branch_is_removed() {
    let mut tree = WidgetTree::new();
    let root = tree.mount(fork_tree(false)).unwrap();
    layout(&mut tree);
    check_conceal_reveal(&mut tree, root);
}

#[test]
fn implicit_check_and_label_annotations_keep_the_root_and_unchanged_publication() {
    let frames = [
        Widget::from(
            Semantics::new(annotation().checked(true))
                .label("test")
                .text_direction(TextDirection::Ltr),
        ),
        annotation().checked(true).into(),
        label("test").into(),
        Semantics::new(label("test")).checked(true).into(),
    ];
    let scene = |child| -> Widget { Semantics::new(child).container(true).into() };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(frames[0].clone())).unwrap();
    layout(&mut tree);
    let first = one(&tree);
    let mut bridge = projection(&tree);
    for (index, (text, checked)) in [
        (Some("test"), Some(CheckedState::Checked)),
        (None, Some(CheckedState::Checked)),
        (Some("test"), None),
        (Some("test"), Some(CheckedState::Checked)),
    ]
    .into_iter()
    .enumerate()
    {
        if index != 0 {
            tree.update(root, scene(frames[index].clone())).unwrap();
            layout(&mut tree);
            assert!(bridge.sync(tree.semantics(), 3.).is_some());
        }
        assert_eq!(one(&tree), first);
        assert_eq!(bridge.native_node_id(first), Some(1));
        let node = semantic(&tree, first);
        assert_eq!(node.label.as_deref(), text);
        assert_eq!(node.state.checked, checked);
        if index == 2 {
            assert_eq!(node.state.text_direction, Some(TextDirection::Ltr));
        }
        assert_eq!(node.bounds, frame_bounds());
        assert!(node.children.is_empty());
    }
    tree.update(
        root,
        scene(Semantics::new(label("test")).checked(true).into()),
    )
    .unwrap();
    layout(&mut tree);
    assert!(bridge.sync(tree.semantics(), 3.).is_none());
}

#[test]
fn overlapping_checked_siblings_detach_then_merge_into_the_surviving_label() {
    let scene = |show_first: bool, show_unchecked: bool| {
        let a = if show_first {
            label("L1").container(true)
        } else {
            annotation()
        };
        let unchecked = if show_unchecked {
            annotation().checked(false)
        } else {
            annotation()
        };
        let b = Semantics::new(stack([annotation().checked(true).into(), unchecked.into()]))
            .container(true)
            .label("L2");
        stack([a.into(), b.into()])
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(true, true)).unwrap();
    layout(&mut tree);
    let &[a, b] = tree.semantics().roots() else {
        panic!("two labeled roots")
    };
    let mut bridge = projection(&tree);
    assert_eq!(bridge.native_node_id(a), Some(1));
    assert_eq!(bridge.native_node_id(b), Some(2));
    assert_eq!(semantic(&tree, a).label.as_deref(), Some("L1"));
    assert_eq!(semantic(&tree, b).label.as_deref(), Some("L2"));
    let &[c, d] = semantic(&tree, b).children.as_slice() else {
        panic!("two incompatible check states")
    };
    assert_eq!(
        semantic(&tree, c).state.checked,
        Some(CheckedState::Checked)
    );
    assert_eq!(
        semantic(&tree, d).state.checked,
        Some(CheckedState::Unchecked)
    );
    assert_eq!(bridge.native_node_id(c), Some(3));
    assert_eq!(bridge.native_node_id(d), Some(4));

    for show_first in [true, false] {
        tree.update(root, scene(show_first, false)).unwrap();
        layout(&mut tree);
        assert!(bridge.sync(tree.semantics(), 3.).is_some());
        let both = [a, b];
        assert_eq!(tree.semantics().roots(), &both[usize::from(!show_first)..]);
        let node = semantic(&tree, b);
        assert_eq!(node.label.as_deref(), Some("L2"));
        assert_eq!(node.state.checked, Some(CheckedState::Checked));
        assert_eq!(node.bounds, frame_bounds());
        assert!(node.children.is_empty());
        assert_eq!(bridge.native_node_id(b), Some(2));
        assert!(bridge.native_node_id(c).is_none() && bridge.native_node_id(d).is_none());
    }
}

#[test]
fn both_forced_merge_shapes_keep_compact_roots_through_label_changes() {
    let scene = |text| {
        stack([
            MergeSemantics::new(
                Semantics::new(label(text).container(true))
                    .container(true)
                    .checked(true),
            )
            .into(),
            MergeSemantics::new(stack([
                annotation().checked(true).into(),
                label(text).into(),
            ]))
            .into(),
        ])
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene("1")).unwrap();
    layout(&mut tree);
    let first = tree.semantics().roots().to_vec();
    assert_eq!(first.len(), 2);
    let mut bridge = projection(&tree);
    for text in ["1", "2"] {
        if text == "2" {
            tree.update(root, scene(text)).unwrap();
            layout(&mut tree);
            assert!(bridge.sync(tree.semantics(), 3.).is_some());
        }
        assert_eq!(tree.semantics().roots(), first);
        for &id in &first {
            let node = semantic(&tree, id);
            assert_eq!(node.label.as_deref(), Some(text));
            assert_eq!(node.state.checked, Some(CheckedState::Checked));
            assert_eq!(node.bounds, frame_bounds());
            assert!(node.children.is_empty());
        }
    }
    let native: Vec<_> = first.iter().map(|&id| bridge.native_node_id(id)).collect();
    eprintln!("forced merge native roots: {native:?}");
    assert_eq!(native, [Some(1), Some(2)]);
}

#[test]
fn reversing_the_inner_merge_order_does_not_reallocate_its_semantics() {
    let scene = |flipped| {
        let mut leaves = [
            Widget::from(annotation().checked(true)),
            label("label").into(),
        ];
        if flipped {
            leaves.reverse();
        }
        let content = Stack::new(leaves).text_direction(TextDirection::Ltr);
        MergeSemantics::new(Semantics::new(Semantics::new(content).container(true)).container(true))
            .into()
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(false)).unwrap();
    layout(&mut tree);
    let first = one(&tree);
    let mut bridge = projection(&tree);
    for flipped in [false, true] {
        if flipped {
            tree.update(root, scene(true)).unwrap();
            layout(&mut tree);
            assert!(bridge.sync(tree.semantics(), 3.).is_none());
        }
        assert_eq!(one(&tree), first);
        assert_eq!(bridge.native_node_id(first), Some(1));
        let node = semantic(&tree, first);
        assert_eq!(node.label.as_deref(), Some("label"));
        assert_eq!(node.state.checked, Some(CheckedState::Checked));
        assert_eq!(node.bounds, frame_bounds());
        assert!(node.children.is_empty());
    }
}

#[test]
fn forced_choice_flags_merge_mixed_and_selected_in_either_order() {
    let scene = |reverse| {
        let mut choices = [
            Widget::from(annotation().checked(false).selected(false)),
            annotation().checked(true).selected(true).into(),
            annotation().checked(CheckedState::Indeterminate).into(),
        ];
        if reverse {
            choices.reverse();
        }
        Widget::from(MergeSemantics::new(stack(choices)))
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(false)).unwrap();
    for reverse in [false, true] {
        if reverse {
            tree.update(root, scene(true)).unwrap();
        }
        layout(&mut tree);
        let node = semantic(&tree, one(&tree));
        assert_eq!(node.state.checked, Some(CheckedState::Indeterminate));
        assert!(node.state.has_selected_state && node.state.selected);
        assert!(node.children.is_empty());
    }
}
