//! `LayerTree::flatten` hands an unchanged scene out again without walking
//! it, and records a changed one without disturbing lists already handed out.

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::*;
use std::sync::Arc;

fn row() -> Rect {
    Rect::from_origin_size(Offset::ZERO, Size::new(100., 20.))
}

fn picture(color: Color) -> DisplayList {
    let mut list = DisplayList::new();
    list.push(PaintCommand::Rect { rect: row(), color });
    list
}

/// A root transform over an opacity group holding two moved pictures.
struct Scene {
    tree: LayerTree,
    root: LayerId,
    opacity: LayerId,
    placed: [LayerId; 2],
    pictures: [LayerId; 2],
}

impl Scene {
    fn new() -> Self {
        let mut tree = LayerTree::new();
        let pictures = [
            tree.create_picture(picture(Color::WHITE), row()),
            tree.create_picture(picture(Color::BLACK), row()),
        ];
        let placed = [
            tree.create_transform(Transform::translation(Offset::new(0., 0.))),
            tree.create_transform(Transform::translation(Offset::new(0., 20.))),
        ];
        tree.set_children(placed[0], vec![pictures[0]]);
        tree.set_children(placed[1], vec![pictures[1]]);
        let opacity = tree.create_opacity(0.5);
        tree.set_children(opacity, placed);
        let root = tree.create_transform(Transform::IDENTITY);
        tree.set_children(root, vec![opacity]);
        tree.set_root(root);
        Self {
            tree,
            root,
            opacity,
            placed,
            pictures,
        }
    }

    /// Applies `change` and reports whether the next flatten differs from
    /// the one before it.
    fn changes(&mut self, change: impl FnOnce(&mut Self)) -> bool {
        let before = self.tree.flatten();
        change(self);
        let after = self.tree.flatten();
        !after.shares_buffer(&before) && after != before
    }
}

#[test]
fn an_unchanged_scene_is_handed_out_again() {
    let mut scene = Scene::new();
    let first = scene.tree.flatten();
    assert_eq!(scene.tree.flattened_pictures().len(), 2);
    let second = scene.tree.flatten();
    assert!(second.shares_buffer(&first));
    // What the first flatten observed still describes the scene.
    assert_eq!(scene.tree.flattened_pictures().len(), 2);
}

#[test]
fn an_update_that_writes_the_same_value_keeps_the_list() {
    let mut scene = Scene::new();
    let first = scene.tree.flatten();
    let placed = scene.placed[0];
    assert!(
        !scene
            .tree
            .update_transform(placed, Transform::translation(Offset::new(0., 0.)))
    );
    assert!(!scene.tree.update_opacity(scene.opacity, 0.5));
    assert!(scene.tree.flatten().shares_buffer(&first));
}

#[test]
fn every_kind_of_change_is_flattened() {
    let mut scene = Scene::new();
    assert!(scene.changes(|scene| {
        let placed = scene.placed[1];
        scene
            .tree
            .update_transform(placed, Transform::translation(Offset::new(4., 20.)));
    }));
    // Opacity changes deliberately leave the content generation alone.
    assert!(scene.changes(|scene| {
        scene.tree.update_opacity(scene.opacity, 0.25);
    }));
    assert!(scene.changes(|scene| {
        let layer = scene.pictures[0];
        scene
            .tree
            .update_picture(layer, picture(Color::rgba(1, 2, 3, 255)), row());
    }));
    assert!(scene.changes(|scene| {
        let reversed = vec![scene.placed[1], scene.placed[0]];
        scene.tree.set_children(scene.opacity, reversed);
    }));
    assert!(scene.changes(|scene| {
        let removed = scene.placed[0];
        scene
            .tree
            .set_children(scene.opacity, vec![scene.placed[1]]);
        scene.tree.remove(removed);
    }));
    assert!(scene.changes(|scene| {
        let layer = scene.tree.create_picture(picture(Color::WHITE), row());
        scene
            .tree
            .set_children(scene.root, vec![scene.opacity, layer]);
    }));
    assert!(scene.changes(|scene| {
        let blur = scene.tree.create_blur(GaussianBlur::new(2., 2.));
        scene.tree.set_children(blur, vec![scene.opacity]);
        scene.tree.set_root(blur);
    }));
}

