//! No depth of nested layers may overflow the stack, whatever the layers are
//! and whichever walk reaches the bottom first.

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::*;

/// Past what a debug build used to survive on [`STACK_BYTES`]: 120 to
/// 900 levels, depending on the walk.
const DEPTH: usize = 1_000;
const STACK_BYTES: usize = 2 * 1024 * 1024;

fn area() -> Rect {
    Rect::from_origin_size(Offset::ZERO, Size::new(100., 100.))
}

/// `DEPTH` layers made by `layer`, each the only child of the one before,
/// around one picture.
fn chain(tree: &mut LayerTree, mut layer: impl FnMut(&mut LayerTree, usize) -> LayerId) -> LayerId {
    let mut list = DisplayList::new();
    list.push(PaintCommand::Rect {
        rect: area(),
        color: Color::WHITE,
    });
    let mut root = tree.create_picture(list, area());
    for level in 0..DEPTH {
        let outer = layer(tree, level);
        tree.set_children(outer, vec![root]);
        root = outer;
    }
    root
}

/// A transform that is not the identity, which a flatten would skip over,
/// and that the next level undoes.
fn shift(tree: &mut LayerTree, level: usize) -> LayerId {
    let x = if level.is_multiple_of(2) { 1. } else { -1. };
    tree.create_transform(Transform::translation(Offset::new(x, 0.)))
}

/// Publishes the tree `build` returns the root of in every way that walks
/// its layers, on a thread with a small stack.
fn publishes(build: impl FnOnce(&mut LayerTree) -> LayerId + Send + 'static) {
    let walk = move || {
        let mut tree = LayerTree::new();
        let chain = build(&mut tree);
        let root = tree.create_transform(Transform::IDENTITY);
        tree.set_children(root, vec![chain]);
        tree.set_root(root);
        let scene = tree.flatten();
        let white = |command: &PaintCommand| matches!(command, PaintCommand::Rect { .. });
        assert_eq!(
            scene
                .expanded()
                .commands()
                .iter()
                .filter(|c| white(c))
                .count(),
            1
        );
        assert!(tree.debug_tree().lines().count() > DEPTH);
        let image = tree
            .record_offset_layer_for_image(root, area(), 1.)
            .expect("an offset layer records an image");
        assert!(!image.display_list().is_empty());
        tree.detach_root();
    };
    std::thread::Builder::new()
        .stack_size(STACK_BYTES)
        .spawn(walk)
        .expect("test thread must start")
        .join()
        .expect("test must pass");
}

#[test]
fn deep_transforms_flatten() {
    publishes(|tree| chain(tree, shift));
}

#[test]
fn deep_transforms_under_a_clip_flatten() {
    // The clip asks for the bounds of the whole chain before walking it.
    publishes(|tree| {
        let content = chain(tree, shift);
        let clip = tree.create_clip_rect(area());
        tree.set_children(clip, vec![content]);
        clip
    });
}

#[test]
fn deep_clips_flatten() {
    publishes(|tree| chain(tree, |tree, _| tree.create_clip_rect(area())));
}

#[test]
fn deep_opacity_groups_flatten() {
    // Each group describes its source: its bounds and its generation.
    publishes(|tree| chain(tree, |tree, _| tree.create_opacity(0.9)));
}

#[test]
fn deep_sampled_transforms_flatten() {
    publishes(|tree| {
        // Every level measures all the levels below it, so the sampled ones
        // sit only at the top.
        chain(tree, |tree, level| {
            let layer = shift(tree, level);
            if level + 20 >= DEPTH {
                tree.update_transform_sampling(layer, Some(FilterQuality::Low.into()));
            }
            layer
        })
    });
}

#[test]
fn deep_leaders_and_annotations_publish() {
    publishes(|tree| {
        chain(tree, |tree, level| match level % 3 {
            0 => tree.create_leader(LayerLink::new(), area().size),
            1 => tree.create_annotated_region(Annotation::new(level), true, area().size),
            _ => shift(tree, level),
        })
    });
}

#[test]
fn deeply_chained_followers_publish() {
    // The leader of each level is inside the follower of the next one's
    // link, so publishing the first asks for all the others.
    publishes(|tree| {
        let links: Vec<_> = (0..=DEPTH).map(|_| LayerLink::new()).collect();
        let mut children = Vec::new();
        for level in 0..DEPTH {
            let follower = tree.create_follower(FollowerLayer {
                link: links[level + 1].clone(),
                show_when_unlinked: false,
                offset: Offset::ZERO,
                target_anchor: LayerAnchor::TOP_LEFT,
                follower_anchor: LayerAnchor::TOP_LEFT,
                size: area().size,
            });
            let leader = tree.create_leader(links[level].clone(), area().size);
            tree.set_children(follower, vec![leader]);
            children.push(follower);
        }
        let last = tree.create_leader(links[DEPTH].clone(), area().size);
        let content = chain(tree, shift);
        tree.set_children(last, vec![content]);
        children.push(last);
        let root = tree.create_transform(Transform::IDENTITY);
        tree.set_children(root, children);
        root
    });
}
