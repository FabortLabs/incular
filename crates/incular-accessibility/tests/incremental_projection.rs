//! A projection publishes only the nodes the retained tree changed, and a
//! removal still reaches it when nothing else changed.

use incular_accessibility::*;
use incular_core::{ArenaId, Offset, Rect, Size};

fn node(label: &str, children: Vec<SemanticNodeId>) -> SemanticNode {
    SemanticNode {
        id: SemanticNodeId(ArenaId::from_parts(0, 0)),
        role: Role::Button,
        label: Some(label.into()),
        value: None,
        description: None,
        bounds: Rect::from_origin_size(Offset::new(2.0, 3.0), Size::new(20.0, 10.0)),
        state: SemanticState::default(),
        actions: vec![],
        children,
    }
}

fn wide_tree() -> (SemanticsTree, SemanticNodeId, Vec<SemanticNodeId>) {
    let mut tree = SemanticsTree::new();
    let leaves: Vec<_> = (0..200)
        .map(|index| tree.insert(node(&format!("leaf {index}"), vec![])))
        .collect();
    let root = tree.insert(node("root", leaves.clone()));
    tree.set_root(Some(root));
    (tree, root, leaves)
}

fn published(update: NativeAccessibilityUpdate) -> usize {
    update.into_accesskit().nodes.len()
}

#[test]
fn one_changed_node_publishes_one_node() {
    let (mut tree, _, leaves) = wide_tree();
    let mut projection = AccessKitProjection::new();
    let full = projection.sync(&tree, 1.0).expect("initial tree");
    assert_eq!(published(full), 202);

    let mut changed = tree.node(leaves[7]).unwrap().clone();
    changed.label = Some("renamed".into());
    assert!(tree.update(leaves[7], changed));
    let update = projection.sync(&tree, 1.0).expect("label change");
    assert_eq!(update.kind(), AccessKitUpdateKind::Incremental);
    assert_eq!(published(update), 1);
    assert!(projection.sync(&tree, 1.0).is_none());
}

#[test]
fn removal_reaches_the_projection_without_other_changes() {
    let (mut tree, root, leaves) = wide_tree();
    let mut projection = AccessKitProjection::new();
    let _ = projection.sync(&tree, 1.0);
    assert!(projection.native_node_id(leaves[3]).is_some());

    let mut parent = tree.node(root).unwrap().clone();
    parent.children.retain(|child| *child != leaves[3]);
    tree.update(root, parent);
    tree.remove(leaves[3]);
    let update = projection.sync(&tree, 1.0).expect("removal");
    assert_eq!(published(update), 1);
    assert_eq!(projection.native_node_id(leaves[3]), None);
}

#[test]
fn desktop_scroll_after_reuse_preserves_native_order_and_counts_bounds_once() {
    let (mut tree, root, mut leaves) = wide_tree();
    let mut desktop = AccessKitProjection::new();
    desktop.sync(&tree, 1.).unwrap();
    tree.remove(leaves[0]);
    leaves[0] = tree.insert(node("replacement", vec![]));
    tree.update(root, node("root", leaves.clone()));
    desktop.sync(&tree, 1.).unwrap();
    assert_eq!(desktop.diagnostics().bounds_updates, 0);
    for &id in &leaves {
        tree.update_geometry(id, Rect::default(), &[]);
    }
    let patch = desktop.sync(&tree, 1.).unwrap().into_accesskit();
    assert_eq!(patch.nodes.len(), leaves.len());
    assert!(patch.nodes.is_sorted_by_key(|(native, _)| native.0));
    assert_eq!(
        patch.nodes.last().unwrap().0.0,
        desktop.native_node_id(leaves[0]).unwrap()
    );
    assert_eq!(desktop.diagnostics().bounds_updates, 200);
    desktop.sync(&tree, 2.).unwrap();
    assert_eq!(desktop.diagnostics().bounds_updates, 401);
    desktop.activate();
    desktop.sync(&tree, 2.).unwrap();
    assert_eq!(desktop.diagnostics().bounds_updates, 401);
}

