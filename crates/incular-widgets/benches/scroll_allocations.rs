//! Allocation count (not time) of laying out a long lazy list while it
//! scrolls 3 px a frame: rows enter and leave the cache window as they
//! would under a slow drag. Compositing and paint are left out.
//! Prints `metric=value` pairs that `scripts/bench.py` records.
use incular_config::Constraints;
use incular_core::Size;
use incular_widgets::internal::{ScrollController, Sliver, WidgetTree};
use incular_widgets::{
    CustomScrollView, Directionality, Padding, SliverList, Text, TextDirection, Widget,
};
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
    let controller = ScrollController::new();
    let slivers: Vec<Box<dyn Sliver>> = vec![Box::new(SliverList::builder(100_000, |index| {
        Widget::from(Padding::all(
            8.,
            Text::new(format!("a moderately long row label number {index}")),
        ))
    }))];
    let list: Widget = CustomScrollView::new(slivers)
        .controller(controller.clone())
        .into();
    let mut tree = WidgetTree::default();
    tree.mount(Directionality::new(TextDirection::Ltr, list).into())
        .expect("mount benchmark tree");
    let viewport = Constraints::tight(Size::new(600., 800.));
    tree.layout(viewport).expect("layout");
    // Each row label is new text, so every row that enters shapes its
    // label once; those allocations count too, the same on every run.
    let mut frame = |index: usize| {
        controller.jump_to(index as f32 * 3.);
        tree.layout(viewport).expect("layout");
    };
    for index in 0..4 {
        frame(index);
    }
    let before = CALLS.load(Relaxed);
    for index in 4..4 + FRAMES {
        frame(index);
    }
    println!(
        "scrolling_layout_allocations={}",
        CALLS.load(Relaxed) - before
    );
}
