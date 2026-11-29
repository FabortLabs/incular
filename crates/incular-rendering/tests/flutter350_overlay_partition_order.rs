use std::collections::HashMap;

use incular_core::{Color, Offset, Rect, Size};
use incular_rendering::{DisplayList, PaintCommand, SurfacePartitionId};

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