#[test]
fn a_changed_scene_leaves_a_held_list_as_it_was() {
    let mut scene = Scene::new();
    let held = scene.tree.flatten();
    let snapshot = held.commands().to_vec();
    for step in 1..=4 {
        let placed = scene.placed[0];
        scene
            .tree
            .update_transform(placed, Transform::translation(Offset::new(step as f32, 0.)));
        let next = scene.tree.flatten();
        assert_ne!(next, held);
        assert_eq!(held.commands(), snapshot.as_slice());
    }
}

#[test]
fn buffers_are_recycled_without_leaking_into_published_lists() {
    let mut scene = Scene::new();
    // No reader holds a list across frames here, so each flatten records
    // into the buffer the one before last published.
    let mut expected_x = 0.;
    for step in 1..=6 {
        let placed = scene.placed[0];
        expected_x = step as f32;
        scene
            .tree
            .update_transform(placed, Transform::translation(Offset::new(expected_x, 0.)));
        let list = scene.tree.flatten();
        let moved = list.commands().iter().any(|command| {
            matches!(
                command,
                PaintCommand::PushTransform { transform }
                    if *transform == Transform::translation(Offset::new(expected_x, 0.))
            )
        });
        assert!(moved, "step {step} publishes its own transform");
        assert_eq!(list, scene.tree.flatten());
    }
    assert!(expected_x > 0.);
}

#[test]
fn reapplied_partition_markers_keep_the_list() {
    let mut scene = Scene::new();
    let partition = SurfacePartitionId::from_parts(3, 1);
    let layer = scene.placed[1];
    scene.tree.set_surface_partition(layer, Some(partition));
    assert!(scene.tree.has_surface_partitions());
    let first = scene.tree.flatten();
    assert!(first.commands().iter().any(
        |command| matches!(command, PaintCommand::PushSurfacePartition { id } if *id == partition)
    ));
    // A host clears and reapplies its markers before every flatten.
    scene.tree.clear_surface_partitions();
    assert!(!scene.tree.has_surface_partitions());
    scene.tree.set_surface_partition(layer, Some(partition));
    assert!(scene.tree.flatten().shares_buffer(&first));

    // A different marker, a moved marker and a dropped marker all change it.
    let other = SurfacePartitionId::from_parts(4, 1);
    assert!(scene.changes(|scene| {
        scene.tree.clear_surface_partitions();
        scene.tree.set_surface_partition(layer, Some(other));
    }));
    assert!(scene.changes(|scene| {
        scene.tree.clear_surface_partitions();
        let moved = scene.placed[0];
        scene.tree.set_surface_partition(moved, Some(other));
    }));
    assert!(scene.changes(|scene| scene.tree.clear_surface_partitions()));
    assert!(
        !scene
            .tree
            .flatten()
            .commands()
            .iter()
            .any(|command| matches!(command, PaintCommand::PushSurfacePartition { .. }))
    );
}

#[test]
fn a_follower_is_resolved_when_its_leader_appears() {
    let mut scene = Scene::new();
    let link = LayerLink::new();
    let follower = scene.tree.create_follower(FollowerLayer {
        link: link.clone(),
        show_when_unlinked: true,
        offset: Offset::ZERO,
        target_anchor: LayerAnchor::new(0., 0.),
        follower_anchor: LayerAnchor::new(0., 0.),
        size: Size::new(10., 10.),
    });
    let content = scene.tree.create_picture(picture(Color::WHITE), row());
    scene.tree.set_children(follower, vec![content]);
    scene
        .tree
        .set_children(scene.root, vec![scene.opacity, follower]);
    let unlinked = scene.tree.flatten();

    // The follower itself did not change, only what its link leads to.
    let leader = scene.tree.create_leader(link, Size::new(10., 10.));
    let moved = scene
        .tree
        .create_transform(Transform::translation(Offset::new(50., 60.)));
    scene.tree.set_children(moved, vec![leader]);
    scene
        .tree
        .set_children(scene.root, vec![scene.opacity, moved, follower]);
    let linked = scene.tree.flatten();
    assert_ne!(linked, unlinked);
    assert_eq!(scene.tree.flatten(), linked);
}

#[test]
fn lists_share_a_buffer_only_while_neither_records() {
    let list = picture(Color::WHITE);
    let mut copy = list.clone();
    assert!(copy.shares_buffer(&list));
    assert_eq!(copy, list);
    copy.push(PaintCommand::PopClip);
    assert!(!copy.shares_buffer(&list));
    assert_ne!(copy, list);
    assert!(!DisplayList::new().shares_buffer(&DisplayList::new()));
    assert_eq!(DisplayList::new(), DisplayList::new());
}

