use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{
    DisplayList, FollowerLayer, LayerAnchor, LayerId, LayerLink, LayerTree, PaintCommand,
};

fn rect(width: f32, height: f32) -> Rect {
    Rect::from_origin_size(Offset::ZERO, Size::new(width, height))
}

fn display(rect: Rect, color: Color) -> DisplayList {
    let mut commands = DisplayList::new();
    commands.push(PaintCommand::Rect { rect, color });
    commands
}

fn picture(tree: &mut LayerTree, bounds: Rect, color: Color) -> LayerId {
    tree.create_picture(display(bounds, color), bounds)
}

fn source(scene: &DisplayList, id: LayerId) -> (u64, Rect) {
    scene
        .expanded()
        .commands()
        .iter()
        .find_map(|command| match command {
            PaintCommand::PushOpacity {
                layer,
                generation,
                bounds,
                ..
            } if *layer == id => Some((*generation, *bounds)),
            _ => None,
        })
        .expect("retained isolated source")
}

#[test]
fn changing_a_retained_leaf_refreshes_only_its_enclosing_source_and_then_settles() {
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let [left, right] = std::array::from_fn(|_| tree.create_opacity(0.5));
    let [a, b] = std::array::from_fn(|_| tree.create_opacity(0.5));
    let tile = rect(10., 10.);
    let [front, back] = std::array::from_fn(|_| picture(&mut tree, tile, Color::WHITE));
    tree.set_children(root, vec![left, right]);
    tree.set_children(left, vec![a]);
    tree.set_children(right, vec![b]);
    tree.set_children(a, vec![front]);
    tree.set_children(b, vec![back]);
    tree.set_root(root);

    let before = tree.flatten();
    assert!(tree.flatten().shares_buffer(&before));
    for (leaf, color, dirty, clean) in [
        (front, Color::BLACK, [a, left], [b, right]),
        (back, Color::BLACK, [b, right], [a, left]),
    ] {
        let prior = tree.flatten();
        let replacement = display(tile, color);
        assert!(tree.update_picture_if_changed(leaf, &replacement, tile));
        let changed = tree.flatten();
        for ancestor in dirty {
            assert_ne!(source(&changed, ancestor).0, source(&prior, ancestor).0);
            assert_eq!(source(&changed, ancestor).1, source(&prior, ancestor).1);
        }
        for sibling in clean {
            assert_eq!(source(&changed, sibling), source(&prior, sibling));
        }
        assert!(changed.expanded().commands().iter().any(|command| matches!(
            command, PaintCommand::Rect { rect, color: actual } if *rect == tile && *actual == color
        )));
        assert!(!tree.update_picture_if_changed(leaf, &replacement, tile));
        assert!(tree.flatten().shares_buffer(&changed));
    }
}

#[test]
fn a_follower_inside_an_effect_invalidates_when_only_the_targets_ancestor_moves() {
    let area = rect(100., 60.);
    let tile = rect(10., 10.);
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let initial = Offset::new(12., 17.);
    let moved = Offset::new(62., 17.);
    let target_parent = tree.create_transform(Transform::translation(initial));
    let group = tree.create_opacity(128. / 255.);
    let link = LayerLink::new();
    let target = tree.create_leader(link.clone(), tile.size);
    let follower = tree.create_follower(FollowerLayer {
        link: link.clone(),
        show_when_unlinked: false,
        offset: Offset::ZERO,
        target_anchor: LayerAnchor::TOP_LEFT,
        follower_anchor: LayerAnchor::TOP_LEFT,
        size: tile.size,
    });
    let background = picture(&mut tree, area, Color::BLACK);
    let followed_picture = picture(&mut tree, tile, Color::WHITE);
    tree.set_children(target_parent, vec![target]);
    tree.set_children(group, vec![background, follower]);
    tree.set_children(follower, vec![followed_picture]);
    tree.set_children(root, vec![target_parent, group]);
    tree.set_root(root);

    let follow_origin = |tree: &LayerTree| {
        tree.flattened_pictures()
            .iter()
            .find(|picture| picture.layer == followed_picture)
            .unwrap()
            .world_bounds
            .origin
    };
    let first = tree.flatten();
    let initial_source = source(&first, group);
    assert_eq!(follow_origin(&tree), initial);
    assert_eq!(initial_source.1, area);
    let leader_generation = link.leader_generation();
    let repaints = tree.diagnostics().picture_layers_repainted;
    assert!(tree.flatten().shares_buffer(&first));

    assert!(tree.update_transform(target_parent, Transform::translation(moved)));
    let next = tree.flatten();
    let next_source = source(&next, group);
    assert_eq!(follow_origin(&tree), moved);
    assert_eq!(next_source.1, area, "the fixed backdrop fills the source");
    assert_eq!(
        link.leader_generation(),
        leader_generation,
        "target itself was not mutated"
    );
    assert_eq!(tree.diagnostics().picture_layers_repainted, repaints);
    assert_ne!(
        initial_source.0, next_source.0,
        "the old isolated pixels must be discarded"
    );
    assert!(tree.flatten().shares_buffer(&next));
}

