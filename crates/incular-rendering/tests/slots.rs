//! A transform layer that keeps moving, or an opacity layer that keeps
//! fading, becomes a slot: later updates change only the scene's slot table
//! while the recorded commands and their revision stay the same.

use incular_core::time::{Duration, Instant};
use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::*;

const ROW: f32 = 20.;

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::from_origin_size(Offset::new(x, y), Size::new(width, height))
}

fn row_picture(tree: &mut LayerTree, index: usize) -> LayerId {
    let bounds = rect(0., index as f32 * ROW, 100., ROW);
    let mut list = DisplayList::new();
    list.push(PaintCommand::Rect {
        rect: bounds,
        color: Color::WHITE,
    });
    tree.create_picture(list, bounds)
}

fn scrolled(y: f32) -> Transform {
    Transform::translation(Offset::new(0., -y))
}

/// A 100×100 viewport clip over a scrolled column of 40 rows.
struct List {
    tree: LayerTree,
    scroll: LayerId,
    clip: LayerId,
}

impl List {
    fn new() -> Self {
        let mut tree = LayerTree::new();
        let rows: Vec<_> = (0..40).map(|index| row_picture(&mut tree, index)).collect();
        let scroll = tree.create_transform(scrolled(0.));
        tree.set_children(scroll, rows);
        let clip = tree.create_clip_rect(rect(0., 0., 100., 100.));
        tree.set_children(clip, vec![scroll]);
        let root = tree.create_transform(Transform::IDENTITY);
        tree.set_children(root, vec![clip]);
        tree.set_root(root);
        Self { tree, scroll, clip }
    }

    fn scroll_to(&mut self, y: f32) -> DisplayList {
        assert!(self.tree.update_transform(self.scroll, scrolled(y)));
        self.tree.flatten()
    }
}

fn slot_markers(list: &DisplayList) -> usize {
    list.commands()
        .iter()
        .filter(|command| matches!(command, PaintCommand::PushSlot { .. }))
        .count()
}

#[test]
fn a_moving_transform_is_promoted_then_moves_through_the_table() {
    let mut list = List::new();
    let first = list.tree.flatten();
    assert_eq!(slot_markers(&first), 0);
    assert!(first.slot_table().is_none());

    // A single move changes the scene as it always did.
    let candidate = list.scroll_to(5.);
    assert_eq!(slot_markers(&candidate), 0);
    // Moving again records the layer as a slot.
    let promoted = list.scroll_to(10.);
    assert_eq!(slot_markers(&promoted), 1);
    assert_ne!(promoted.revision(), first.revision());
    let table = promoted.slot_table().expect("a recorded slot");
    assert_eq!(table.entry(1), SlotEntry::IDENTITY);

    // Later moves keep the commands and change only the table.
    let moved = list.scroll_to(25.);
    assert_eq!(moved.revision(), promoted.revision());
    assert_eq!(moved, promoted);
    let table = moved.slot_table().expect("table");
    assert_ne!(
        Some(table.revision()),
        promoted.slot_table().map(SlotTable::revision)
    );
    assert_eq!(table.entry(1).offset, Offset::new(0., -15.));
    assert_eq!(table.entry(1).opacity, 1.);
    assert_eq!(table.entry(0), SlotEntry::IDENTITY);
}

#[test]
fn a_slow_reader_keeps_its_original_slot_table_across_buffer_reuse() {
    let mut list = List::new();
    let _ = list.scroll_to(5.);
    let _ = list.scroll_to(10.);
    let held = list.scroll_to(15.);
    let original = held.slot_table().unwrap().clone();
    for y in 16..40 {
        let next = list.scroll_to(y as f32);
        let table = next.slot_table().unwrap();
        assert_ne!(table.revision(), original.revision());
        assert_eq!(table.entry(1).offset.y, 10. - y as f32);
    }
    assert_eq!(held.slot_table(), Some(&original));
}

#[test]
fn cancelled_slot_edits_preserve_the_presented_frame_key() {
    let mut list = List::new();
    let _ = list.scroll_to(5.);
    let before = list.scroll_to(10.);
    let key = |scene: &DisplayList| (scene.revision(), scene.slot_table().unwrap().revision());
    list.tree.update_transform(list.scroll, scrolled(15.));
    list.tree.update_transform(list.scroll, scrolled(10.));
    assert_eq!(key(&list.tree.flatten()), key(&before));
    let start = Instant::now() + Duration::from_secs(60);
    // An animation changes the frame key even when its starting offset
    // is identical to the previous placement.
    assert!(
        list.tree
            .animate_transform(list.scroll, scrolled(20.), timing(start, 300))
    );
    let animated = list.tree.flatten();
    assert_ne!(key(&animated), key(&before));
    assert!(
        list.tree
            .animate_transform(list.scroll, scrolled(20.), timing(start, 400))
    );
    assert_ne!(key(&list.tree.flatten()), key(&animated));
}

