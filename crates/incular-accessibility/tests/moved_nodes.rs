//! A node of which the tree changed nothing but the bounds is published
//! without a look at the rest of it, and reads the same as any other.

use incular_accessibility::*;
use incular_core::{ArenaId, Offset, Rect, Size};
use incular_tests::alloc::allocations_during;
use std::collections::BTreeMap;

fn node(label: &str, children: Vec<SemanticNodeId>) -> SemanticNode {
    SemanticNode {
        id: SemanticNodeId(ArenaId::from_parts(0, 0)),
        role: Role::TextField,
        label: Some(label.into()),
        value: Some("value".into()),
        description: None,
        bounds: at(0.),
        state: SemanticState::default(),
        actions: vec![SemanticActionKind::SetSelection],
        children,
    }
}

fn at(y: f32) -> Rect {
    Rect::from_origin_size(Offset::new(2., y), Size::new(20., 10.))
}

fn tagged_rows(count: usize) -> (SemanticsTree, SemanticNodeId, Vec<SemanticNodeId>) {
    let mut tree = SemanticsTree::new();
    let tag = SemanticsTag::new("row");
    let rows: Vec<_> = (0..count)
        .map(|index| {
            let mut row = node(&format!("row {index}"), vec![]);
            row.state.add_tag(tag.clone());
            tree.insert(row)
        })
        .collect();
    let root = tree.insert(node("list", rows.clone()));
    tree.set_root(Some(root));
    (tree, root, rows)
}

fn move_to(tree: &mut SemanticsTree, rows: &[SemanticNodeId], y: f32) {
    for (index, &row) in rows.iter().enumerate() {
        assert!(tree.update_geometry(row, at(index as f32 * 12. + y), &[]));
    }
}

#[test]
fn moved_nodes_are_published_without_a_copy_of_their_content() {
    const ROWS: usize = 256;
    let (mut tree, _, rows) = tagged_rows(ROWS);
    let mut mobile = MobileAccessibilityProjection::new();
    mobile.sync(&tree).expect("first update");
    move_to(&mut tree, &rows, 1.);
    let mut update = None;
    let calls = allocations_during(|| update = mobile.sync(&tree));
    let update = update.expect("moved rows");
    assert_eq!(update.nodes.len(), ROWS);
    assert!(update.nodes_and_moves().all(|(_, only_moved)| only_moved));
    // The lists of the update grow a few times; no row allocates anything.
    assert!(
        calls < ROWS / 4,
        "{ROWS} moved rows took {calls} allocations"
    );
}

#[test]
fn moving_an_adjusted_node_takes_back_a_value_the_app_did_not_confirm() {
    let mut tree = SemanticsTree::new();
    let mut slider = node("volume", vec![]);
    slider.role = Role::Slider;
    slider.state.increased_value = Some("more".into());
    slider.actions = vec![SemanticActionKind::Increment];
    let id = tree.insert(slider);
    tree.set_root(Some(id));
    let mut mobile = MobileAccessibilityProjection::new();
    mobile.sync(&tree).expect("first update");
    let native = mobile.native_node_id(id).expect("published");
    let kinds = |update: MobileAccessibilityUpdate| -> Vec<_> {
        assert_eq!(update.nodes[0].semantic.value.as_deref(), Some("value"));
        update.events.iter().map(|event| event.kind).collect()
    };

    let action = SemanticAction::Increment;
    assert!(mobile.translate_action(native, action).is_some());
    let shown = mobile.take_optimistic_update().expect("shown at once");
    assert_eq!(shown.nodes[0].semantic.value.as_deref(), Some("more"));
    tree.update_geometry(id, at(5.), &[]);
    assert_eq!(
        kinds(mobile.sync(&tree).expect("moved")),
        [
            MobileAccessibilityEventKind::ValueChanged,
            MobileAccessibilityEventKind::BoundsChanged
        ]
    );
    tree.update_geometry(id, at(6.), &[]);
    assert_eq!(
        kinds(mobile.sync(&tree).expect("moved again")),
        [MobileAccessibilityEventKind::BoundsChanged]
    );
}