#[test]
fn picture_and_fade_frames_reuse_annotation_geometry_until_placement_changes() {
    let mut scene = Scene::new();
    let tree = &mut scene.tree;
    let region = tree.create_annotated_region(Annotation::new(42_i32), true, row().size);
    let clip = tree.create_clip_rect(row());
    tree.set_children(clip, vec![region]);
    tree.set_children(scene.placed[0], vec![clip, scene.pictures[0]]);
    let mut last = tree.flatten();
    let before = tree.diagnostics().annotation_passes;
    let point = Offset::new(4., 4.);
    let entries = tree.find_annotation_entries::<i32>(point);
    assert_eq!(entries[0].annotation, 42);
    for i in 0..16 {
        let color = if i % 2 == 0 {
            Color::BLACK
        } else {
            Color::WHITE
        };
        tree.update_picture(scene.pictures[0], picture(color), row());
        let next = tree.flatten();
        assert_ne!(last, next);
        assert_eq!(entries, tree.find_annotation_entries::<i32>(point));
        last = next;
    }
    for i in 1..10 {
        assert!(tree.update_opacity(scene.opacity, i as f32 / 20.));
        let _ = tree.flatten();
        assert_eq!(entries, tree.find_annotation_entries::<i32>(point));
    }
    assert_eq!(tree.diagnostics().annotation_passes - before, 0);
    // A pending geometry change must survive a later picture update.
    let shift = Offset::new(30., 0.);
    assert!(tree.update_transform(scene.placed[0], Transform::translation(shift)));
    tree.update_picture(scene.pictures[0], picture(Color::BLACK), row());
    assert_eq!(entries, tree.find_annotation_entries::<i32>(point));
    let _ = tree.flatten();
    assert_eq!(tree.find_annotation::<i32>(point), None);
    assert_eq!(entries, tree.find_annotation_entries::<i32>(point + shift));
    assert!(tree.update_clip(
        clip,
        Rect::from_origin_size(Offset::ZERO, Size::new(3., 4.))
    ));
    let _ = tree.flatten();
    assert_eq!(tree.find_annotation::<i32>(point + shift), None);
    assert_eq!(tree.find_annotation::<i32>(shift), Some(42));
    tree.remove(region);
    let _ = tree.flatten();
    assert!(tree.flattened_annotations().is_empty());
    assert_eq!(tree.find_annotation::<i32>(shift), None);
}

#[test]
fn filter_only_frames_keep_annotation_order_but_reordering_invalidates_it() {
    let mut tree = LayerTree::new();
    let blur = tree.create_blur(GaussianBlur::uniform(1.));
    let first = tree.create_annotated_region(Annotation::new(1_i32), false, Size::ZERO);
    let second = tree.create_annotated_region(Annotation::new(2_i32), false, Size::ZERO);
    let content = tree.create_picture(picture(Color::WHITE), row());
    tree.set_children(first, vec![content]);
    tree.set_children(blur, vec![first, second]);
    tree.set_root(blur);
    let before = tree.flatten();
    let passes = tree.diagnostics().annotation_passes;
    assert_eq!(tree.find_annotations::<i32>(Offset::ZERO), [2, 1]);
    assert!(tree.update_blur(blur, GaussianBlur::uniform(4.)));
    assert_ne!(before, tree.flatten());
    assert_eq!(tree.diagnostics().annotation_passes, passes);
    tree.set_children(blur, vec![second, first]);
    assert!(tree.update_blur(blur, GaussianBlur::uniform(2.)));
    let _ = tree.flatten();
    assert_eq!(tree.find_annotations::<i32>(Offset::ZERO), [1, 2]);
    assert_eq!(tree.diagnostics().annotation_passes, passes + 1);
}

