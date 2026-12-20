//! Allocation count (not time) of mouse moves over 200 hoverable rows, each
//! a `MouseRegion` with a hover callback around a `Listener`. The pointer
//! either stays over one row or sweeps across them.
//! Prints `metric=value` pairs that `scripts/bench.py` records.
use incular_config::Constraints;
use incular_core::{Color, Offset, PointerPhase, Size, time::Instant};
use incular_gestures::{PointerDeviceKind, RawPointerEvent};
use incular_widgets::internal::WidgetTree;
use incular_widgets::{Column, Listener, MouseRegion, Widget};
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

const MOVES: usize = 1_000;

fn moved_to(position: Offset) -> RawPointerEvent {
    RawPointerEvent::new(
        0,
        1,
        PointerDeviceKind::Mouse,
        0,
        position,
        PointerPhase::Move,
        Instant::now(),
    )
}

fn main() {
    let rows = (0..200).map(|_| {
        let row = Listener::new(Widget::box_(Size::new(100., 10.), Color::WHITE))
            .on_pointer_hover(|_| {});
        Widget::from(MouseRegion::new(Widget::from(row)).on_hover(|_| {}))
    });
    let mut tree = WidgetTree::new();
    tree.mount(Column::new(rows).into())
        .expect("mount benchmark tree");
    tree.layout(Constraints::tight(Size::new(100., 2_000.)))
        .expect("layout");

    let mut hover = |name: &str, position: &dyn Fn(usize) -> Offset| {
        for index in 0..4 {
            tree.dispatch_raw_pointer_in_window(1, moved_to(position(index)));
        }
        let before = CALLS.load(Relaxed);
        for index in 0..MOVES {
            tree.dispatch_raw_pointer_in_window(1, moved_to(position(index)));
        }
        println!("{name}_allocations={}", CALLS.load(Relaxed) - before);
    };
    // Every move stays inside row 100: no region is entered or left.
    hover("hover_within_row", &|index| {
        Offset::new(if index.is_multiple_of(2) { 10. } else { 20. }, 1_005.)
    });
    // A row every few moves: regions are entered and left.
    hover("hover_across_rows", &|index| {
        Offset::new(50., (index * 3 % 1_990) as f32)
    });
}
