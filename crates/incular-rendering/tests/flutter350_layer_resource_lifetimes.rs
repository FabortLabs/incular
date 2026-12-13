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
        .expanded()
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
        2,
        "only the caller and the frame published from it retain the old picture"
    );
    assert_eq!(colors(&held_picture), [Color::WHITE]);
    drop(held_picture);
    assert_eq!(
        old.strong_count(),
        1,
        "the published frame shares the picture"
    );
    let next: Weak<DisplayList> = Arc::downgrade(retained_picture(&tree, layer));
    assert_eq!(colors(&tree.flatten()), [Color::BLACK]);
    assert_eq!(colors(&published), [Color::WHITE]);

    tree.remove(layer);
    assert!(tree.layer(layer).is_none());
    assert_eq!(tree.diagnostics().layers, 1);
    assert!(colors(&tree.flatten()).is_empty());
    assert!(
        next.upgrade().is_none(),
        "the next frame releases a removed picture"
    );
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

#[test]
fn a_severed_parent_edge_excludes_paint_but_explicit_removal_retires_the_picture() {
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let layer = tree.create_picture(picture(Color::WHITE), bounds());
    let payload = Arc::downgrade(retained_picture(&tree, layer));
    tree.set_root(root);
    assert_eq!(payload.strong_count(), 1);
    assert!(colors(&tree.flatten()).is_empty());

    tree.set_children(root, vec![layer]);
    assert_eq!(colors(&tree.flatten()), [Color::WHITE]);
    assert_eq!(
        payload.strong_count(),
        2,
        "the layer and its published frame share one picture"
    );
    tree.set_children(root, vec![]);
    assert!(colors(&tree.flatten()).is_empty());
    assert_eq!(payload.strong_count(), 1);
    assert!(tree.layer(layer).is_some());

    tree.set_children(root, vec![layer]);
    assert_eq!(colors(&tree.flatten()), [Color::WHITE]);
    assert!(Arc::ptr_eq(
        retained_picture(&tree, layer),
        &payload.upgrade().unwrap()
    ));
    tree.remove(layer);
    assert!(tree.layer(layer).is_none());
    assert!(colors(&tree.flatten()).is_empty());
    assert!(payload.upgrade().is_none());
}

#[test]
fn picture_debug_output_reports_retained_commands_and_generation_not_an_engine_shell() {
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let layer = tree.create_picture(picture(Color::WHITE), bounds());
    tree.set_children(root, vec![layer]);
    tree.set_root(root);
    let read = |tree: &LayerTree| {
        let debug = tree.debug_tree();
        assert!(!debug.contains("engine layer:"));
        let line = debug
            .lines()
            .find(|line| line.contains("Picture("))
            .unwrap();
        let generation = line.split("generation=").nth(1).unwrap();
        let generation: u64 = generation.split(')').next().unwrap().parse().unwrap();
        let commands = line.split("commands=").nth(1).unwrap();
        let commands: usize = commands.split(',').next().unwrap().parse().unwrap();
        (commands, generation)
    };
    let before = read(&tree);
    assert_eq!(before.0, 1);
    let mut next = picture(Color::BLACK);
    next.push(PaintCommand::Rect {
        rect: bounds(),
        color: Color::WHITE,
    });
    assert!(tree.update_picture_if_changed(layer, &next, bounds()));
    let after = read(&tree);
    assert_eq!(after.0, 2);
    assert_ne!(after.1, before.1);
    assert!(!tree.update_picture_if_changed(layer, &next, bounds()));
    assert_eq!(read(&tree), after);
    assert_eq!(colors(&tree.flatten()), [Color::BLACK, Color::WHITE]);
    tree.remove(layer);
    assert!(!tree.debug_tree().contains("Picture("));
}
