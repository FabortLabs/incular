//! Allocation count (not time) of laying out 2,500 message labels: distinct
//! labels, then one repeated label that the layout cache should serve.
//! Also measure a long message that wraps across many lines.
//! Prints `metric=value` pairs that `scripts/bench.py` records.
use incular_text::{TextAlign, TextEngine, TextLayoutOptions, TextStyle};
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

fn main() {
    let labels: Vec<_> = (0..2500).map(|i| format!("Message {i}")).collect();
    let mut engine = TextEngine::new();
    let options = TextLayoutOptions::new(Some(320.), TextAlign::Start);
    let style = TextStyle::default();
    engine.layout_with_options("Read", &style, options);
    for repeated in [false, true] {
        if repeated {
            engine.layout_with_options("Read", &style, options);
        }
        let before = CALLS.load(Relaxed);
        for label in &labels {
            let text = if repeated { "Read" } else { label };
            std::hint::black_box(engine.layout_with_options(text, &style, options));
        }
        let metric = if repeated {
            "repeated_label_allocations"
        } else {
            "distinct_labels_allocations"
        };
        println!("{metric}={}", CALLS.load(Relaxed) - before);
    }
    let message = "A message with enough words to wrap onto multiple lines. ".repeat(100);
    let before = CALLS.load(Relaxed);
    let layout = std::hint::black_box(engine.layout_with_options(&message, &style, options));
    println!(
        "wrapped_message_allocations={}",
        CALLS.load(Relaxed) - before
    );
    let before = CALLS.load(Relaxed);
    for line in layout.lines.iter() {
        std::hint::black_box(line.selection_spans(0, message.len()));
    }
    println!(
        "wrapped_selection_allocations={}",
        CALLS.load(Relaxed) - before
    );

    let unwrapped = engine.layout_with_options(
        &message,
        &style,
        TextLayoutOptions::new(None, TextAlign::Start),
    );
    let before = CALLS.load(Relaxed);
    let spans = unwrapped.lines[0].selection_spans(0, message.len());
    println!(
        "single_line_selection_allocations={}",
        CALLS.load(Relaxed) - before
    );
    println!("single_line_selection_capacity={}", spans.capacity());
}