#[test]
fn a_sparse_repaint_replaces_only_the_visible_picture() {
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let pictures: Vec<_> = (0..2048)
        .map(|_| tree.create_picture(picture(Color::WHITE), row()))
        .collect();
    tree.set_children(root, pictures.clone());
    tree.set_root(root);
    let initial = tree.flatten();
    let buffer = initial.commands().as_ptr();
    let mut revision = initial.revision();
    drop(initial);
    let placements = tree.flattened_pictures().to_vec();
    let before = tree.diagnostics();
    let mut retained = 0;
    for i in 0..32 {
        let index = (i * 131 + 2047) % pictures.len();
        let color = Color::rgba(160, i as u8, 12, 255);
        assert!(tree.update_picture_if_changed(pictures[index], &picture(color), row()));
        let list = tree.flatten();
        retained += usize::from(buffer == list.commands().as_ptr());
        assert_ne!(list.revision(), revision);
        revision = list.revision();
        assert_eq!(tree.flattened_pictures(), placements);
        let PaintCommand::Picture { picture: entry } = &list.commands()[index * 3 + 1] else {
            panic!("picture reference")
        };
        assert_eq!(entry.layer(), pictures[index]);
        assert_eq!(entry.display_list(), &picture(color));
        drop(list);
    }
    let copied = tree.diagnostics().layers_reused - before.layers_reused;
    eprintln!(
        "32 single edits in 2048 pictures: {copied} sibling spans copied, {retained} frames on first buffer"
    );
    assert_eq!(copied, 0);
    assert_eq!(retained, 32);
    let incremental = tree.flatten();
    tree.forget_flatten_reuse();
    let fresh = tree.flatten();
    assert_eq!(fresh, incremental);
    assert_eq!(fresh.revision(), revision);
    assert_eq!(tree.flattened_pictures(), placements);
}

#[test]
fn sharing_or_other_changes_keep_the_previous_frame_and_all_current_edits() {
    let mut tree = LayerTree::new();
    let root = tree.create_clip_rect(row());
    let a = tree.create_picture(picture(Color::WHITE), row());
    let b = tree.create_picture(picture(Color::BLACK), row());
    tree.set_children(root, vec![a, b]);
    tree.set_root(root);
    let held = tree.flatten();
    let old = held.expanded();
    tree.update_picture(a, picture(Color::BLACK), row());
    let current = tree.flatten();
    assert_ne!(held.revision(), current.revision());
    assert_eq!(held.expanded(), old);
    drop(current);

    let check = |tree: &mut LayerTree| {
        let scene = tree.flatten();
        let placements = tree.flattened_pictures().to_vec();
        tree.forget_flatten_reuse();
        assert_eq!(scene, tree.flatten());
        assert_eq!(placements, tree.flattened_pictures());
    };
    tree.update_picture(a, picture(Color::WHITE), row());
    tree.update_picture(b, picture(Color::WHITE), row());
    check(&mut tree);
    tree.update_picture(a, picture(Color::BLACK), row());
    tree.set_children(root, vec![b, a]);
    check(&mut tree);
    tree.update_picture(a, DisplayList::new(), row());
    check(&mut tree);
    tree.update_picture(a, picture(Color::WHITE), row());
    check(&mut tree);
    tree.update_picture(a, picture(Color::BLACK), row());
    tree.update_picture(
        a,
        picture(Color::WHITE),
        Rect::from_origin_size(Offset::new(0., 40.), row().size),
    );
    check(&mut tree);
    assert_eq!(tree.flattened_pictures().len(), 1);
    assert_eq!(held.expanded(), old);
}

#[test]
fn repeated_branches_update_every_occurrence() {
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let group = tree.create_transform(Transform::translation(Offset::new(0., 10.)));
    let leaf = tree.create_picture(picture(Color::WHITE), row());
    tree.set_children(group, vec![leaf]);
    tree.set_children(root, vec![group, group]);
    tree.set_root(root);
    let _ = tree.flatten();
    tree.update_picture(leaf, picture(Color::BLACK), row());
    let scene = tree.flatten().expanded();
    assert_eq!(
        scene
            .commands()
            .iter()
            .filter(|cmd| matches!(cmd, PaintCommand::Rect { color, .. } if *color == Color::BLACK))
            .count(),
        2
    );
}

#[test]
fn a_patch_preserves_cull_counts_and_notifies_composition_observers() {
    use std::{cell::Cell, rc::Rc};
    let mut tree = LayerTree::new();
    let root = tree.create_clip_rect(row());
    let leaf = tree.create_picture(picture(Color::WHITE), row());
    let far = tree.create_picture(
        picture(Color::BLACK),
        Rect::from_origin_size(Offset::new(0., 900.), row().size),
    );
    tree.set_children(root, vec![leaf, far]);
    tree.set_root(root);
    let calls = Rc::new(Cell::new(0));
    let _registration = tree
        .add_composition_callback(leaf, {
            let calls = calls.clone();
            move |_| calls.set(calls.get() + 1)
        })
        .unwrap();
    let first = tree.flatten();
    let buffer = first.commands().as_ptr();
    let revision = first.revision();
    drop(first);
    tree.update_picture(leaf, picture(Color::BLACK), row());
    tree.update_picture(leaf, picture(Color::WHITE), row());
    let second = tree.flatten();
    assert_eq!(second.commands().as_ptr(), buffer);
    assert_eq!(second.revision(), revision);
    assert_eq!(tree.diagnostics().layers_culled, 2);
    assert_eq!(calls.get(), 2);
}

