//! Semantic widget behavior tests.

use incular_config::Constraints;
use incular_core::Size;
use incular_semantics::{SemanticAction, SemanticActionKind, SemanticRole};
use incular_widgets::{
    Column, Semantics, SizedBox, Text, Widget,
    internal::{ExplicitSemantics, Key, WidgetTree},
};

#[test]
fn semantic_state_and_explicit_actions_survive_widget_conversion() {
    let semantics = Semantics::new(SizedBox::square(12.))
        .role(SemanticRole::Checkbox)
        .label("Remember me")
        .value("on")
        .enabled(true)
        .selected(true)
        .checked(true)
        .focused(true)
        .read_only(true)
        .multiline(true)
        .action(SemanticAction::Focus)
        .action(SemanticAction::Activate);

    let explicit = semantics
        .explicit()
        .expect("role creates explicit semantics");
    assert_eq!(explicit.role, SemanticRole::Checkbox);
    assert_eq!(explicit.label.as_deref(), Some("Remember me"));
    assert_eq!(explicit.value.as_deref(), Some("on"));
    assert!(explicit.state.enabled);
    assert!(explicit.state.selected);
    assert_eq!(explicit.state.checked, Some(true.into()));
    // An unmounted descriptor carries a declaration, not the focus state
    // produced by a retained semantics pass.
    assert_eq!(explicit.state.declared_focused, Some(true));
    assert_eq!(explicit.state.declared_input_focusable(), Some(true));
    assert!(explicit.state.read_only);
    assert!(explicit.state.multiline);
    assert_eq!(
        explicit.actions,
        vec![SemanticActionKind::Focus, SemanticActionKind::Activate]
    );

    let mut tree = WidgetTree::new();
    tree.mount(semantics.into()).unwrap();
    tree.layout(Constraints::loose(Size::new(200., 100.)))
        .unwrap();
    tree.update_semantics();
    let root = tree.semantics().root().unwrap();
    let retained = tree.semantics().node(root).unwrap();
    assert_eq!(retained.state.input_focus_state(), Some(true));
    assert!(retained.state.focusable);
    assert_eq!(retained.state.checked, Some(true.into()));
    assert!(
        !retained.actions.contains(&SemanticActionKind::Focus),
        "a declaration alone does not install a keyboard focus target",
    );
}

#[test]
fn default_semantics_remain_independent_when_a_cloned_descriptor_is_labeled() {
    let plain: Widget = Text::new("visible text")
        .text_direction(incular_widgets::TextDirection::Ltr)
        .into();
    let sibling = plain.clone();
    let labeled = plain.clone().accessibility_label("accessible name");

    assert!(plain == sibling);
    assert!(plain != labeled);
    assert!(labeled == plain.clone().accessibility_label("accessible name"));

    let mut tree = WidgetTree::new();
    tree.mount(Widget::from(Column::new([plain, labeled])))
        .expect("mount default and labeled descriptors");
    tree.layout(Constraints::tight(Size::new(160.0, 80.0)))
        .expect("layout descriptors");
    tree.update_semantics();
    let labels: Vec<_> = tree
        .semantics()
        .iter()
        .filter_map(|(_, node)| node.label.as_deref())
        .collect();
    assert!(labels.contains(&"visible text"));
    assert!(labels.contains(&"accessible name"));
}

#[test]
fn a_labeled_container_merges_text_until_child_nodes_are_explicit() {
    let scene = |explicit| -> Widget {
        let child = Text::new("child").text_direction(incular_widgets::TextDirection::Ltr);
        Semantics::new(Column::new([child]))
            .label("parent")
            .container(true)
            .explicit_child_nodes(explicit)
            .into()
    };
    let mut tree = WidgetTree::new();
    let element = tree.mount(scene(false)).expect("mount semantics tree");
    let frame = |tree: &mut WidgetTree| {
        tree.layout(Constraints::tight(Size::new(160.0, 80.0)))
            .expect("layout semantics tree");
        tree.update_semantics();
    };
    frame(&mut tree);
    let id = tree.semantics().root().expect("semantic root");
    let merged = tree.semantics().node(id).expect("merged root");
    assert_eq!(merged.label.as_deref(), Some("parent\nchild"));
    assert!(merged.children.is_empty());

    tree.update(element, scene(true)).unwrap();
    frame(&mut tree);
    assert_eq!(tree.semantics().root(), Some(id));
    let parent = tree.semantics().node(id).expect("semantic parent");
    assert_eq!(parent.label.as_deref(), Some("parent"));
    let [child] = parent.children.as_slice() else {
        panic!("expected one explicit semantic child");
    };
    let child = tree.semantics().node(*child).expect("semantic child");
    assert_eq!(child.label.as_deref(), Some("child"));
}

