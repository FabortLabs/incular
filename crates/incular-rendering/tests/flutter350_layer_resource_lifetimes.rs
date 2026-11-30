use std::sync::{Arc, Weak};

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{DisplayList, LayerId, LayerKind, LayerTree, PaintCommand};

fn bounds() -> Rect {
    Rect::from_origin_size(Offset::ZERO, Size::new(8., 8.))
}

fn picture(color: Color) -> DisplayList {
    let mut list = DisplayList::new();
    list.push(PaintCommand::Rect {
        rect: bounds(),
        color,
    });
    list
}

fn retained_picture(tree: &LayerTree, layer: LayerId) -> &Arc<DisplayList> {
    match tree.layer(layer) {
        Some((LayerKind::Picture { display_list, .. }, _)) => display_list,
        _ => panic!("expected a retained picture"),
    }
}

fn colors(scene: &DisplayList) -> Vec<Color> {
    scene
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::Rect { color, .. } => Some(*color),
            _ => None,
        })
        .collect()
}

#[test]
fn replacing_and_removing_a_layer_releases_its_picture_but_not_a_held_frame() {
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let layer = tree.create_picture(picture(Color::WHITE), bounds());
    tree.set_children(root, vec![layer]);
    tree.set_root(root);
    let held_picture = Arc::clone(retained_picture(&tree, layer));
    let old = Arc::downgrade(&held_picture);
    let published = tree.flatten();
    assert_eq!(colors(&published), [Color::WHITE]);

    tree.update_picture(layer, picture(Color::BLACK), bounds());
    assert_eq!(
        old.strong_count(),
        1,
        "only the caller still retains the old picture"
    );
    assert_eq!(colors(&held_picture), [Color::WHITE]);
    drop(held_picture);
    assert!(old.upgrade().is_none());
    let next: Weak<DisplayList> = Arc::downgrade(retained_picture(&tree, layer));
    assert_eq!(colors(&tree.flatten()), [Color::BLACK]);
    assert_eq!(colors(&published), [Color::WHITE]);

    tree.remove(layer);
    assert!(next.upgrade().is_none());
    assert!(tree.layer(layer).is_none());
    assert_eq!(tree.diagnostics().layers, 1);
    assert!(colors(&tree.flatten()).is_empty());
    assert_eq!(
        colors(&published),
        [Color::WHITE],
        "a previously published frame remains usable"
    );
}

#[test]
fn a_retired_layer_id_cannot_mutate_a_replacement_picture() {
    let mut tree = LayerTree::new();
    let stale = tree.create_picture(picture(Color::WHITE), bounds());
    tree.set_root(stale);
    tree.remove(stale);
    assert_eq!(tree.root(), None);
    let replacement = tree.create_picture(picture(Color::BLACK), bounds());
    tree.set_root(replacement);
    assert_ne!(replacement, stale);
    tree.update_picture(stale, picture(Color::WHITE), bounds());
    tree.remove(stale);
    assert_eq!(tree.root(), Some(replacement));
    assert_eq!(colors(&tree.flatten()), [Color::BLACK]);
}
