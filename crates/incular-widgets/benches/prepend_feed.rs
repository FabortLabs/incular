//! Bytes and allocations (not time) of adding one row to a long feed, at its
//! start and at its end, and laying the viewport out again: a chat or an
//! activity log. Rows have different heights and keep their keys.
//! Prints `metric=value` pairs that `scripts/bench.py` records.
use incular_config::Constraints;
use incular_core::{Color, Size, time::Instant};
use incular_widgets::internal::{Key, ScrollController, Sliver, WidgetTree};
use incular_widgets::{
    CustomScrollView, SliverAnimatedList, SliverAnimatedListController, SliverList, Widget,
};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::Duration;

struct Count;
static CALLS: AtomicUsize = AtomicUsize::new(0);
static BYTES: AtomicUsize = AtomicUsize::new(0);
fn count(bytes: usize) {
    CALLS.fetch_add(1, Relaxed);
    BYTES.fetch_add(bytes, Relaxed);
}
// SAFETY: forward the supplied pointer and layout to the system allocator.
unsafe impl GlobalAlloc for Count {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count(layout.size());
        unsafe { System.alloc(layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        count(size);
        unsafe { System.realloc(ptr, layout, size) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}
#[global_allocator]
static ALLOC: Count = Count;

const EDITS: usize = 64;

fn row(id: usize) -> Widget {
    Widget::box_(Size::new(224., 28. + (id % 5) as f32), Color::BLACK)
}

/// `count` rows whose identities start at `first`: a lower one adds in front.
fn feed(scroll: &ScrollController, first: usize, count: usize) -> Widget {
    let list = SliverList::builder(count, move |index| {
        row(first + index).with_key((first + index) as u64)
    })
    .find_item_index_callback(move |key| match key {
        Key::Value(id) => (*id as usize).checked_sub(first).filter(|&at| at < count),
        _ => None,
    });
    CustomScrollView::new(vec![Box::new(list) as Box<dyn Sliver>])
        .controller(scroll.clone())
        .into()
}

fn report(name: &str, rows: usize, mut edit: impl FnMut(usize)) {
    for warm in 0..4 {
        edit(warm);
    }
    let before = (CALLS.load(Relaxed), BYTES.load(Relaxed));
    let start = Instant::now();
    for step in 4..4 + EDITS {
        edit(step);
    }
    let time = start.elapsed().as_nanos() / EDITS as u128;
    println!(
        "{name}_{rows}_allocations={} {name}_{rows}_bytes={}",
        (CALLS.load(Relaxed) - before.0) / EDITS,
        (BYTES.load(Relaxed) - before.1) / EDITS
    );
    eprintln!("{name} {rows}: {time} ns per edit");
}

fn main() {
    let view = Constraints::tight(Size::new(240., 320.));
    for rows in [1_000, 100_000, 1_000_000] {
        for (name, at_start) in [("prepend", true), ("append", false)] {
            let scroll = ScrollController::new();
            let first = 10_000;
            let mut tree = WidgetTree::new();
            let root = tree.mount(feed(&scroll, first, rows)).expect("mount");
            tree.layout(view).expect("layout");
            // The reader has seen the first rows, which are measured now.
            for page in 0..40 {
                scroll.jump_to(page as f32 * 300.);
                tree.layout(view).expect("layout");
            }
            report(name, rows, |step| {
                let first = if at_start { first - step - 1 } else { first };
                tree.update(root, feed(&scroll, first, rows + step + 1))
                    .expect("update");
                tree.layout(view).expect("layout");
            });
        }
        for (name, at_start) in [("animated_prepend", true), ("animated_append", false)] {
            let list = SliverAnimatedListController::new(rows);
            let mut tree = WidgetTree::new();
            let sliver = SliverAnimatedList::new(rows, row).controller(list.clone());
            tree.mount(CustomScrollView::new(vec![Box::new(sliver) as Box<dyn Sliver>]).into())
                .expect("mount");
            tree.layout(view).expect("layout");
            let mut now = Instant::now();
            report(name, rows, |step| {
                list.insert_at(if at_start { 0 } else { rows + step }, now);
                // One frame at the start of the insertion, one after its end.
                for _ in 0..2 {
                    tree.layout(view).expect("layout");
                    now += Duration::from_millis(400);
                    tree.tick_animations(now);
                }
                tree.layout(view).expect("layout");
            });
        }
    }
}