#[test]
fn a_held_table_keeps_its_entries_when_a_later_move_reuses_storage() {
    let mut list = List::new();
    let _ = list.tree.flatten();
    list.scroll_to(5.);
    let at = |list: &DisplayList| list.slot_table().expect("table").entry(1).offset.y;
    let ten = list.scroll_to(10.);
    let fifteen = list.scroll_to(15.);
    // Every earlier list is still held, so this move needs a table of its own.
    let twenty = list.scroll_to(20.);
    assert_eq!((at(&ten), at(&fifteen), at(&twenty)), (0., -5., -10.));
    // Once no list holds the table two moves back, the next move refills it.
    drop(ten);
    drop(fifteen);
    let twenty_five = list.scroll_to(25.);
    let thirty = list.scroll_to(30.);
    assert_eq!(
        (at(&twenty), at(&twenty_five), at(&thirty)),
        (-10., -15., -20.)
    );
    let revisions =
        [&twenty, &twenty_five, &thirty].map(|list| list.slot_table().expect("table").revision());
    assert_ne!(revisions[0], revisions[1]);
    assert_ne!(revisions[1], revisions[2]);
    assert_ne!(revisions[0], revisions[2]);
}

#[test]
fn table_moves_report_moved_picture_placements() {
    let mut list = List::new();
    let _ = list.tree.flatten();
    list.scroll_to(5.);
    list.scroll_to(10.);
    let recorded: Vec<_> = list.tree.flattened_pictures().to_vec();
    list.scroll_to(30.);
    let moved = list.tree.flattened_pictures();
    // Rows 0 to 5 showed at 10; rows 1 to 6 show at 30.
    assert_eq!((recorded.len(), moved.len()), (6, 6));
    for (before, after) in recorded[1..].iter().zip(moved) {
        assert_eq!(after.layer, before.layer);
        assert_eq!(
            after.world_bounds.origin,
            before.world_bounds.origin + Offset::new(0., -20.)
        );
        // The viewport clip stays where it is, without the overscan.
        assert_eq!(after.active_clip, Some(rect(0., 0., 100., 100.)));
    }
}

#[test]
fn content_culled_by_the_overscan_is_recorded_again_once_reachable() {
    let mut list = List::new();
    let _ = list.tree.flatten();
    list.scroll_to(90.);
    let promoted = list.scroll_to(100.);
    // The viewport grows by half its extent while the slot is recorded.
    // Rows 2 through 12 meet -50..150 and are recorded, but only rows 5
    // to 9, which the viewport shows, are reported.
    assert_eq!(list.tree.flattened_pictures().len(), 5);
    let rows = |list: &List| -> Vec<_> {
        list.tree
            .flattened_pictures()
            .iter()
            .map(|picture| picture.world_bounds.origin.y)
            .collect()
    };
    assert_eq!(rows(&list), [0., 20., 40., 60., 80.]);
    // Within the overscan the scene only moves.
    let within = list.scroll_to(150.);
    assert_eq!(within.revision(), promoted.revision());
    // Rows 10 to 12 came into view from the overscan.
    assert_eq!(rows(&list), [-10., 10., 30., 50., 70., 90.]);
    // Past it, rows the walk culled could show: record again.
    let past = list.scroll_to(151.);
    assert_ne!(past.revision(), promoted.revision());
    let table = past.slot_table().expect("still a slot");
    assert_eq!(table.entry(1), SlotEntry::IDENTITY);
}

#[test]
fn a_changed_linear_part_records_the_scene_again() {
    let mut list = List::new();
    let _ = list.tree.flatten();
    list.scroll_to(5.);
    let promoted = list.scroll_to(10.);
    list.tree
        .update_transform(list.scroll, Transform::scale(2.).then(scrolled(10.)));
    let scaled = list.tree.flatten();
    assert_ne!(scaled.revision(), promoted.revision());
}

#[test]
fn other_changes_record_the_scene_with_the_slot_at_rest() {
    let mut list = List::new();
    let _ = list.tree.flatten();
    list.scroll_to(10.);
    list.scroll_to(20.);
    list.tree.update_clip(list.clip, rect(0., 0., 100., 80.));
    list.tree.mark_layer_needs_composition(list.clip);
    let recorded = list.tree.flatten();
    assert_eq!(slot_markers(&recorded), 1);
    assert_eq!(
        recorded.slot_table().expect("table").entry(1),
        SlotEntry::IDENTITY
    );
}

