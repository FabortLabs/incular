//! Allocation count (not time) of scrolling a slotted list: each frame moves
//! the scroll transform and flattens the scene while the presenter keeps
//! only the scene on screen, as a window does.
//! Prints `metric=value` pairs that `scripts/bench.py` records.
use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{DisplayList, LayerTree, PaintCommand};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

struct Count;
static CALLS: AtomicUsize = AtomicUsize::new(0);
// SAFETY: forward the supplied pointer and layout to the system allocator.
unsafe impl GlobalAlloc for Count {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        CALLS.fetch_add(1, Relaxed);
        unsafe { System.alloc(layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        CALLS.fetch_add(1, Relaxed);
        unsafe { System.realloc(ptr, layout, size) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}
#[global_allocator]
static ALLOC: Count = Count;

const FRAMES: usize = 1_000;

fn main() {
    let mut tree = LayerTree::new();
    let rows: Vec<_> = (0..40)
        .map(|index| {
            let bounds =
                Rect::from_origin_size(Offset::new(0., index as f32 * 20.), Size::new(100., 20.));
            let mut list = DisplayList::new();
            list.push(PaintCommand::Rect {
                rect: bounds,
                color: Color::WHITE,
            });
            tree.create_picture(list, bounds)
        })
        .collect();
    let scroll = tree.create_transform(Transform::IDENTITY);
    tree.set_children(scroll, rows);
    let clip = tree.create_clip_rect(Rect::from_origin_size(Offset::ZERO, Size::new(100., 100.)));
    tree.set_children(clip, vec![scroll]);
    let root = tree.create_transform(Transform::IDENTITY);
    tree.set_children(root, vec![clip]);
    tree.set_root(root);

    // Moving the list a few pixels at a time keeps it inside the recorded
    // overscan, so every frame after the first two only updates the table.
    let mut on_screen = tree.flatten();
    let mut frame = |index: usize| {
        let y = if index.is_multiple_of(2) { 4. } else { 8. };
        tree.update_transform(scroll, Transform::translation(Offset::new(0., -y)));
        on_screen = tree.flatten();
    };
    for index in 0..4 {
        frame(index);
    }
    let before = CALLS.load(Relaxed);
    for index in 0..FRAMES {
        frame(index);
    }
    println!(
        "slot_scroll_frame_allocations={}",
        CALLS.load(Relaxed) - before
    );
}