#[test]
fn sparse_spans_keep_their_placements_across_page_removal_and_slot_reuse() {
    let mut tree = LayerTree::new();
    let first = tree.create_picture(picture(Color::WHITE), row());
    // Leave entire arena pages out of the rendered tree. The last two
    // pictures share a page, but their parent and the first picture don't.
    for _ in 0..127 {
        tree.create_transform(Transform::IDENTITY);
    }
    let middle = tree.create_picture(picture(Color::BLACK), row());
    let last = tree.create_picture(picture(Color::WHITE), row());
    for _ in 0..63 {
        tree.create_transform(Transform::IDENTITY);
    }
    let root = tree.create_transform(Transform::IDENTITY);
    tree.set_children(root, vec![first, middle, last]);
    tree.set_root(root);
    let original = tree.flatten();
    let held = original.expanded();
    tree.remove(middle);
    tree.set_children(root, vec![first, last]);
    let before = tree.diagnostics().layers_reused;
    let two = tree.flatten();
    assert_eq!(tree.diagnostics().layers_reused - before, 2);
    assert_eq!(tree.flattened_pictures().len(), 2);
    assert_eq!(tree.flattened_pictures()[1].layer, last);
    let before = two.expanded();
    tree.remove(last);
    tree.set_children(root, vec![first]);
    let one = tree.flatten();
    assert_eq!(tree.flattened_pictures().len(), 1);

    let replacement = tree.create_picture(picture(Color::rgba(4, 5, 6, 255)), row());
    let stale = [middle, last]
        .into_iter()
        .find(|old| old.raw() as u32 == replacement.raw() as u32)
        .expect("reused a released slot");
    assert_ne!(replacement, stale);
    tree.set_children(root, vec![replacement, first]);
    let changed = tree.flatten();
    assert_eq!(tree.flattened_pictures()[0].layer, replacement);
    assert_eq!(tree.flattened_pictures()[1].layer, first);
    assert_ne!(changed.expanded(), before);
    let placements = tree.flattened_pictures().to_vec();
    tree.remove(stale);
    tree.mark_layer_needs_composition(root);
    let before_reuse = tree.diagnostics().layers_reused;
    assert_eq!(changed, tree.flatten());
    assert_eq!(tree.diagnostics().layers_reused - before_reuse, 2);
    tree.forget_flatten_reuse();
    assert_eq!(changed, tree.flatten());
    assert_eq!(tree.flattened_pictures(), placements);
    assert_eq!(original.expanded(), held);
    assert_eq!(two.expanded(), before);
    assert_eq!(one.expanded().len(), 3);
}

#[test]
fn viewport_jumps_and_repaints_match_full_walks_across_span_pages() {
    let mut tree = LayerTree::new();
    let mut leaves = Vec::new();
    let rows: Vec<_> = (0..257)
        .map(|index| {
            let leaf = tree.create_picture(picture(Color::rgba(index as u8, 0, 0, 255)), row());
            leaves.push(leaf);
            let placed =
                tree.create_transform(Transform::translation(Offset::new(0., index as f32 * 20.)));
            tree.set_children(placed, vec![leaf]);
            placed
        })
        .collect();
    let scroll = tree.create_transform(Transform::IDENTITY);
    tree.set_children(scroll, rows);
    let viewport =
        tree.create_clip_rect(Rect::from_origin_size(Offset::ZERO, Size::new(100., 100.)));
    tree.set_children(viewport, vec![scroll]);
    tree.set_root(viewport);
    // Leave holes in both directions, then walk the dense prefix into
    // the first sparse page. Repaint after each move to exercise the
    // lookup up to the root, not just the walk recording its span.
    for (turn, start) in [0, 252, 97, 32, 4, 8, 12, 16, 20, 24, 28, 32, 0]
        .into_iter()
        .enumerate()
    {
        tree.update_transform(
            scroll,
            Transform::translation(Offset::new(0., -(start as f32) * 20.)),
        );
        let commands = tree.flatten().len();
        assert_eq!(tree.flattened_pictures().len(), 5);
        assert_eq!(tree.flattened_pictures()[2].layer, leaves[start + 2]);
        tree.update_picture(
            leaves[start + 2],
            picture(Color::rgba(64, 255, turn as u8, 255)),
            row(),
        );
        let repainted = tree.flatten();
        let placements = tree.flattened_pictures().to_vec();
        tree.forget_flatten_reuse();
        assert_eq!(repainted, tree.flatten());
        assert_eq!(placements, tree.flattened_pictures());
        assert_eq!(commands, repainted.len());
    }
}

