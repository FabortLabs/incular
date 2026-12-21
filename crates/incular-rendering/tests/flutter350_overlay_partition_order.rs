use std::collections::HashMap;

use incular_core::{Color, Offset, Rect, Size};
use incular_rendering::{DisplayList, PaintCommand, PictureCacheHints, SurfacePartitionId};

fn partition(i: u32) -> SurfacePartitionId {
    SurfacePartitionId::from_parts(i, 1)
}

fn rect(list: &mut DisplayList, color: Color) {
    list.push(PaintCommand::Rect {
        rect: Rect::from_origin_size(Offset::ZERO, Size::new(10., 10.)),
        color,
    });
}

#[test]
fn raising_controllers_keeps_unordered_slots_and_nested_partition_boundaries() {
    let mut scene = DisplayList::new();
    rect(&mut scene, Color::BLACK);
    scene.push(PaintCommand::PushSurfacePartition { id: partition(1) });
    rect(&mut scene, Color::WHITE);
    scene.push(PaintCommand::PushSurfacePartition { id: partition(2) });
    rect(&mut scene, Color::rgba(2, 0, 0, 255));
    scene.push(PaintCommand::PopSurfacePartition);
    scene.push(PaintCommand::PushSurfacePartition { id: partition(3) });
    rect(&mut scene, Color::rgba(3, 0, 0, 255));
    scene.push(PaintCommand::PopSurfacePartition);
    scene.push(PaintCommand::PopSurfacePartition);
    scene.push(PaintCommand::PushSurfacePartition { id: partition(4) });
    rect(&mut scene, Color::rgba(4, 0, 0, 255));
    scene.push(PaintCommand::PopSurfacePartition);
    scene.push(PaintCommand::PushSurfacePartition { id: partition(5) });
    rect(&mut scene, Color::rgba(5, 0, 0, 255));
    scene.push(PaintCommand::PopSurfacePartition);

    let lifted = scene.lift_surface_partitions_with_order(&HashMap::from([
        (partition(1), 10),
        (partition(2), 15),
        (partition(3), 14),
        (partition(5), 9),
    ]));
    let mut active = Vec::new();
    let mut paint = Vec::new();
    for command in lifted.commands() {
        match command {
            PaintCommand::PushSurfacePartition { id } => active.push(id.index()),
            PaintCommand::PopSurfacePartition => {
                active.pop().unwrap();
            }
            PaintCommand::Rect { .. } => paint.push(active.clone()),
            _ => {}
        }
    }
    assert_eq!(
        paint,
        [vec![], vec![5], vec![4], vec![1], vec![1, 3], vec![1, 2]]
    );
    assert!(active.is_empty());
}