#[test]
fn a_repaint_beside_a_moving_slot_replaces_only_its_picture() {
    fn labelled() -> (List, LayerId) {
        let mut list = List::new();
        let label = row_picture(&mut list.tree, 0);
        let root = list.tree.root().expect("root");
        list.tree.set_children(root, vec![list.clip, label]);
        let _ = list.tree.flatten();
        list.scroll_to(10.);
        list.scroll_to(20.);
        (list, label)
    }
    fn painted(shade: u8) -> DisplayList {
        let mut picture = DisplayList::new();
        picture.push(PaintCommand::Rect {
            rect: rect(0., 0., 100., ROW),
            color: Color::rgba(shade, 0, 0, 255),
        });
        picture
    }
    fn bounds(tree: &LayerTree) -> Vec<Rect> {
        tree.flattened_pictures()
            .iter()
            .map(|picture| picture.world_bounds)
            .collect()
    }
    let area = rect(0., 0., 100., ROW);
    let (mut list, label) = labelled();
    // Moves alike, without the repaints.
    let (mut moved, moved_label) = labelled();
    let buffer = list.tree.flatten().commands().as_ptr();
    for shade in 1..6 {
        let y = 20. + f32::from(shade);
        list.tree.update_transform(list.scroll, scrolled(y));
        list.tree.update_picture(label, painted(shade), area);
        let patched = list.tree.flatten();
        assert_eq!(patched.commands().as_ptr(), buffer, "replaced in place");

        let expected = moved.scroll_to(y);
        assert_eq!(
            patched.slot_table().expect("table").entry(1),
            expected.slot_table().expect("table").entry(1)
        );
        assert_eq!(bounds(&list.tree), bounds(&moved.tree));
        let mut expected = expected.expanded().commands().to_vec();
        let rect = expected
            .iter_mut()
            .rfind(|command| matches!(command, PaintCommand::Rect { .. }))
            .expect("the label is drawn last");
        *rect = painted(shade).commands()[0].clone();
        assert_eq!(patched.expanded().commands(), expected, "frame {shade}");
    }
    // The next full walk still sees that the slot moved.
    moved.tree.update_picture(moved_label, painted(5), area);
    let walk = |list: &mut List| {
        list.tree.update_clip(list.clip, rect(0., 0., 100., 80.));
        list.tree.flatten()
    };
    let (patched, expected) = (walk(&mut list), walk(&mut moved));
    assert_eq!(patched.expanded(), expected.expanded());
    assert_eq!(
        patched.slot_table().expect("table").entry(1),
        SlotEntry::IDENTITY
    );
    // At rest, repaints walk the scene until the slot is demoted.
    for shade in 10..14 {
        list.tree.update_picture(label, painted(shade), area);
        let _ = list.tree.flatten();
    }
    assert_eq!(slot_markers(&list.tree.flatten()), 0);
}

#[test]
fn a_slot_that_sits_still_is_demoted() {
    let mut list = List::new();
    let _ = list.tree.flatten();
    list.scroll_to(10.);
    list.scroll_to(20.);
    for _ in 0..3 {
        list.tree.mark_layer_needs_composition(list.clip);
        let _ = list.tree.flatten();
    }
    let rested = list.tree.flatten();
    assert_eq!(slot_markers(&rested), 0);
    assert!(rested.slot_table().is_none());
}

#[test]
fn a_fading_opacity_layer_fades_through_the_table() {
    let mut tree = LayerTree::new();
    let row = row_picture(&mut tree, 0);
    let fade = tree.create_opacity(0.5);
    tree.set_children(fade, vec![row]);
    tree.set_root(fade);
    let _ = tree.flatten();
    assert!(tree.update_opacity(fade, 0.55));
    let first = tree.flatten();
    assert!(tree.update_opacity(fade, 0.6));
    let promoted = tree.flatten();
    assert_ne!(promoted.revision(), first.revision());
    assert!(matches!(
        promoted.commands().first(),
        Some(PaintCommand::PushSlot {
            slot: 1,
            kind: SlotKind::Opacity
        })
    ));
    assert!(tree.update_opacity(fade, 0.75));
    let faded = tree.flatten();
    assert_eq!(faded.revision(), promoted.revision());
    assert_eq!(faded.slot_table().expect("table").entry(1).opacity, 0.75);
    // Fully opaque content draws without a group: record again.
    assert!(tree.update_opacity(fade, 1.));
    assert_ne!(tree.flatten().revision(), promoted.revision());
}

#[test]
fn a_slot_inside_an_isolated_group_is_not_recorded() {
    let mut list = List::new();
    let root = list.tree.create_opacity(0.5);
    list.tree.set_children(root, vec![list.clip]);
    list.tree.set_root(root);
    let _ = list.tree.flatten();
    let first = list.scroll_to(10.);
    let second = list.scroll_to(20.);
    assert_eq!(slot_markers(&second), 0);
    assert_ne!(second.revision(), first.revision());
}

#[test]
fn a_slot_holding_an_isolated_group_records_every_move() {
    let mut list = List::new();
    let blur = list.tree.create_blur(GaussianBlur::new(2., 2.));
    let row = row_picture(&mut list.tree, 0);
    list.tree.set_children(blur, vec![row]);
    let mut rows: Vec<_> = (0..40)
        .map(|index| row_picture(&mut list.tree, index))
        .collect();
    rows.push(blur);
    list.tree.set_children(list.scroll, rows);
    let _ = list.tree.flatten();
    let first = list.scroll_to(10.);
    let second = list.scroll_to(20.);
    assert_ne!(second.revision(), first.revision());
    let third = list.scroll_to(30.);
    assert_ne!(third.revision(), second.revision());
    assert_eq!(slot_markers(&third), 0);
}

#[test]
fn a_removed_slot_layer_leaves_no_slot_behind() {
    let mut list = List::new();
    let _ = list.tree.flatten();
    list.scroll_to(10.);
    list.scroll_to(20.);
    list.tree.set_children(list.clip, Vec::new());
    list.tree.remove(list.scroll);
    let scene = list.tree.flatten();
    assert_eq!(slot_markers(&scene), 0);
    assert!(scene.slot_table().is_none());
}

fn timing(start: Instant, millis: u64) -> SlotTiming {
    SlotTiming::linear(start, Duration::from_millis(millis))
}