/// Rows of three pictures in clips and transforms, as a list places them.
/// Each picture is given its color, or nothing to draw, and its bounds.
fn picture_rows(
    contents: &[(Option<Color>, Rect)],
    clips: &[Rect],
) -> (LayerTree, Vec<LayerId>, Vec<LayerId>) {
    let mut tree = LayerTree::new();
    let pictures: Vec<_> = contents
        .iter()
        .map(|&(color, bounds)| tree.create_picture(color.map(picture).unwrap_or_default(), bounds))
        .collect();
    let mut rows = Vec::new();
    let mut clip_ids = Vec::new();
    for (index, (chunk, &rect)) in pictures.chunks(3).zip(clips).enumerate() {
        let clip = tree.create_clip_rect(rect);
        tree.set_children(clip, chunk);
        let place = Transform::translation(Offset::new(0., index as f32 * 20.));
        let placed = tree.create_transform(place);
        tree.set_children(placed, vec![clip]);
        clip_ids.push(clip);
        rows.push(placed);
    }
    let root = tree.create_transform(Transform::IDENTITY);
    tree.set_children(root, rows);
    tree.set_root(root);
    (tree, pictures, clip_ids)
}

#[test]
fn several_repaints_replace_only_their_pictures_or_fall_back_together() {
    let half = Rect::from_origin_size(Offset::ZERO, Size::new(50., 20.));
    let mut contents = vec![(Some(Color::WHITE), row()); 600];
    let mut clips = vec![row(); 200];
    let (mut tree, pictures, clip_ids) = picture_rows(&contents, &clips);
    let mut shade = 0_u8;
    // A few repaints, frames of every size around the most that are
    // replaced in place, and everything at once.
    for count in [1, 2, 8, 100, 255, 256, 257, 600] {
        for besides in ["nothing", "reader", "emptied", "moved", "clipped"] {
            // Undo the last round's other change, then publish.
            contents[7] = (Some(Color::WHITE), row());
            contents[8] = (Some(Color::WHITE), row());
            clips[1] = row();
            tree.update_picture(pictures[7], picture(Color::WHITE), row());
            tree.update_picture(pictures[8], picture(Color::WHITE), row());
            tree.update_clip(clip_ids[1], row());
            let before = tree.flatten();
            let buffer = before.commands().as_ptr();
            let expanded = before.expanded();
            let held = (besides == "reader").then_some(before);

            shade = shade.wrapping_add(1);
            let color = Color::rgba(shade, 90, 12, 255);
            for i in 0..count {
                let index = (i * 7) % pictures.len();
                contents[index].0 = Some(color);
                tree.update_picture(pictures[index], picture(Color::BLACK), row());
                tree.update_picture(pictures[index], picture(color), row());
            }
            match besides {
                "emptied" => {
                    contents[7].0 = None;
                    tree.update_picture(pictures[7], DisplayList::new(), row());
                }
                "moved" => {
                    contents[8] = (Some(color), half);
                    tree.update_picture(pictures[8], picture(color), half);
                }
                "clipped" => {
                    clips[1] = half;
                    tree.update_clip(clip_ids[1], half);
                }
                _ => {}
            }
            let copied = tree.diagnostics().layers_reused;
            let list = tree.flatten();
            let walked = tree.diagnostics().layers_reused != copied;
            let in_place = !walked && list.commands().as_ptr() == buffer;
            if count < 200 {
                assert_eq!(in_place, besides == "nothing", "{count}, {besides}");
            }
            if let Some(held) = held {
                assert_eq!(held.expanded(), expanded, "a held frame was rewritten");
            }
            let (mut fresh, ..) = picture_rows(&contents, &clips);
            assert_eq!(
                list.expanded(),
                fresh.flatten().expanded(),
                "{count}, {besides}"
            );
            assert_eq!(
                tree.flattened_pictures().len(),
                fresh.flattened_pictures().len()
            );
        }
    }
}