#[test]
fn a_node_that_moved_and_moved_back_is_not_published() {
    let (mut tree, _, rows) = tagged_rows(3);
    let mut mobile = MobileAccessibilityProjection::new();
    let mut desktop = AccessKitProjection::new();
    mobile.sync(&tree).expect("first update");
    desktop.sync(&tree, 1.).expect("first update");
    tree.update_geometry(rows[0], at(40.), &[]);
    tree.update_geometry(rows[0], at(0.), &[]);
    assert!(mobile.sync(&tree).is_none());
    let patch = desktop.sync(&tree, 1.).expect("the node was exported");
    assert_eq!(patch.into_accesskit().nodes.len(), 1);
    assert_eq!(desktop.diagnostics().bounds_updates, 0);
}

/// Replays updates, as a platform bridge does, and compares the result with
/// what a projection that starts afterwards publishes.
#[test]
fn replayed_updates_equal_a_complete_one_after_any_mix_of_changes() {
    let (mut tree, root, mut rows) = tagged_rows(70);
    let mut mobile = MobileAccessibilityProjection::new();
    let mut desktop = AccessKitProjection::new();
    let mut mobile_nodes = BTreeMap::new();
    let mut desktop_nodes = BTreeMap::new();
    let mut seed = 7_u32;
    let mut random = move |below: usize| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 16) as usize % below
    };
    for step in 0..300 {
        for _ in 0..random(6) {
            let index = random(rows.len());
            let row = rows[index];
            let y = random(50) as f32;
            match random(8) {
                0..=3 => assert!(tree.update_geometry(row, at(y), &[])),
                4 => {
                    let hidden = random(2) == 0;
                    tree.update_geometry_and_visibility(row, at(y), &[], Some(hidden));
                }
                5 => {
                    let mut next = tree.node(row).expect("live").clone();
                    next.bounds = at(y);
                    next.label = Some(format!("label {}", random(3)));
                    next.actions.truncate(random(2));
                    tree.update(row, next);
                }
                6 => {
                    let mut next = tree.node(row).expect("live").clone();
                    next.bounds = at(y);
                    next.state.tags = Box::default();
                    tree.update(row, next);
                }
                _ => {
                    tree.remove(row);
                    rows[index] = tree.insert(node(&format!("step {step}"), vec![]));
                    let bounds = tree.node(root).expect("live").bounds;
                    tree.update_geometry(root, bounds, &rows);
                }
            }
        }
        if let Some(update) = mobile.sync(&tree) {
            for id in &update.removed {
                assert!(mobile_nodes.remove(id).is_some());
            }
            for node in update.nodes {
                let id = node.semantic.id;
                assert_eq!(mobile.native_node_id(id), Some(node.native_id));
                mobile_nodes.insert(node.native_id, node.semantic);
            }
        }
        if let Some(update) = desktop.sync(&tree, 1.5) {
            desktop_nodes.extend(update.into_accesskit().nodes);
        }
        let fresh = MobileAccessibilityProjection::new()
            .sync(&tree)
            .expect("complete");
        assert_eq!(fresh.nodes.len(), mobile_nodes.len());
        for node in fresh.nodes {
            let native = mobile
                .native_node_id(node.semantic.id)
                .expect("known to both");
            assert_eq!(mobile_nodes[&native], node.semantic, "step {step}");
        }
        for (id, node) in tree.iter() {
            let native = desktop.native_node_id(id).expect("published");
            let shown = desktop_nodes
                .iter()
                .find(|(shown, _)| shown.0 == native)
                .expect("a published node")
                .1;
            assert_eq!(shown.label(), node.label.as_deref());
            assert_eq!(shown.is_hidden(), node.state.hidden);
            let top = f64::from(node.bounds.origin.y) * 1.5;
            assert_eq!(shown.bounds().expect("has bounds").y0, top);
            let set_selection = accesskit::Action::SetTextSelection;
            let supported = !node.actions.is_empty();
            assert_eq!(shown.supports_action(set_selection), supported);
        }
    }
}