#[test]
fn replay_deadlines_preserve_staggered_endpoints_gaps_and_delayed_jumps() {
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let start = Instant::now() + Duration::from_secs(60);
    let at = |ms| start + Duration::from_millis(ms);
    let rows = [(0, 50), (5, 0), (100, 25)].map(|(delay, duration)| {
        let picture = row_picture(&mut tree, 0);
        let row = tree.create_transform(Transform::IDENTITY);
        tree.set_children(row, vec![picture]);
        assert!(tree.animate_transform(row, scrolled(1.), timing(at(delay), duration)));
        row
    });
    tree.set_children(root, rows);
    tree.set_root(root);
    let scene = tree.flatten();
    let table = scene.slot_table().unwrap();
    let next = |ms| table.next_animation_tick(at(ms), Duration::from_millis(16));
    assert_eq!(next(0), Some(at(5)));
    assert_eq!(next(5), Some(at(21)));
    assert_eq!(next(45), Some(at(50)));
    assert_eq!(next(50), Some(at(116)));
    assert_eq!(next(110), Some(at(125)));
    assert_eq!(next(125), None);
    assert_eq!(tree.slot_animations_end(), Some(at(125)));

    tree.update_transform(rows[2], scrolled(2.));
    assert_eq!(tree.slot_animations_end(), Some(at(50)));
    assert_eq!(
        tree.flatten().slot_table().unwrap().animations_end(),
        Some(at(50))
    );
    assert_eq!(table.animations_end(), Some(at(125)));
}

#[test]
fn an_animated_transform_moves_through_the_table_from_its_first_frame() {
    let mut list = List::new();
    let first = list.tree.flatten();
    let start = Instant::now() + Duration::from_secs(60);
    assert!(
        list.tree
            .animate_transform(list.scroll, scrolled(40.), timing(start, 200))
    );
    let animated = list.tree.flatten();
    assert_eq!(slot_markers(&animated), 1);
    assert_ne!(animated.revision(), first.revision());
    // Recorded where the animation ends, starting 40 px lower.
    let table = animated.slot_table().expect("table");
    assert_eq!(table.entry(1).offset, Offset::new(0., 40.));
    let animation = table.animation(1).expect("animation");
    assert_eq!(animation.end, SlotEntry::IDENTITY);
    assert_eq!(
        table.entry_at(1, start + Duration::from_millis(100)).offset,
        Offset::new(0., 20.)
    );
    assert_eq!(
        table.entry_at(1, start + Duration::from_secs(1)),
        SlotEntry::IDENTITY
    );
    assert_eq!(
        list.tree.slot_animations_end(),
        Some(start + Duration::from_millis(200))
    );
    assert!(table.is_animating(start));
    // Flattening again while it runs hands out the same scene.
    let again = list.tree.flatten();
    assert_eq!(again.revision(), animated.revision());
    assert_eq!(
        again.slot_table().map(SlotTable::revision),
        Some(table.revision())
    );
}

#[test]
fn retargeting_starts_from_where_the_running_animation_is() {
    let mut list = List::new();
    let _ = list.tree.flatten();
    let start = Instant::now() + Duration::from_secs(60);
    assert!(
        list.tree
            .animate_transform(list.scroll, scrolled(40.), timing(start, 200))
    );
    let animated = list.tree.flatten();
    let halfway = start + Duration::from_millis(100);
    assert!(
        list.tree
            .animate_transform(list.scroll, scrolled(0.), timing(halfway, 100))
    );
    let retargeted = list.tree.flatten();
    assert_eq!(retargeted.revision(), animated.revision());
    let table = retargeted.slot_table().expect("table");
    // Halfway at 20 px scrolled, which is 20 px below the recorded 40.
    assert_eq!(table.entry(1).offset, Offset::new(0., 20.));
    assert_eq!(
        table.animation(1).expect("animation").end.offset,
        Offset::new(0., 40.)
    );
}

#[test]
fn an_ordinary_update_ends_a_running_animation() {
    let mut list = List::new();
    let _ = list.tree.flatten();
    let start = Instant::now() + Duration::from_secs(60);
    assert!(
        list.tree
            .animate_transform(list.scroll, scrolled(40.), timing(start, 200))
    );
    let animated = list.tree.flatten();
    let moved = list.scroll_to(30.);
    assert_eq!(moved.revision(), animated.revision());
    let table = moved.slot_table().expect("table");
    assert!(table.animation(1).is_none());
    assert_eq!(table.entry(1).offset, Offset::new(0., 10.));
    assert_eq!(list.tree.slot_animations_end(), None);
}

#[test]
fn an_animation_past_the_overscan_jumps_to_its_end() {
    let mut list = List::new();
    let _ = list.tree.flatten();
    let start = Instant::now() + Duration::from_secs(60);
    // The viewport is 100 tall; the overscan reaches 50 beyond it.
    assert!(
        list.tree
            .animate_transform(list.scroll, scrolled(200.), timing(start, 200))
    );
    let jumped = list.tree.flatten();
    let table = jumped.slot_table().expect("table");
    assert!(table.animation(1).is_none());
    assert_eq!(table.entry(1), SlotEntry::IDENTITY);
}

#[test]
fn a_scaling_change_is_not_animated() {
    let mut list = List::new();
    let _ = list.tree.flatten();
    let start = Instant::now();
    assert!(
        !list
            .tree
            .animate_transform(list.scroll, Transform::scale(2.), timing(start, 200))
    );
    assert_eq!(list.tree.slot_animations_end(), None);
}