#[test]
fn moving_a_node_also_retains_simultaneous_property_changes() {
    let mut tree = SemanticsTree::new();
    let id = tree.insert(node("before", vec![]));
    tree.set_root(Some(id));
    let mut desktop = AccessKitProjection::new();
    desktop.sync(&tree, 1.).unwrap();
    let mut moved = node("after", vec![]);
    moved.bounds = Rect::default();
    tree.update(id, moved.clone());
    desktop.sync(&tree, 1.).unwrap();
    // Reverting just the label must differ from the retained snapshot.
    moved.label = Some("before".into());
    tree.update(id, moved);
    assert_eq!(published(desktop.sync(&tree, 1.).unwrap()), 1);
    assert_eq!(desktop.diagnostics().bounds_updates, 1);
}

#[test]
fn projections_retire_only_missing_published_ids_even_after_history_overflow() {
    let (mut tree, root, leaves) = wide_tree();
    let mut desktop = AccessKitProjection::new();
    let mut mobile = MobileAccessibilityProjection::new();
    desktop.sync(&tree, 1.).unwrap();
    mobile.sync(&tree).unwrap();
    let kept = leaves[1];
    let lost = leaves[0];
    let old = mobile.native_node_id(lost).unwrap();
    let stable = desktop.native_node_id(kept).unwrap();
    for id in [kept, lost, lost] {
        let parked = tree.park(id).unwrap();
        assert!(tree.restore_parked(id, parked));
    }
    // The tree cannot tell what changed in a node while it was parked, so both
    // are published again, under the IDs they had.
    assert_eq!(published(desktop.sync(&tree, 1.).unwrap()), 2);
    assert_eq!(desktop.native_node_id(kept).unwrap(), stable);
    tree.park(lost).unwrap();
    tree.update(root, node("root", leaves[1..].to_vec()));
    let transient = tree.insert(node("unpublished", vec![]));
    tree.remove(transient);
    assert_eq!(mobile.sync(&tree).unwrap().removed, [old]);
    assert_eq!(mobile.semantic_node_id(old), None);
    desktop.sync(&tree, 1.).unwrap();
    assert_eq!(desktop.diagnostics().nodes_removed, 1);
    assert_eq!(desktop.native_node_id(kept), Some(stable));

    let old = mobile.native_node_id(kept).unwrap();
    tree.remove(kept);
    tree.update(root, node("root", leaves[2..].to_vec()));
    for _ in 0..300 {
        let transient = tree.insert(node("unpublished", vec![]));
        tree.remove(transient);
    }
    assert_eq!(mobile.sync(&tree).unwrap().removed, [old]);
    desktop.sync(&tree, 1.).unwrap();
    assert_eq!(desktop.native_node_id(kept), None);
    assert_eq!(desktop.diagnostics().nodes_removed, 2);
}

#[test]
fn mobile_projection_publishes_only_changed_nodes() {
    let (mut tree, _, leaves) = wide_tree();
    let mut projection = MobileAccessibilityProjection::new();
    assert_eq!(projection.sync(&tree).expect("initial").nodes.len(), 201);

    let mut changed = tree.node(leaves[1]).unwrap().clone();
    changed.value = Some("on".into());
    tree.update(leaves[1], changed);
    let update = projection.sync(&tree).expect("value change");
    assert_eq!(update.nodes.len(), 1);
    assert!(update.removed.is_empty());
}

#[test]
fn mobile_orders_reused_slots_by_native_id_and_resolves_forward_children() {
    use MobileAccessibilityEventKind::{ContentChanged, FocusChanged, StateChanged, ValueChanged};

    let mut tree = SemanticsTree::new();
    let root = tree.insert(node("root", vec![]));
    let removed = tree.insert(node("old", vec![]));
    let retained = tree.insert(node("field", vec![]));
    tree.update(root, node("root", vec![removed, retained]));
    tree.set_root(Some(root));
    let mut projection = MobileAccessibilityProjection::new();
    let initial = projection.sync(&tree).unwrap();
    let parent = projection.native_node_id(root).unwrap();
    let stale = projection.native_node_id(removed).unwrap();
    let field = projection.native_node_id(retained).unwrap();
    assert_eq!(initial.nodes[0].children, [stale, field]);

    tree.remove(removed);
    let mut button = node("new", vec![]);
    button.actions.push(SemanticActionKind::Activate);
    let replacement = tree.insert(button);
    assert_eq!(replacement.0.index(), removed.0.index());
    tree.update(root, node("root", vec![replacement, retained]));
    let mut input = node("field", vec![]);
    input.state.focused = true;
    input.state.obscured = true;
    input.state.add_tag(SemanticsTag::new("local"));
    input.value = Some("secret".into());
    tree.update(retained, input);

    let patch = projection.sync(&tree).unwrap();
    let new = projection.native_node_id(replacement).unwrap();
    assert_eq!(patch.removed, [stale]);
    assert_eq!(projection.semantic_node_id(stale), None);
    assert_eq!(patch.nodes[0].children, [new, field]);
    assert_eq!(patch.nodes[1].semantic.value, None);
    assert!(patch.nodes[1].semantic.tags().is_empty());
    assert_eq!(
        patch
            .events
            .iter()
            .map(|e| (e.native_id, e.kind))
            .collect::<Vec<_>>(),
        [
            (parent, ContentChanged),
            (field, FocusChanged),
            (field, ValueChanged),
            (field, StateChanged),
            (new, ContentChanged),
        ],
    );
    assert_eq!(
        projection
            .translate_action(new, SemanticAction::Activate)
            .unwrap()
            .node,
        replacement
    );
    assert!(projection.sync(&tree).is_none());

    projection.activate();
    let full = projection.sync(&tree).unwrap();
    assert_eq!(full.nodes, patch.nodes);
    assert!(full.events.iter().all(|e| e.kind == ContentChanged));
}