#[test]
fn hoisted_controller_popup_paints_in_its_parent_scope_with_world_placement() {
    use incular_core::Transform;
    use std::collections::HashSet;

    let mut scene = DisplayList::new();
    rect(&mut scene, Color::BLACK);
    scene.push(PaintCommand::PushTransform {
        transform: Transform::translation(Offset::new(10., 20.)),
    });
    scene.push(PaintCommand::PushSurfacePartition { id: partition(1) });
    scene.push(PaintCommand::PushClip {
        rect: Rect::from_origin_size(Offset::ZERO, Size::new(2., 2.)),
    });
    rect(&mut scene, Color::WHITE);
    scene.push(PaintCommand::PushTransform {
        transform: Transform::translation(Offset::new(3., 4.)),
    });
    scene.push(PaintCommand::PushSurfacePartition { id: partition(2) });
    rect(&mut scene, Color::rgba(2, 0, 0, 255));
    scene.push(PaintCommand::PopSurfacePartition);
    scene.push(PaintCommand::PopTransform);
    scene.push(PaintCommand::PopClip);
    scene.push(PaintCommand::PushSurfacePartition { id: partition(3) });
    rect(&mut scene, Color::rgba(3, 0, 0, 255));
    scene.push(PaintCommand::PopSurfacePartition);
    scene.push(PaintCommand::PopSurfacePartition);
    scene.push(PaintCommand::PopTransform);
    scene.push(PaintCommand::PushSurfacePartition { id: partition(4) });
    rect(&mut scene, Color::rgba(4, 0, 0, 255));
    scene.push(PaintCommand::PopSurfacePartition);

    let lifted = scene.lift_surface_partitions_with_hoisted_order(
        &HashMap::from([(partition(1), 20), (partition(2), 10), (partition(4), 30)]),
        &HashSet::from([partition(2)]),
    );
    let mut active = Vec::new();
    let mut clips = 0;
    let mut transforms = vec![Transform::IDENTITY];
    let mut paint = Vec::new();
    for command in lifted.commands() {
        match command {
            PaintCommand::PushSurfacePartition { id } => active.push(id.index()),
            PaintCommand::PopSurfacePartition => {
                active.pop().unwrap();
            }
            PaintCommand::PushTransform { transform } => {
                transforms.push(transforms.last().unwrap().then(*transform));
            }
            PaintCommand::PopTransform => {
                transforms.pop().unwrap();
            }
            PaintCommand::PushClip { .. } => clips += 1,
            PaintCommand::PopClip => clips -= 1,
            PaintCommand::Rect { color, .. } => {
                paint.push((
                    *color,
                    active.clone(),
                    transforms.last().unwrap().translation_offset(),
                    clips,
                ));
            }
            _ => {}
        }
    }
    assert_eq!(
        paint,
        [
            (Color::BLACK, vec![], Offset::ZERO, 0),
            (Color::rgba(2, 0, 0, 255), vec![2], Offset::new(13., 24.), 0),
            (Color::WHITE, vec![1], Offset::new(10., 20.), 1),
            (
                Color::rgba(3, 0, 0, 255),
                vec![1, 3],
                Offset::new(10., 20.),
                0
            ),
            (Color::rgba(4, 0, 0, 255), vec![4], Offset::ZERO, 0),
        ]
    );
    assert!(active.is_empty());
    assert_eq!(transforms, [Transform::IDENTITY]);
    assert_eq!(clips, 0);
}

#[test]
fn ordering_without_recorded_partitions_reuses_the_retained_scene() {
    use std::collections::HashSet;

    let mut scene = DisplayList::new();
    for _ in 0..2_000 {
        rect(&mut scene, Color::BLACK);
    }
    let order = HashMap::from([(partition(1), 10), (partition(2), 20)]);
    let hoisted = HashSet::from([partition(2)]);
    let hints = PictureCacheHints::new(true, false);
    scene.set_picture_cache_hints(hints);
    for lifted in [
        scene.clone().lift_surface_partitions_with_order(&order),
        scene
            .clone()
            .lift_surface_partitions_with_hoisted_order(&order, &hoisted),
    ] {
        assert!(lifted.shares_buffer(&scene));
        assert_eq!(lifted.commands(), scene.commands());
        assert_eq!(lifted.picture_cache_hints(), PictureCacheHints::NONE);
    }
    assert_eq!(
        scene
            .clone()
            .lift_surface_partitions()
            .picture_cache_hints(),
        hints
    );
    assert_eq!(scene.len(), 2_000);
}

#[test]
fn appending_and_reusing_recordings_tracks_partition_presence() {
    let mut popup = DisplayList::new();
    popup.push(PaintCommand::PushSurfacePartition { id: partition(1) });
    rect(&mut popup, Color::WHITE);
    popup.push(PaintCommand::PopSurfacePartition);
    let mut scene = DisplayList::new();
    scene.extend_from(&popup);
    rect(&mut scene, Color::BLACK);

    let order = HashMap::from([(partition(1), 10), (partition(2), 20)]);
    let raised = scene.clone().lift_surface_partitions_with_order(&order);
    assert!(!raised.shares_buffer(&scene));
    assert!(matches!(
        raised.commands().first(),
        Some(PaintCommand::Rect {
            color: Color::BLACK,
            ..
        })
    ));

    scene.clear();
    rect(&mut scene, Color::BLACK);
    rect(&mut scene, Color::WHITE);
    assert!(
        scene
            .clone()
            .lift_surface_partitions_with_order(&order)
            .shares_buffer(&scene)
    );
}