const EASE: SlotCurve = SlotCurve::Cubic {
    x1: 0.25,
    y1: 0.1,
    x2: 0.25,
    y2: 1.,
};

#[test]
fn an_animated_fade_carries_both_alphas() {
    let mut tree = LayerTree::new();
    let row = row_picture(&mut tree, 0);
    let fade = tree.create_opacity(0.2);
    tree.set_children(fade, vec![row]);
    tree.set_root(fade);
    let _ = tree.flatten();
    let start = Instant::now() + Duration::from_secs(60);
    let timing = SlotTiming {
        start,
        duration: Duration::from_millis(300),
        curve: EASE,
    };
    assert!(tree.animate_opacity(fade, 0.8, timing));
    let scene = tree.flatten();
    let table = scene.slot_table().expect("table");
    assert!((table.entry(1).opacity - 0.2).abs() < 1e-6);
    let animation = table.animation(1).expect("animation");
    assert!((animation.end.opacity - 0.8).abs() < 1e-6);
    // Flutter's `Curves.ease` at the midpoint.
    let eased = EASE.transform(0.5);
    assert!((eased - 0.8024).abs() < 2e-3, "{eased}");
    let halfway = table
        .entry_at(1, start + Duration::from_millis(150))
        .opacity;
    assert!((halfway - (0.2 + 0.6 * eased)).abs() < 1e-5, "{halfway}");
}

#[test]
fn an_animation_inside_an_isolated_group_is_refused() {
    // A recording could not carry it: the caller must animate frame by frame.
    let mut list = List::new();
    let root = list.tree.create_opacity(0.5);
    list.tree.set_children(root, vec![list.clip]);
    list.tree.set_root(root);
    let _ = list.tree.flatten();
    let start = Instant::now();
    assert!(
        !list
            .tree
            .animate_transform(list.scroll, scrolled(20.), timing(start, 200))
    );
    assert_eq!(list.tree.slot_animations_end(), None);

    let mut tree = LayerTree::new();
    let row = row_picture(&mut tree, 0);
    let fade = tree.create_opacity(0.2);
    let group = tree.create_opacity(0.5);
    tree.set_children(fade, vec![row]);
    tree.set_children(group, vec![fade]);
    tree.set_root(group);
    let _ = tree.flatten();
    assert!(!tree.animate_opacity(fade, 0.8, timing(start, 200)));
    let scene = tree.flatten();
    assert_eq!(slot_markers(&scene), 0);
    assert!(scene.commands().iter().any(|command| matches!(
        command,
        PaintCommand::PushOpacity { alpha, .. } if (*alpha - 0.2).abs() < 1e-6
    )));
}

#[test]
fn a_parent_move_updates_every_descendant_and_preserves_a_sibling_animation() {
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let group = tree.create_transform(Transform::IDENTITY);
    let [first, second, sibling] = [0, 1, 2].map(|i| {
        let picture = row_picture(&mut tree, i);
        let row = tree.create_transform(Transform::IDENTITY);
        tree.set_children(row, vec![picture]);
        row
    });
    tree.set_children(group, vec![first, second]);
    tree.set_children(root, vec![group, sibling]);
    tree.set_root(root);
    for y in [1., 2.] {
        for id in [group, first, second, sibling] {
            tree.update_transform(id, scrolled(y));
        }
        let _ = tree.flatten();
    }
    let start = Instant::now() + Duration::from_secs(60);
    assert!(tree.animate_transform(sibling, scrolled(12.), timing(start, 200)));
    let before = tree.flatten();
    tree.update_transform(second, scrolled(5.));
    tree.update_transform(group, scrolled(9.));
    let after = tree.flatten();
    assert_eq!(before.revision(), after.revision());
    let slots = after.slot_table().unwrap();
    assert_eq!(slots.entry(1).offset.y, -7.);
    assert_eq!(slots.entry(2).offset.y, -7.);
    assert_eq!(slots.entry(3).offset.y, -10.);
    assert_eq!(
        slots.animation(4),
        before.slot_table().unwrap().animation(4)
    );
    assert_eq!(slots.animation(4).unwrap().end.offset.y, -10.);
}

#[test]
fn a_nested_slot_follows_its_parents_animation() {
    let mut list = List::new();
    let slide = list.tree.create_transform(Transform::IDENTITY);
    list.tree.set_children(slide, vec![list.clip]);
    list.tree.set_root(slide);
    let _ = list.tree.flatten();
    let start = Instant::now() + Duration::from_secs(60);
    let timing = SlotTiming {
        start,
        duration: Duration::from_millis(300),
        curve: EASE,
    };
    let right = Transform::translation(Offset::new(30., 0.));
    assert!(list.tree.animate_transform(slide, right, timing));
    // The list scrolls along the same clock.
    assert!(
        list.tree
            .animate_transform(list.scroll, scrolled(20.), timing)
    );
    let scene = list.tree.flatten();
    assert_eq!(slot_markers(&scene), 2);
    let table = scene.slot_table().expect("table");
    assert_eq!(table.entry(1).offset, Offset::new(-30., 0.));
    assert_eq!(table.entry(2).offset, Offset::new(-30., 20.));
    assert_eq!(table.animation(2).expect("inner").end.offset, Offset::ZERO);
    // On another clock, the inner animation ends at once and the inner
    // slot only follows the outer one.
    let later = SlotTiming {
        start: start + Duration::from_millis(10),
        ..timing
    };
    assert!(
        list.tree
            .animate_transform(list.scroll, scrolled(0.), later)
    );
    let scene = list.tree.flatten();
    let table = scene.slot_table().expect("table");
    assert_eq!(table.entry(2).offset, Offset::new(-30., 20.));
    let inner = table.animation(2).expect("inherited");
    assert_eq!(inner.timing, timing);
    assert_eq!(inner.end.offset, Offset::new(0., 20.));
}