#[test]
fn indexed_changes_and_focus_match_arena_order_after_reuse() {
    let (mut tree, _, ids) = wide_tree();
    let at = tree.revision();
    for index in [190, 63, 64] {
        let mut changed = tree.node(ids[index]).unwrap().clone();
        changed.state.focused = true;
        tree.update(ids[index], changed);
    }
    tree.remove(ids[63]);
    let replacement = tree.insert(node("replacement", vec![]));
    tree.update_geometry(ids[2], Rect::default(), &[]);
    let expected: Vec<_> = tree
        .iter()
        .map(|(id, _)| id)
        .filter(|id| [ids[2], replacement, ids[64], ids[190]].contains(id))
        .collect();
    assert_eq!(
        tree.changed_since(at).map(|(id, _)| id).collect::<Vec<_>>(),
        expected
    );
    for index in [64, 190] {
        assert_eq!(
            tree.focused_node(),
            tree.iter()
                .find_map(|(id, n)| n.state.focused.then_some(id))
        );
        let mut changed = tree.node(ids[index]).unwrap().clone();
        changed.state.focused = false;
        tree.update(ids[index], changed);
    }
    assert_eq!(tree.focused_node(), None);
}

#[test]
fn framework_tags_do_not_cross_the_mobile_projection_boundary() {
    let mut tree = SemanticsTree::new();
    let tag = SemanticsTag::new("framework route marker");
    let mut subject = node("tagged target", vec![]);
    subject.state.add_tag(tag.clone());
    let id = tree.insert(subject);
    tree.set_root(Some(id));
    let mut project = MobileAccessibilityProjection::new();
    let update = project.sync(&tree).unwrap();
    assert!(tree.node(id).unwrap().is_tagged(&tag));
    assert!(update.nodes[0].semantic.tags().is_empty());
    assert!(SemanticsSnapshot::from(&tree).nodes[0].tags().is_empty());
}

#[test]
fn changing_only_tags_does_not_publish_a_mobile_state_event_or_accesskit_patch() {
    let mut tree = SemanticsTree::new();
    let id = tree.insert(node("retained target", vec![]));
    tree.set_root(Some(id));
    let mut mobile = MobileAccessibilityProjection::new();
    let mut desktop = AccessKitProjection::new();
    let _ = mobile.sync(&tree).unwrap();
    let _ = desktop.sync(&tree, 1.).unwrap();
    let mobile_id = mobile.native_node_id(id).unwrap();
    let desktop_id = desktop.native_node_id(id).unwrap();
    let tag = SemanticsTag::new("new framework tag");
    let mut changed = tree.node(id).unwrap().clone();
    changed.state.add_tag(tag.clone());
    assert!(tree.update(id, changed));
    assert!(tree.node(id).unwrap().is_tagged(&tag));
    let mobile_update = mobile.sync(&tree);
    let desktop_update = desktop.sync(&tree, 1.);
    assert_eq!(
        (
            mobile_update.as_ref().map(|update| update.events.len()),
            desktop_update.map(published)
        ),
        (None, None),
        "tag-only changes must not produce native events or patches",
    );

    let mut changed = tree.node(id).unwrap().clone();
    changed.state.set_enabled_state(Some(false));
    assert!(tree.update(id, changed));
    let update = mobile.sync(&tree).expect("real accessibility change");
    assert_eq!(update.nodes[0].native_id, mobile_id);
    assert!(!update.nodes[0].semantic.state.enabled);
    assert!(update.nodes[0].semantic.tags().is_empty());
    assert!(update.events.iter().any(|event| {
        event.native_id == mobile_id && event.kind == MobileAccessibilityEventKind::StateChanged
    }));
    let update = desktop
        .sync(&tree, 1.)
        .expect("real accessibility change")
        .into_accesskit();
    assert_eq!(update.nodes.len(), 1);
    assert_eq!(update.nodes[0].0.0, desktop_id);
    assert!(update.nodes[0].1.is_disabled());
}