#[test]
fn semantic_node_ids_survive_reorder_and_prune_removal() {
    let labeled = |key: u64, label: &str| {
        Widget::from(Text::new(label).text_direction(incular_widgets::TextDirection::Ltr))
            .with_key(key)
            .semantics(
                ExplicitSemantics::new(SemanticRole::Group)
                    .label(label.to_owned())
                    .state(incular_semantics::SemanticState {
                        container: true,
                        ..incular_semantics::SemanticState::default()
                    }),
            )
    };
    let key_for = |label: &str| match label {
        "a" => 1,
        "b" => 2,
        "c" => 3,
        _ => 0,
    };
    let build = |labels: &[&str]| {
        Widget::from(Column::new(
            labels
                .iter()
                .map(|label| labeled(key_for(label), label))
                .collect::<Vec<_>>(),
        ))
        .semantics(ExplicitSemantics::new(SemanticRole::GenericContainer).label("parent"))
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(build(&["a", "b"])).expect("mount");
    tree.layout(Constraints::tight(Size::new(160., 80.)))
        .unwrap();
    tree.update_semantics();
    let node_for = |tree: &WidgetTree, label: &str| {
        tree.semantics()
            .iter()
            .find(|(_, node)| node.label.as_deref() == Some(label))
            .map(|(id, _)| id)
    };
    let a_before = node_for(&tree, "a").expect("a node");
    let b_before = node_for(&tree, "b").expect("b node");
    tree.update(root, build(&["b", "a", "c"])).unwrap();
    tree.layout(Constraints::tight(Size::new(160., 80.)))
        .unwrap();
    tree.update_semantics();
    assert_eq!(node_for(&tree, "a"), Some(a_before));
    assert_eq!(node_for(&tree, "b"), Some(b_before));
    assert!(node_for(&tree, "c").is_some());
    tree.update(root, build(&["a"])).unwrap();
    tree.layout(Constraints::tight(Size::new(160., 80.)))
        .unwrap();
    tree.update_semantics();
    assert_eq!(node_for(&tree, "a"), Some(a_before));
    assert!(node_for(&tree, "b").is_none());
}

#[test]
fn large_semantic_sibling_graph_preserves_order_and_ids_after_reorder() {
    const CHILD_COUNT: usize = 10_000;

    let build = |order: &[usize]| {
        let children = order
            .iter()
            .map(|&index| {
                Widget::from(SizedBox::shrink())
                    .with_key(Key::Value(index as u64))
                    .semantics(
                        ExplicitSemantics::new(SemanticRole::Group).label(format!("item-{index}")),
                    )
            })
            .collect::<Vec<_>>();
        Widget::from(Column::new(children))
            .semantics(ExplicitSemantics::new(SemanticRole::GenericContainer).label("parent"))
    };
    let forward: Vec<_> = (0..CHILD_COUNT).collect();
    let reversed: Vec<_> = forward.iter().copied().rev().collect();
    let mut tree = WidgetTree::new();
    let root = tree.mount(build(&forward)).expect("mount large graph");
    tree.layout(Constraints::tight(Size::new(160.0, 80.0)))
        .expect("layout large graph");
    tree.update_semantics();

    let parent = tree.semantics().root().expect("semantic root");
    let original_ids = tree
        .semantics()
        .node(parent)
        .expect("semantic parent")
        .children
        .clone();
    assert_eq!(original_ids.len(), CHILD_COUNT);
    let original_labels: Vec<_> = original_ids
        .iter()
        .map(|id| {
            tree.semantics()
                .node(*id)
                .expect("semantic child")
                .label
                .as_deref()
                .expect("child label")
                .to_owned()
        })
        .collect();
    let expected_labels: Vec<_> = forward
        .iter()
        .map(|index| format!("item-{index}"))
        .collect();
    assert_eq!(original_labels, expected_labels);

    tree.update(root, build(&reversed))
        .expect("reorder semantic children");
    tree.layout(Constraints::tight(Size::new(160.0, 80.0)))
        .expect("layout reordered graph");
    tree.update_semantics();

    let parent_after = tree.semantics().root().expect("semantic root after update");
    assert_eq!(parent_after, parent);
    let reordered_ids = &tree
        .semantics()
        .node(parent_after)
        .expect("semantic parent after update")
        .children;
    assert_eq!(reordered_ids.len(), CHILD_COUNT);
    assert_eq!(
        reordered_ids.to_vec(),
        original_ids.iter().copied().rev().collect::<Vec<_>>(),
        "reordering preserves each keyed semantic node identity"
    );
    let reordered_labels: Vec<_> = reordered_ids
        .iter()
        .map(|id| {
            tree.semantics()
                .node(*id)
                .expect("reordered semantic child")
                .label
                .as_deref()
                .expect("reordered child label")
                .to_owned()
        })
        .collect();
    let expected_reversed: Vec<_> = reversed
        .iter()
        .map(|index| format!("item-{index}"))
        .collect();
    assert_eq!(reordered_labels, expected_reversed);
}

#[test]
fn disabled_semantics_skip_collection_and_release_the_graph() {
    let mut tree = WidgetTree::new();
    tree.mount(
        Column::new([Widget::from(
            Text::new("alpha").text_direction(incular_widgets::TextDirection::Ltr),
        )])
        .into(),
    )
    .expect("mount");
    tree.layout(Constraints::loose(Size::new(200., 200.)))
        .expect("layout");
    tree.update_semantics();
    assert_eq!(tree.semantics().len(), 1);
    let revision = tree.semantics().revision();

    tree.set_semantics_enabled(false);
    assert!(tree.semantics().is_empty());
    assert_eq!(tree.semantics().root(), None);
    tree.update_semantics();
    assert!(
        tree.semantics().is_empty(),
        "disabled pass collects nothing"
    );

    tree.set_semantics_enabled(true);
    tree.update_semantics();
    assert_eq!(tree.semantics().len(), 1);
    assert!(
        tree.semantics().revision() > revision,
        "a rebuilt graph must never reuse an earlier revision"
    );
}

/// While no one listens nothing is marked for collection. The graph built
/// afterwards must still show what moved and changed in the meantime,
/// also in a group long enough to keep its reading order between passes.
#[test]
fn changes_made_while_semantics_are_disabled_appear_when_enabled() {
    let build = |bottom_up: bool| -> Widget {
        let items = (0..24u32).map(|index| {
            let row = if bottom_up { 23 - index } else { index };
            let label = if bottom_up { "moved" } else { "item" };
            incular_widgets::Positioned::new(Widget::from(SizedBox::square(10.)).semantics(
                ExplicitSemantics::new(SemanticRole::Group).label(format!("{label}-{index}")),
            ))
            .left(0.)
            .top(row as f32 * 10.)
            .into()
        });
        incular_widgets::Directionality::new(
            incular_widgets::TextDirection::Ltr,
            Widget::from(incular_widgets::Stack::new(items.collect::<Vec<Widget>>()))
                .semantics(ExplicitSemantics::new(SemanticRole::GenericContainer).label("list")),
        )
        .into()
    };
    let frame = |tree: &mut WidgetTree| {
        tree.layout(Constraints::tight(Size::new(100., 240.)))
            .expect("layout");
        tree.update_semantics();
    };
    let labels = |tree: &WidgetTree| -> Vec<String> {
        let semantics = tree.semantics();
        let root = semantics.root().expect("root");
        let children = semantics.node(root).expect("root node").children.iter();
        children
            .map(|&id| {
                semantics
                    .node(id)
                    .expect("child")
                    .label
                    .as_deref()
                    .unwrap()
                    .to_owned()
            })
            .collect()
    };

    let mut tree = WidgetTree::new();
    let root = tree.mount(build(false)).expect("mount");
    frame(&mut tree);
    assert_eq!(labels(&tree)[0], "item-0");
    tree.set_semantics_enabled(false);
    tree.update(root, build(true)).expect("update");
    frame(&mut tree);
    tree.set_semantics_enabled(true);
    frame(&mut tree);

    let mut fresh = WidgetTree::new();
    fresh.mount(build(true)).expect("mount");
    frame(&mut fresh);
    assert_eq!(labels(&fresh)[0], "moved-23");
    assert_eq!(labels(&tree), labels(&fresh));
}

#[test]
fn semantics_debugger_keeps_collection_running_while_disabled() {
    let mut tree = WidgetTree::new();
    tree.mount(
        incular_widgets::SemanticsDebugger::new(
            Text::new("alpha").text_direction(incular_widgets::TextDirection::Ltr),
        )
        .into(),
    )
    .expect("mount");
    tree.set_semantics_enabled(false);
    tree.layout(Constraints::loose(Size::new(200., 200.)))
        .expect("layout");
    tree.update_semantics();
    assert_eq!(tree.semantics().len(), 1);
}

/// A layout-only parent creates no semantic node, so its semantic children
/// are all roots. Each one must be published, not only the first.
#[test]
fn every_top_level_semantic_node_is_a_root() {
    let labeled = |key: u64, label: &str| {
        Widget::from(Text::new(label).text_direction(incular_widgets::TextDirection::Ltr))
            .with_key(key)
            .semantics(ExplicitSemantics::new(SemanticRole::Group).label(label.to_owned()))
    };
    let build = |labels: &[(u64, &str)]| {
        Widget::from(Column::new(
            labels
                .iter()
                .map(|&(key, label)| labeled(key, label))
                .collect::<Vec<_>>(),
        ))
    };
    let root_labels = |tree: &WidgetTree| -> Vec<String> {
        let semantics = tree.semantics();
        semantics
            .roots()
            .iter()
            .map(|id| {
                semantics
                    .node(*id)
                    .expect("live root")
                    .label
                    .clone()
                    .unwrap()
            })
            .collect()
    };
    let parentless = |tree: &WidgetTree| {
        let semantics = tree.semantics();
        let mut parentless: Vec<_> = semantics
            .iter()
            .map(|(id, _)| id)
            .filter(|id| !semantics.iter().any(|(_, node)| node.children.contains(id)))
            .collect();
        parentless.sort_by_key(|id| id.0);
        let mut roots = semantics.roots().to_vec();
        roots.sort_by_key(|id| id.0);
        assert_eq!(parentless, roots, "every parentless node is a root");
    };
    let frame = |tree: &mut WidgetTree| {
        tree.layout(Constraints::tight(Size::new(160.0, 80.0)))
            .expect("layout forest");
        tree.update_semantics();
        parentless(tree);
    };

    let mut tree = WidgetTree::new();
    let root = tree
        .mount(build(&[(1, "a"), (2, "b"), (3, "c")]))
        .expect("mount forest");
    frame(&mut tree);
    assert_eq!(root_labels(&tree), ["a", "b", "c"]);
    let first = tree.semantics().root().expect("designated root");
    assert_eq!(tree.semantics().roots()[0], first);

    tree.update(root, build(&[(3, "c"), (1, "a")])).unwrap();
    frame(&mut tree);
    assert_eq!(root_labels(&tree), ["c", "a"]);
    assert!(tree.semantics().roots().contains(&first));

    // A semantic parent turns the former roots into its children.
    tree.update(
        root,
        build(&[(3, "c"), (1, "a")])
            .semantics(ExplicitSemantics::new(SemanticRole::GenericContainer).label("parent")),
    )
    .unwrap();
    frame(&mut tree);
    assert_eq!(root_labels(&tree), ["parent"]);

    tree.set_semantics_enabled(false);
    assert!(tree.semantics().roots().is_empty());
}