#[test]
fn opacity_animations_stay_inside_the_open_interval() {
    let mut tree = LayerTree::new();
    let row = row_picture(&mut tree, 0);
    let fade = tree.create_opacity(0.5);
    tree.set_children(fade, vec![row]);
    tree.set_root(fade);
    let _ = tree.flatten();
    let start = Instant::now();
    assert!(!tree.animate_opacity(fade, 1., timing(start, 100)));
    assert!(!tree.animate_opacity(fade, 0., timing(start, 100)));
}

/// Rect origins of an expanded list, with transforms folded.
fn expanded_rects(list: &DisplayList) -> Vec<Offset> {
    let expanded = list.expanded();
    assert!(expanded.slot_table().is_none());
    let mut transforms = vec![Transform::IDENTITY];
    let mut origins = Vec::new();
    for command in expanded.commands() {
        match command {
            PaintCommand::PushTransform { transform } => {
                let world = *transforms.last().unwrap();
                transforms.push(world.then(*transform));
            }
            PaintCommand::PopTransform => {
                transforms.pop();
            }
            PaintCommand::PushSlot { .. } | PaintCommand::PopSlot => {
                panic!("expanded lists apply their slots")
            }
            PaintCommand::Rect { rect, .. } => {
                origins.push(transforms.last().unwrap().transform_point(rect.origin));
            }
            _ => {}
        }
    }
    origins
}

#[test]
fn an_expanded_list_applies_its_slots() {
    let mut list = List::new();
    let slide = list.tree.create_transform(Transform::scale(2.));
    list.tree.set_children(slide, vec![list.clip]);
    list.tree.set_root(slide);
    let _ = list.tree.flatten();
    list.scroll_to(5.);
    let promoted = list.scroll_to(10.);
    assert_eq!(expanded_rects(&promoted)[0], Offset::new(0., -20.));
    // A table move: 20 more local pixels are 40 world pixels under the scale.
    let moved = list.scroll_to(30.);
    assert_eq!(moved.revision(), promoted.revision());
    assert_eq!(expanded_rects(&moved)[0], Offset::new(0., -60.));
}

#[test]
fn an_expanded_list_takes_the_slot_alpha() {
    let mut tree = LayerTree::new();
    let row = row_picture(&mut tree, 0);
    let fade = tree.create_opacity(0.5);
    tree.set_children(fade, vec![row]);
    tree.set_root(fade);
    let _ = tree.flatten();
    tree.update_opacity(fade, 0.4);
    tree.update_opacity(fade, 0.3);
    let _ = tree.flatten();
    tree.update_opacity(fade, 0.2);
    let faded = tree.flatten();
    let alphas: Vec<f32> = faded
        .expanded()
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::PushOpacity { alpha, .. } => Some(*alpha),
            _ => None,
        })
        .collect();
    assert_eq!(alphas, [0.2]);
}

#[test]
fn translation_slots_republish_annotations_even_without_new_commands() {
    let mut tree = LayerTree::new();
    let row = row_picture(&mut tree, 0);
    let region = tree.create_annotated_region(Annotation::new(7_i32), true, Size::new(100., ROW));
    tree.set_children(region, vec![row]);
    let scroll = tree.create_transform(Transform::IDENTITY);
    tree.set_children(scroll, vec![region]);
    tree.set_root(scroll);
    let _ = tree.flatten();
    let start = Instant::now() + Duration::from_secs(60);
    assert!(tree.animate_transform(scroll, scrolled(5.), timing(start, 200)));
    let first = tree.flatten();
    assert_eq!(slot_markers(&first), 1);
    let point = Offset::new(4., 11.);
    assert_eq!(tree.find_annotation::<i32>(point), Some(7));
    let count = tree.diagnostics().annotation_passes;
    assert!(tree.animate_transform(scroll, scrolled(10.), timing(start, 200)));
    let second = tree.flatten();
    assert_eq!(first.revision(), second.revision());
    assert_eq!(tree.find_annotation::<i32>(point), None);
    assert!(tree.update_transform(scroll, scrolled(3.)));
    assert_eq!(tree.flatten().revision(), first.revision());
    assert_eq!(tree.find_annotation::<i32>(point), Some(7));
    assert_eq!(tree.diagnostics().annotation_passes - count, 2);
}