#[test]
fn a_repaint_inside_a_popup_or_a_clip_replaces_only_its_picture() {
    use ClipCoverage::{AntiAlias, AntiAliasWithSaveLayer, HardEdge};
    let rrect = RRect::new(row(), CornerRadii::uniform(4.));
    let oval = || {
        let mut path = Path::builder();
        path.add_oval(row());
        Arc::new(path.build())
    };
    type Wrap<'a> = &'a dyn Fn(&mut LayerTree, &LayerLink) -> LayerId;
    let follower: Wrap = &|tree, link| {
        tree.create_follower(FollowerLayer {
            link: link.clone(),
            show_when_unlinked: false,
            offset: Offset::ZERO,
            target_anchor: LayerAnchor::new(0., 1.),
            follower_anchor: LayerAnchor::TOP_LEFT,
            size: row().size,
        })
    };
    // Whether the layer leaves the picture replaceable: a clip that isolates
    // its content into a texture keys that texture by the content.
    let wraps: [(&str, bool, Wrap); 9] = [
        ("follower", true, follower),
        ("image opacity", true, &|tree, _| {
            tree.create_image_opacity(0.5)
        }),
        ("hard rrect", true, &|tree, _| {
            tree.create_clip_rrect_with_coverage(rrect, HardEdge)
        }),
        ("smooth rect", true, &|tree, _| {
            tree.create_clip_rect_with_coverage(row(), AntiAlias)
        }),
        ("smooth rrect", true, &|tree, _| {
            tree.create_clip_rrect_with_coverage(rrect, AntiAlias)
        }),
        ("smooth oval", true, &|tree, _| {
            tree.create_clip_oval_with_coverage(row(), AntiAlias)
        }),
        ("smooth path", true, &|tree, _| {
            tree.create_clip_path_with_coverage(oval(), FillRule::NonZero, AntiAlias)
        }),
        ("isolated rrect", false, &|tree, _| {
            tree.create_clip_rrect_with_coverage(rrect, AntiAliasWithSaveLayer)
        }),
        ("opacity", false, &|tree, _| tree.create_opacity(1.)),
    ];
    for (name, replaced, wrap) in wraps {
        let mut tree = LayerTree::new();
        let link = LayerLink::new();
        let leader = tree.create_leader(link.clone(), row().size);
        let anchor = tree.create_picture(picture(Color::WHITE), row());
        tree.set_children(leader, vec![anchor]);
        let placed = tree.create_transform(Transform::translation(Offset::new(7., 30.)));
        tree.set_children(placed, vec![leader]);
        let shown = tree.create_picture(picture(Color::WHITE), row());
        let wrapped = wrap(&mut tree, &link);
        tree.set_children(wrapped, vec![shown]);
        let root = tree.create_transform(Transform::IDENTITY);
        tree.set_children(root, vec![placed, wrapped]);
        tree.set_root(root);
        // Lists are dropped at once: one a reader holds is never edited.
        let mut revision = tree.flatten().revision();
        let reused = tree.diagnostics().layers_reused;
        for shade in 1..4 {
            tree.update_picture(shown, picture(Color::rgba(shade, 2, 3, 255)), row());
            let repainted = tree.flatten().revision();
            assert_ne!(repainted, revision, "{name}");
            revision = repainted;
        }
        assert!(link.is_linked(), "{name}");
        // A walk copies the untouched sibling.
        let copied = tree.diagnostics().layers_reused - reused;
        assert_eq!(copied == 0, replaced, "{name}: {copied} spans copied");
        let placements = tree.flattened_pictures().to_vec();
        let last = tree.flatten();
        tree.forget_flatten_reuse();
        assert_eq!(last, tree.flatten(), "{name}");
        assert_eq!(placements, tree.flattened_pictures(), "{name}");
    }
}

#[test]
fn annotation_passes_follow_only_the_paths_to_annotated_layers() {
    let (mut tree, list, rows) = wrapped_rows(20);
    let bar = tree.create_annotated_region(Annotation::new(1_i32), true, row().size);
    let page = tree.create_transform(Transform::IDENTITY);
    tree.set_children(page, vec![list, bar]);
    tree.set_root(page);
    let _ = tree.flatten();
    assert_eq!(
        tree.diagnostics().annotation_visits,
        2,
        "the page and its bar"
    );

    // Two more under one row share the path above them.
    let marks = [2_i32, 3]
        .map(|mark| tree.create_annotated_region(Annotation::new(mark), true, Size::new(5., 5.)));
    let [placed, _, _, leaf] = rows[4];
    tree.set_children(placed, vec![leaf, marks[0], marks[1]]);
    let before = tree.diagnostics().annotation_visits;
    let _ = tree.flatten();
    assert_eq!(tree.diagnostics().annotation_visits - before, 6);
    let point = Offset::new(1., 81.);
    assert_eq!(tree.find_annotations::<i32>(point), [3, 2]);

    // A path that no longer leads to one is not followed again.
    for mark in marks {
        tree.remove(mark);
    }
    tree.set_children(placed, vec![leaf]);
    let before = tree.diagnostics().annotation_visits;
    let _ = tree.flatten();
    assert_eq!(tree.diagnostics().annotation_visits - before, 2);
    assert_eq!(tree.find_annotations::<i32>(point), Vec::<i32>::new());
    assert_eq!(tree.find_annotations::<i32>(Offset::new(1., 1.)), [1]);
}

