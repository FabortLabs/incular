//! Allocation count (not time) of animation frames: 100 repeating
//! animations tick and the compositor follows them, as every frame of a
//! running animation does. Paint is left out; its scene table is measured
//! in `incular-rendering`.
//! Prints `metric=value` pairs that `scripts/bench.py` records.
use incular_config::Constraints;
use incular_core::{Color, Size, time::Instant};
use incular_text::{TextAlign, TextEngine, TextStyle};
use incular_widgets::extensions::{AnimateExt, AnimateRepeat};
use incular_widgets::internal::WidgetTree;
use incular_widgets::{Column, Widget};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::Duration;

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
    // The platform's fonts are looked up on another thread, whose allocations
    // count too. The first text waits for them.
    TextEngine::new().layout("a", &TextStyle::default(), None, TextAlign::Start);
    let root = Column::new((0..100).map(|_| {
        Widget::from(
            Widget::box_(Size::new(8., 8.), Color::WHITE)
                .animate()
                .ms(100)
                .move_x(0., 10.)
                .repeat(AnimateRepeat::PingPong),
        )
    }));
    let mut tree = WidgetTree::new();
    tree.mount(root.into()).expect("mount benchmark tree");
    let size = Size::new(100., 800.);
    let mut now = Instant::now();
    let mut frame = |tree: &mut WidgetTree| {
        now += Duration::from_millis(16);
        tree.tick_animations(now);
        tree.layout(Constraints::tight(size)).expect("layout");
        tree.update_compositor(now).expect("compositor");
    };
    for _ in 0..4 {
        frame(&mut tree);
    }
    let before = CALLS.load(Relaxed);
    for _ in 0..FRAMES {
        frame(&mut tree);
    }
    println!("ticking_frame_allocations={}", CALLS.load(Relaxed) - before);
}
