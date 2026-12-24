//! Announcements on desktop, as AccessKit's consumer sees them.

use accesskit::{Live, NodeId, TreeUpdate};
use incular_accessibility::*;
use incular_core::{ArenaId, Offset, Rect, Size};

fn button(label: &str) -> SemanticNode {
    SemanticNode {
        id: SemanticNodeId(ArenaId::from_parts(0, 0)),
        role: Role::Button,
        label: Some(label.into()),
        value: None,
        description: None,
        bounds: Rect::from_origin_size(Offset::ZERO, Size::new(10., 10.)),
        state: SemanticState::default(),
        actions: vec![],
        children: vec![],
    }
}

fn tree() -> SemanticsTree {
    let mut tree = SemanticsTree::new();
    let root = tree.insert(button("Search"));
    tree.set_root(Some(root));
    tree
}

/// What the window says, from its own live children.
fn said(update: &TreeUpdate) -> Vec<(NodeId, String, Live)> {
    update
        .nodes
        .iter()
        .filter_map(|(id, node)| Some((*id, node.label()?.to_owned(), node.live()?)))
        .collect()
}

fn sync(projection: &mut AccessKitProjection, tree: &SemanticsTree) -> Option<TreeUpdate> {
    projection
        .sync(tree, 1.)
        .map(|update| update.into_accesskit())
}

#[test]
fn an_announcement_joins_the_window_as_a_live_node() {
    let tree = tree();
    let mut projection = AccessKitProjection::new();
    let first = sync(&mut projection, &tree).unwrap();
    assert!(said(&first).is_empty());

    projection.announce("3 results", false);
    let update = projection.sync(&tree, 1.).unwrap();
    assert_eq!(update.kind(), AccessKitUpdateKind::Incremental);
    let update = update.into_accesskit();
    let [(node, text, live)] = &said(&update)[..] else {
        panic!("{update:?}");
    };
    assert_eq!((text.as_str(), *live), ("3 results", Live::Polite));
    let (_, window) = &update.nodes[0];
    assert_eq!(window.children().last(), Some(node));
    assert_eq!(window.children().len(), 2, "the app's node stays");
    assert!(sync(&mut projection, &tree).is_none(), "said once");

    // The same text again is a new node, or nothing would say it.
    projection.announce("3 results", true);
    let again = sync(&mut projection, &tree).unwrap();
    let [(other, _, Live::Assertive)] = &said(&again)[..] else {
        panic!("{again:?}");
    };
    assert_ne!(node, other);
    assert!(!again.nodes[0].1.children().contains(node));

    projection.announce("", false);
    assert!(sync(&mut projection, &tree).is_none(), "nothing to say");
}

#[test]
fn an_announcement_leaves_with_a_later_change() {
    let mut tree = tree();
    let mut projection = AccessKitProjection::new();
    projection.announce("Saved", false);
    let full = sync(&mut projection, &tree).unwrap();
    assert_eq!(said(&full).len(), 1, "a reader that just started hears it");

    std::thread::sleep(std::time::Duration::from_millis(310));
    let mut changed = button("Find");
    changed.bounds.size.width = 20.;
    assert!(tree.update(tree.roots()[0], changed));
    let update = sync(&mut projection, &tree).unwrap();
    assert_eq!(update.nodes[0].1.children().len(), 1);
}