#[test]
fn placement_only_descendants_do_not_publish_an_empty_affine_slot() {
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let host = tree.create_transform(Transform::IDENTITY);
    tree.set_children(root, vec![host]);
    tree.set_root(root);
    tree.update_transform(root, Transform::scale(2.));
    let list = tree.flatten();
    assert!(list.commands().is_empty());
    assert!(list.slot_table().is_none());

    let picture = row_picture(&mut tree, 0);
    tree.set_children(host, vec![picture]);
    tree.update_transform(root, Transform::scale(3.));
    assert_eq!(slot_markers(&tree.flatten()), 1);
    assert_eq!(tree.flattened_pictures().len(), 1);
}

#[test]
fn first_zoom_keeps_culling_when_an_offscreen_row_requires_isolation() {
    let mut list = List::new();
    let _ = list.tree.flatten();
    let mut rows = list.tree.layer(list.scroll).unwrap().1.to_vec();
    let fade = list.tree.create_opacity(0.5);
    let picture = row_picture(&mut list.tree, rows.len());
    list.tree.set_children(fade, vec![picture]);
    rows.push(fade);
    list.tree.set_children(list.scroll, rows);
    list.tree
        .update_transform(list.scroll, Transform::scale(2.));
    let zoom = list.tree.flatten();
    assert_eq!(slot_markers(&zoom), 0);
    assert_eq!(list.tree.flattened_pictures().len(), 3);
    assert!(list.tree.update_opacity(fade, 1.));
    list.tree
        .update_transform(list.scroll, Transform::scale(1.5));
    assert_eq!(slot_markers(&list.tree.flatten()), 1);
    assert!(list.tree.update_opacity(fade, 0.75));
    assert_eq!(slot_markers(&list.tree.flatten()), 0);
}

#[test]
fn affine_slots_recompute_exact_bounds_annotations_and_nested_offsets() {
    let mut tree = LayerTree::new();
    let row = row_picture(&mut tree, 1);
    let region = tree.create_annotated_region(Annotation::new(42_i32), true, Size::new(100., 40.));
    tree.set_children(region, vec![row]);
    let child = tree.create_transform(Transform::IDENTITY);
    tree.set_children(child, vec![region]);
    let parent = tree.create_transform(Transform::IDENTITY);
    tree.set_children(parent, vec![child]);
    tree.set_root(parent);
    let _ = tree.flatten();
    tree.update_transform(parent, Transform::scale(2.));
    tree.update_transform(child, Transform::scale(0.5));
    let promoted = tree.flatten();
    assert_eq!(slot_markers(&promoted), 2);
    assert_eq!(tree.find_annotation::<i32>(Offset::new(4., 8.)), Some(42));
    let outer = Transform::from_coefficients([0., 1., -1., 0., 110., 15.]);
    let inner = Transform::from_coefficients([-1., 0.25, 0., 1., 110., 8.]);
    tree.update_transform(parent, outer);
    tree.update_transform(child, inner);
    let scene = tree.flatten();
    assert_eq!(scene.revision(), promoted.revision());
    let world = outer.then(inner);
    let local = rect(0., ROW, 100., ROW);
    assert_eq!(
        expanded_rects(&scene),
        [world.transform_point(local.origin)]
    );
    assert_eq!(
        tree.flattened_pictures()[0].world_bounds,
        world.try_transform_rect_bbox(local).unwrap()
    );
    assert_eq!(tree.find_annotation::<i32>(Offset::new(4., 8.)), None);
    assert_eq!(
        tree.find_annotation::<i32>(world.transform_point(Offset::new(4., 8.))),
        Some(42)
    );

    let start = Instant::now() + Duration::from_secs(60);
    let target = Transform::translation(Offset::new(20., 0.)).then(inner);
    assert!(tree.animate_transform(child, target, timing(start, 200)));
    let animated = tree.flatten();
    let table = animated.slot_table().unwrap();
    let at = |ms| table.placement(2, table.entry_at(2, start + Duration::from_millis(ms)));
    assert_eq!(at(0), world);
    assert_eq!(
        at(100),
        Transform::translation(Offset::new(0., 10.)).then(world)
    );
    assert_eq!(at(200), outer.then(target));
    // A singular placement is never replayed as an invertible matrix.
    tree.update_transform(parent, Transform::scale(0.));
    assert!(tree.flatten().is_empty());
    assert!(tree.flattened_pictures().is_empty());
}

#[test]
fn affine_visibility_uses_the_local_picture_not_its_old_world_box() {
    let mut list = List::new();
    let _ = list.tree.flatten();
    list.tree.update_transform(
        list.scroll,
        Transform::from_coefficients([1., 1., 0., 1., 4., -500.]),
    );
    let shear = list.tree.flatten();
    assert_eq!(slot_markers(&shear), 1);
    list.tree
        .update_transform(list.scroll, Transform::scale(0.5));
    let scaled = list.tree.flatten();
    assert_eq!(shear.revision(), scaled.revision());
    let rows = list.tree.flattened_pictures();
    assert_eq!(rows.len(), 10);
    for (i, row) in rows.iter().enumerate() {
        assert_eq!(row.world_bounds, rect(0., i as f32 * 10., 50., 10.));
        assert_eq!(row.active_clip, Some(rect(0., 0., 100., 100.)));
    }
}