/// `rows` placed rows in a clip that shows 40 of them, each with a picture
/// under two identity placements, as widgets that draw nothing add them.
/// Returns the list and, for each row, its layers from the row down.
fn wrapped_rows(rows: usize) -> (LayerTree, LayerId, Vec<[LayerId; 4]>) {
    let mut tree = LayerTree::new();
    let layers: Vec<_> = (0..rows)
        .map(|index| {
            let leaf = tree.create_picture(picture(Color::rgba(index as u8, 0, 0, 255)), row());
            let inner = tree.create_transform(Transform::IDENTITY);
            tree.set_children(inner, vec![leaf]);
            let outer = tree.create_transform(Transform::IDENTITY);
            tree.set_children(outer, vec![inner]);
            let place = Transform::translation(Offset::new(0., index as f32 * 20.));
            let placed = tree.create_transform(place);
            tree.set_children(placed, vec![outer]);
            [placed, outer, inner, leaf]
        })
        .collect();
    let list = tree.create_transform(Transform::IDENTITY);
    tree.set_children(list, layers.iter().map(|row| row[0]).collect::<Vec<_>>());
    let viewport =
        tree.create_clip_rect(Rect::from_origin_size(Offset::ZERO, Size::new(100., 800.)));
    tree.set_children(viewport, vec![list]);
    tree.set_root(viewport);
    (tree, list, layers)
}

#[test]
fn removing_rows_copies_the_rows_that_remain() {
    // Widgets remove a subtree from its leaves up; other owners remove only
    // the top of one. The last row lies outside the viewport.
    for (name, removed, leaves_first) in [
        ("shown, leaves first", 3, true),
        ("shown, from the top", 3, false),
        ("culled, leaves first", 59, true),
        ("culled, from the top", 59, false),
    ] {
        let (mut tree, list, mut rows) = wrapped_rows(60);
        let _ = tree.flatten();
        let leaf = rows[removed][3];
        let Some((LayerKind::Picture { display_list, .. }, _)) = tree.layer(leaf) else {
            panic!("a picture leaf")
        };
        let resource = Arc::downgrade(display_list);
        let mut layers = rows.remove(removed);
        if leaves_first {
            layers.reverse();
        }
        for layer in layers {
            tree.remove(layer);
        }
        assert!(
            resource.upgrade().is_none(),
            "{name}: the published scene lets go of a removed picture"
        );
        tree.set_children(list, rows.iter().map(|row| row[0]).collect::<Vec<_>>());
        let before = tree.diagnostics().layers_reused;
        let scene = tree.flatten();
        let copied = tree.diagnostics().layers_reused - before;
        let placements = tree.flattened_pictures().to_vec();
        assert!(placements.len() >= 39, "{name}");
        assert!(
            copied >= placements.len() as u64,
            "{name}: every row still drawn is copied"
        );
        tree.forget_flatten_reuse();
        assert_eq!(scene, tree.flatten(), "{name}");
        assert_eq!(placements, tree.flattened_pictures(), "{name}");
    }
}

#[test]
fn a_child_that_outlives_its_wrapper_is_drawn_in_its_place() {
    for depth in [1, 2] {
        let (mut tree, _, rows) = wrapped_rows(8);
        let _ = tree.flatten();
        let [placed, outer, inner, _] = rows[2];
        // The kept layer lands in the parent its commands were found in.
        let kept = rows[2][depth + 1];
        tree.remove(outer);
        if depth == 2 {
            tree.remove(inner);
        }
        tree.set_children(placed, vec![kept]);
        let scene = tree.flatten();
        assert_eq!(tree.flattened_pictures().len(), 8, "depth {depth}");
        tree.forget_flatten_reuse();
        assert_eq!(scene, tree.flatten(), "depth {depth}");
    }
}
