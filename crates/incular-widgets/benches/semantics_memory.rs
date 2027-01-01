//! Allocations and live bytes (not time) of semantics passes: the first one
//! over a page, one in which every node moves, one in which every label
//! changes, and rows that enter and leave a lazy list.
//! Prints `metric=value` pairs that `scripts/bench.py` records.
use incular_config::Constraints;
use incular_core::{Color, Size, time::Instant};
use incular_semantics::{SemanticRole, SemanticState};
use incular_widgets::internal::{ExplicitSemantics, ScrollController, Sliver, WidgetTree};
use incular_widgets::{
    Column, CustomScrollView, Directionality, Padding, SingleChildScrollView, SizedBox, SliverList,
    Text, TextDirection, Widget,
};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

struct Count;
static CALLS: AtomicUsize = AtomicUsize::new(0);
static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

fn grew(size: usize) {
    CALLS.fetch_add(1, Relaxed);
    let live = LIVE.fetch_add(size, Relaxed) + size;
    PEAK.fetch_max(live, Relaxed);
}

// SAFETY: forward the supplied pointer and layout to the system allocator.
unsafe impl GlobalAlloc for Count {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        grew(layout.size());
        unsafe { System.alloc(layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        LIVE.fetch_sub(layout.size(), Relaxed);
        grew(size);
        unsafe { System.realloc(ptr, layout, size) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size(), Relaxed);
        unsafe { System.dealloc(ptr, layout) }
    }
}
#[global_allocator]
static ALLOC: Count = Count;

const NODES: usize = 10_000;

/// Runs `pass` and prints what it allocated, how far the live bytes rose
/// above the start, and what is still live afterwards.
fn measure(name: &str, pass: impl FnOnce()) {
    let (calls, live) = (CALLS.load(Relaxed), LIVE.load(Relaxed));
    PEAK.store(live, Relaxed);
    pass();
    println!(
        "{name}_allocations={} {name}_peak={} {name}_kept={}",
        CALLS.load(Relaxed) - calls,
        PEAK.load(Relaxed) - live,
        LIVE.load(Relaxed) as isize - live as isize,
    );
}

fn node(label: String) -> Widget {
    let state = SemanticState {
        container: true,
        ..SemanticState::default()
    };
    Widget::box_(Size::new(100., 2.), Color::WHITE).semantics(
        ExplicitSemantics::new(SemanticRole::GenericContainer)
            .label(label)
            .state(state),
    )
}

fn page(controller: &ScrollController, revision: usize) -> Widget {
    SizedBox::from_dimensions(
        Some(100.),
        Some(100.),
        Some(
            SingleChildScrollView::new(Column::new(
                (0..NODES).map(|index| node(format!("item {index} revision {revision}"))),
            ))
            .controller(controller.clone()),
        ),
    )
    .into()
}

fn main() {
    let viewport = Constraints::tight(Size::new(100., 100.));
    let controller = ScrollController::new();
    let mut tree = WidgetTree::new();
    tree.mount(page(&controller, 0)).expect("mount the page");
    tree.layout(viewport).expect("layout");
    tree.update_compositor(Instant::now()).expect("compositor");
    let _ = tree.paint();
    measure("first_pass", || tree.update_semantics());
    let scroll = |tree: &mut WidgetTree, offset: f32| {
        controller.jump_to(offset);
        tree.update_compositor(Instant::now()).expect("compositor");
        tree.update_semantics();
    };
    measure("first_move", || scroll(&mut tree, 20.));
    measure("second_move", || scroll(&mut tree, 40.));
    for step in 0..4 {
        scroll(&mut tree, [20., 40.][step % 2]);
    }
    measure("steady_move", || scroll(&mut tree, 20.));
    let root = tree.root().expect("a mounted page");
    tree.update(root, page(&controller, 1)).expect("relabel");
    tree.layout(viewport).expect("layout");
    measure("relabel_all", || tree.update_semantics());
    std::hint::black_box(&tree);
    drop(tree);

    let controller = ScrollController::new();
    let slivers: Vec<Box<dyn Sliver>> = vec![Box::new(SliverList::builder(100_000, |index| {
        Widget::from(Padding::all(8., Text::new(format!("row label {index}"))))
    }))];
    let list: Widget = CustomScrollView::new(slivers)
        .controller(controller.clone())
        .into();
    let mut tree = WidgetTree::default();
    tree.mount(Directionality::new(TextDirection::Ltr, list).into())
        .expect("mount the list");
    let viewport = Constraints::tight(Size::new(600., 800.));
    let mut calls = 0;
    for frame in 0..1_004 {
        controller.jump_to(frame as f32 * 30.);
        tree.layout(viewport).expect("layout");
        let before = CALLS.load(Relaxed);
        tree.update_semantics();
        if frame >= 4 {
            calls += CALLS.load(Relaxed) - before;
        }
    }
    println!("list_scroll_allocations={calls}");
}
