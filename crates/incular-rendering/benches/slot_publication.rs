//! Slot publication with the last frame still held by a renderer.
use incular_core::{
    Color, Offset, Rect, Size, Transform,
    memory::{CountingAllocator, heap_stats},
    time::{Duration, Instant},
};
use incular_rendering::{Canvas, LayerId, LayerTree, SlotTable, SlotTiming};

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

fn measure(name: &str, mut edit: impl FnMut(&mut LayerTree, LayerId, f32)) {
    let mut tree = LayerTree::new();
    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(100., 80.));
    let mut canvas = Canvas::default();
    canvas.rect(bounds, Color::WHITE);
    let picture = tree.create_picture(canvas.finish(), bounds);
    let layer = tree.create_transform(Transform::IDENTITY);
    tree.set_children(layer, vec![picture]);
    tree.set_root(layer);
    let mut last = tree.flatten();
    for i in 0..8 {
        edit(&mut tree, layer, (i % 2) as f32);
        last = tree.flatten();
    }
    assert!(last.slot_table().is_some());
    let mut changes = 0;
    let before = heap_stats().unwrap();
    for i in 0..1000 {
        edit(&mut tree, layer, (i % 2) as f32);
        let next = tree.flatten();
        // WGPU's unchanged-frame check uses both revisions at constant scale.
        if last.revision() != next.revision()
            || last.slot_table().map(SlotTable::revision)
                != next.slot_table().map(SlotTable::revision)
        {
            changes += 1;
        }
        last = next;
    }
    let allocations = heap_stats().unwrap().total_allocations - before.total_allocations;
    println!("{name}_allocations={allocations}");
    println!("{name}_revision_changes={changes}");
}

fn main() {
    let shift = |x| Transform::translation(Offset::new(x, 0.));
    measure("slide", |tree, id, x| {
        tree.update_transform(id, shift(x));
    });
    measure("scale", |tree, id, x| {
        tree.update_transform(id, Transform::scale(1. + x));
    });
    measure("animate", |tree, id, x| {
        let timing = SlotTiming::linear(Instant::now(), Duration::from_millis(300));
        assert!(tree.animate_transform(id, shift(x), timing));
    });
    measure("cancel", |tree, id, _| {
        tree.update_transform(id, shift(1.));
        tree.update_transform(id, Transform::IDENTITY);
    });
}