#[test]
fn a_leader_from_another_scene_does_not_rebuild_an_unlinked_follower_source() {
    let tile = rect(10., 10.);
    let link = LayerLink::new();
    let mut local = LayerTree::new();
    let group = local.create_opacity(0.5);
    let follower = local.create_follower(FollowerLayer {
        link: link.clone(),
        show_when_unlinked: true,
        offset: Offset::ZERO,
        target_anchor: LayerAnchor::TOP_LEFT,
        follower_anchor: LayerAnchor::TOP_LEFT,
        size: tile.size,
    });
    let paint = picture(&mut local, tile, Color::WHITE);
    local.set_children(follower, vec![paint]);
    local.set_children(group, vec![follower]);
    local.set_root(group);
    let before = local.flatten();
    assert_eq!(local.flattened_pictures()[0].world_bounds, tile);

    let mut other = LayerTree::new();
    let target = other.create_leader_at(link.clone(), tile.size, Offset::new(30., 20.));
    other.set_root(target);
    let _ = other.flatten();
    assert!(link.is_linked());
    assert!(local.leader_placement(&link).is_none());
    assert_eq!(
        other.leader_placement(&link).unwrap().0,
        Transform::translation(Offset::new(30., 20.))
    );
    let after = local.flatten();
    assert_eq!(local.flattened_pictures()[0].world_bounds, tile);
    assert_eq!(source(&before, group), source(&after, group));
    assert!(after.shares_buffer(&before));
}

#[test]
fn hint_only_picture_updates_preserve_commands_without_leaking_across_siblings() {
    use incular_rendering::{DisplayList, PictureCacheHints};

    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let size = rect(30., 20.);
    let mut list = DisplayList::new();
    list.push(PaintCommand::Rect {
        rect: size,
        color: Color::WHITE,
    });
    let picture = tree.create_picture(list.clone(), size);
    let sibling = tree.create_picture(list.clone(), size);
    tree.set_children(root, vec![picture, sibling]);
    tree.set_root(root);
    let before = tree.flatten();

    for hints in [
        PictureCacheHints::new(true, false),
        PictureCacheHints::new(true, true),
    ] {
        list.set_picture_cache_hints(hints);
        assert!(tree.update_picture_if_changed(picture, &list, size));
        assert_eq!(tree.picture_cache_hints(picture), Some(hints));
        assert_eq!(
            tree.picture_cache_hints(sibling),
            Some(PictureCacheHints::NONE)
        );
        assert!(!tree.update_picture_if_changed(picture, &list, size));
        let flattened = tree.flatten();
        assert_eq!(flattened.commands(), before.commands());
        assert_eq!(flattened.picture_cache_hints(), PictureCacheHints::NONE);
    }
    list.clear();
    assert_eq!(list.picture_cache_hints(), PictureCacheHints::NONE);
}