#[test]
fn initial_placements_do_not_fill_the_published_table_or_promote_reused_ids() {
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let placed: Vec<_> = (0..384)
        .map(|index| {
            let layer = tree.create_transform(Transform::IDENTITY);
            let picture = row_picture(&mut tree, index);
            tree.set_children(layer, vec![picture]);
            assert!(tree.update_transform(layer, scrolled(index as f32 + 1.)));
            layer
        })
        .collect();
    tree.set_children(root, placed.clone());
    tree.set_root(root);
    assert_eq!(slot_markers(&tree.flatten()), 0);

    for (index, &layer) in placed.iter().enumerate() {
        assert!(tree.update_transform(layer, scrolled(index as f32 + 2.)));
    }
    assert_eq!(slot_markers(&tree.flatten()), 255);

    let stale = placed[0];
    tree.remove(stale);
    let replacement = tree.create_transform(Transform::IDENTITY);
    assert_eq!(stale.raw() as u32, replacement.raw() as u32);
    assert_ne!(stale, replacement);
    assert!(!tree.update_transform(stale, scrolled(2.)));
    let picture = row_picture(&mut tree, 0);
    tree.set_children(replacement, vec![picture]);
    assert!(tree.update_transform(replacement, scrolled(1.)));
    // Make the recycled layer the only candidate in the scene.
    tree.set_children(root, vec![replacement]);
    assert_eq!(slot_markers(&tree.flatten()), 0);
    assert!(tree.update_transform(replacement, scrolled(2.)));
    assert_eq!(slot_markers(&tree.flatten()), 1);
}

#[test]
fn retiring_an_animation_spike_leaves_only_the_new_layers_animation() {
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let start = Instant::now() + Duration::from_secs(60);
    let old: Vec<_> = (0..384)
        .map(|index| {
            let layer = tree.create_transform(Transform::IDENTITY);
            let row = row_picture(&mut tree, index);
            tree.set_children(layer, vec![row]);
            layer
        })
        .collect();
    tree.set_children(root, old.clone());
    tree.set_root(root);
    for &layer in &old {
        assert!(tree.animate_transform(layer, scrolled(5.), timing(start, 200)));
    }
    assert_eq!(slot_markers(&tree.flatten()), 255);

    tree.set_children(root, Vec::new());
    for layer in old {
        tree.remove(layer);
    }
    assert!(tree.flatten().slot_table().is_none());
    let replacement = tree.create_transform(Transform::IDENTITY);
    let row = row_picture(&mut tree, 0);
    tree.set_children(replacement, vec![row]);
    tree.set_children(root, vec![replacement]);
    // A structural walk with a candidate retires the previous full table.
    assert!(tree.update_transform(replacement, scrolled(5.)));
    assert_eq!(slot_markers(&tree.flatten()), 0);
    assert!(tree.animate_transform(replacement, scrolled(20.), timing(start, 100)));
    let scene = tree.flatten();
    let table = scene.slot_table().expect("one new animation");
    assert_eq!(slot_markers(&scene), 1);
    assert_eq!(table.entry_at(1, start).offset, Offset::new(0., 15.));
    assert_eq!(
        table.entry_at(1, start + Duration::from_millis(100)).offset,
        Offset::ZERO
    );
}

#[test]
fn a_scene_nested_in_another_keeps_the_place_of_its_slots() {
    let mut list = List::new();
    let _ = list.tree.flatten();
    for y in [5., 10., 25.] {
        let _ = list.scroll_to(y);
    }
    let moved = list.scroll_to(30.);
    assert!(moved.slot_table().is_some());
    let expected = expanded_rects(&moved);

    let bounds = rect(0., 0., 100., 100.);
    let mut outer = LayerTree::new();
    let picture = outer.create_picture(moved.clone(), bounds);
    let updated = outer.create_picture(DisplayList::new(), bounds);
    outer.update_picture(updated, moved.clone(), bounds);
    let compared = outer.create_picture(DisplayList::new(), bounds);
    assert!(outer.update_picture_if_changed(compared, &moved, bounds));
    assert!(!outer.update_picture_if_changed(compared, &moved, bounds));
    for layer in [picture, updated, compared] {
        outer.set_root(layer);
        assert_eq!(expanded_rects(&outer.flatten()), expected);
    }

    let mut canvas = Canvas::default();
    canvas.draw_picture(&moved);
    assert_eq!(expanded_rects(&canvas.finish()), expected);
}

#[test]
fn a_scene_split_for_a_popup_window_keeps_its_slots_moving() {
    let mut list = List::new();
    let popup = SurfacePartitionId::from_parts(7, 0);
    let partition = list.tree.create_transform(Transform::IDENTITY);
    list.tree.set_surface_partition(partition, Some(popup));
    let content = row_picture(&mut list.tree, 0);
    list.tree.set_children(partition, vec![content]);
    let root = list.tree.root().expect("root");
    list.tree.set_children(root, vec![list.clip, partition]);
    let _ = list.tree.flatten();
    for y in [5., 10., 25.] {
        let _ = list.scroll_to(y);
    }
    let moved = list.scroll_to(30.);
    assert!(moved.slot_table().is_some());
    let (parent, detached) = moved.detach_surface_partitions(&[popup].into());
    assert_eq!(parent.slot_table(), moved.slot_table());
    assert_eq!(expanded_rects(&parent)[0], Offset::new(0., -30.));
    assert_eq!(expanded_rects(&detached[&popup]), [Offset::ZERO]);
}