#[test]
fn web_projection_receives_hit_test_policy_updates_at_unchanged_bounds() {
    let mut tree = SemanticsTree::new();
    let id = tree.insert(node("overlay", vec![]));
    tree.set_root(Some(id));
    let mut projection = MobileAccessibilityProjection::new();
    let initial = projection.sync(&tree).unwrap();
    let native_id = initial.nodes[0].native_id;
    let bounds = initial.nodes[0].semantic.bounds;

    for policy in [
        SemanticsHitTestBehavior::Opaque,
        SemanticsHitTestBehavior::Transparent,
        SemanticsHitTestBehavior::Defer,
    ] {
        let mut changed = tree.node(id).unwrap().clone();
        changed.state.hit_test_behavior = policy;
        assert!(tree.update(id, changed));
        let changed = projection
            .sync(&tree)
            .expect("semantic overlay style changed");
        assert_eq!(changed.nodes.len(), 1);
        assert_eq!(changed.nodes[0].native_id, native_id);
        assert_eq!(changed.nodes[0].semantic.bounds, bounds);
        assert_eq!(changed.nodes[0].semantic.state.hit_test_behavior, policy);
    }
}

#[test]
fn a_mobile_update_tells_moved_nodes_from_changed_ones() {
    let (mut tree, _, leaves) = wide_tree();
    let mut mobile = MobileAccessibilityProjection::new();
    let first = mobile.sync(&tree).unwrap();
    assert!(first.nodes_and_moves().all(|(_, only_moved)| !only_moved));

    for (index, &leaf) in leaves[..3].iter().enumerate() {
        let mut next = tree.node(leaf).unwrap().clone();
        if index != 1 {
            next.bounds = Rect::from_origin_size(Offset::new(0.0, 99.0), next.bounds.size);
        }
        if index != 0 {
            next.label = Some("changed".into());
        }
        assert!(tree.update(leaf, next));
    }
    let update = mobile.sync(&tree).unwrap();
    let moves: Vec<_> = update
        .nodes_and_moves()
        .map(|(node, only_moved)| (node.native_id, only_moved))
        .collect();
    let id = |index: usize| mobile.native_node_id(leaves[index]).unwrap();
    assert_eq!(moves, [(id(0), true), (id(1), false), (id(2), false)]);
}

#[test]
fn a_masked_password_has_a_bullet_for_each_utf16_unit_and_a_caret_among_them() {
    let mut password = node("password", vec![]);
    password.role = Role::TextField;
    password.value = Some("é😀x".into());
    password.state.obscured = true;
    // Behind the emoji: byte 6 of the text, three bullets in.
    password.state.selection = Some(TextSelection { base: 2, extent: 6 });
    password.actions = vec![SemanticActionKind::SetSelection];
    let mut tree = SemanticsTree::new();
    let field = tree.insert(password);
    tree.set_root(Some(field));

    let mut projection = MobileAccessibilityProjection::new().with_masked_passwords();
    let update = projection.sync(&tree).unwrap();
    let published = &update.nodes[0].semantic;
    let bullet = '•'.len_utf8();
    assert_eq!(published.value.as_deref(), Some("••••"));
    assert_eq!(
        published.state.selection,
        Some(TextSelection {
            base: bullet,
            extent: 3 * bullet
        })
    );
    let native = projection.native_node_id(field).unwrap();
    let moved = projection
        .translate_action(
            native,
            SemanticAction::SetSelection {
                base: 0,
                extent: 3 * bullet,
            },
        )
        .unwrap();
    assert_eq!(
        moved.action,
        SemanticAction::SetSelection { base: 0, extent: 6 }
    );
}
