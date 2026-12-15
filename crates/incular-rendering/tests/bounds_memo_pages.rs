use incular_core::{Offset, Rect, Size, Transform};
use incular_rendering::{DisplayList, LayerTree, PaintCommand};

fn opacity_bounds(tree: &mut LayerTree) -> (Rect, u64) {
    tree.flatten()
        .commands()
        .iter()
        .find_map(|command| match command {
            PaintCommand::PushOpacity {
                bounds, generation, ..
            } => Some((*bounds, *generation)),
            _ => None,
        })
        .expect("the group emits an opacity command")
}

#[test]
fn bounds_follow_empty_subtrees_reused_slots_and_stale_removals() {
    let mut tree = LayerTree::new();
    let opacity = tree.create_opacity(0.5);
    tree.set_root(opacity);
    // More than two pages, including the sign bit of each occupancy mask.
    let empty: Vec<_> = (0..80)
        .map(|_| tree.create_transform(Transform::IDENTITY))
        .collect();
    tree.set_children(opacity, empty.clone());
    let (bounds, initial) = opacity_bounds(&mut tree);
    assert_eq!(bounds.size, Size::ZERO);
    tree.set_children(opacity, Vec::new());
    for &old in &empty {
        tree.remove(old);
    }
    let rect = Rect::from_origin_size(Offset::new(8., 2.), Size::new(16., 10.));
    let picture = tree.create_picture(DisplayList::new(), rect);
    let stale = *empty
        .iter()
        .find(|old| old.raw() as u32 == picture.raw() as u32)
        .unwrap();
    assert_ne!(picture, stale);
    tree.set_children(opacity, vec![picture]);
    let (bounds, generation) = opacity_bounds(&mut tree);
    assert_ne!(generation, initial);
    assert_eq!(bounds, rect);
    tree.remove(stale);
    assert_eq!(opacity_bounds(&mut tree), (rect, generation));
    let resized = Rect::from_origin_size(Offset::ZERO, Size::new(4., 4.));
    tree.update_picture(picture, DisplayList::new(), resized);
    let (bounds, updated) = opacity_bounds(&mut tree);
    assert_eq!(bounds, resized);
    assert_ne!(generation, updated);
}

#[test]
fn retained_bounds_follow_ancestor_transforms_and_inherited_clips() {
    let mut tree = LayerTree::new();
    let rect = Rect::from_origin_size(Offset::ZERO, Size::new(16., 16.));
    let parent = tree.create_clip_rect(rect);
    let moved = tree.create_transform(Transform::IDENTITY);
    let opacity = tree.create_opacity(0.5);
    let clip = tree.create_clip_rect(rect);
    let picture = tree.create_picture(DisplayList::new(), rect);
    tree.set_children(parent, vec![moved]);
    tree.set_children(moved, vec![opacity]);
    tree.set_children(opacity, vec![clip]);
    tree.set_children(clip, vec![picture]);
    tree.set_root(parent);
    assert_eq!(opacity_bounds(&mut tree).0, rect);
    let offset = Offset::new(4., 2.);
    tree.update_transform(moved, Transform::translation(offset));
    assert_eq!(
        opacity_bounds(&mut tree).0,
        Rect::from_origin_size(offset, Size::new(12., 14.))
    );
    tree.set_children(parent, Vec::new());
    tree.set_root(moved);
    assert_eq!(
        opacity_bounds(&mut tree).0,
        Rect::from_origin_size(offset, rect.size)
    );
}
