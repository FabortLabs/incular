//! Requested heap bytes in a standalone process. Allocator metadata, native
//! allocations and GPU memory are outside this measurement. Prints
//! `metric=value` pairs that `scripts/bench.py` records.
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use image::{ExtendedColorType, ImageEncoder, codecs::png::PngEncoder};
use incular_config::Constraints;
use incular_core::{Color, Size, time::Instant};
use incular_image::ImageHandle;
use incular_text::{TextAlign, TextEngine, TextStyle};
use incular_widgets::internal::{Element, RenderKind, WidgetTree};
use incular_widgets::{
    Column, Container, Directionality, Image, Padding, Row, SizedBox, Text, TextDirection, Widget,
};

struct CountingAllocator;
static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
static CALLS: AtomicUsize = AtomicUsize::new(0);

fn record_growth(bytes: usize) {
    let live = LIVE.fetch_add(bytes, Relaxed) + bytes;
    PEAK.fetch_max(live, Relaxed);
}

// SAFETY: all allocation operations are forwarded to System with the
// caller's layout. Accounting uses only non-allocating atomic operations.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let ptr = unsafe { System.alloc(layout) };
        if !ptr.is_null() {
            CALLS.fetch_add(1, Relaxed);
            record_growth(layout.size());
        }
        ptr
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size(), Relaxed);
        unsafe { System.dealloc(ptr, layout) };
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let ptr = unsafe { System.realloc(ptr, layout, new_size) };
        if !ptr.is_null() {
            CALLS.fetch_add(1, Relaxed);
            if new_size >= layout.size() {
                record_growth(new_size - layout.size());
            } else {
                LIVE.fetch_sub(layout.size() - new_size, Relaxed);
            }
        }
        ptr
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

fn main() {
    // The platform's fonts are looked up on another thread, whose allocations
    // count too. The first text waits for them.
    TextEngine::new().layout("a", &TextStyle::default(), None, TextAlign::Start);
    // The user opens a full-size attachment while the message list stays
    // mounted. Build the input assets outside all reported measurements.
    let encoded = [ExtendedColorType::Rgba8, ExtendedColorType::Rgb8].map(|format| {
        let channels = usize::from(format.channel_count());
        let pixels = vec![127; 1920 * 1080 * channels];
        let mut png = Vec::new();
        PngEncoder::new(&mut png)
            .write_image(&pixels, 1920, 1080, format)
            .unwrap();
        png
    });
    let start = LIVE.load(Relaxed);
    PEAK.store(start, Relaxed);
    let thumbnail = ImageHandle::from_rgba8(32, 32, vec![128; 32 * 32 * 4]).unwrap();
    let rows: Vec<Widget> = (0..2_500)
        .map(|index| {
            Row::new(vec![
                Widget::from(Image::new(thumbnail.clone())),
                Text::new(format!("Message {index}")).into(),
                Text::new("Read").into(),
            ])
            .into()
        })
        .collect();
    let descriptors = LIVE.load(Relaxed) - start;
    let mut tree = WidgetTree::new();
    tree.mount(Directionality::new(TextDirection::Ltr, Column::new(rows)).into())
        .unwrap();
    let mounted = LIVE.load(Relaxed) - start;
    let frame = |tree: &mut WidgetTree| {
        tree.layout(Constraints::tight(Size::new(640., 80_000.)))
            .unwrap();
        let layout = (LIVE.load(Relaxed) - start, CALLS.load(Relaxed));
        tree.update_compositor(Instant::now()).unwrap();
        let compositor = (LIVE.load(Relaxed) - start, CALLS.load(Relaxed));
        let commands = tree.paint().len();
        (layout, compositor, commands)
    };
    let before_frame = CALLS.load(Relaxed);
    let (layout, compositor, commands) = frame(&mut tree);
    let after_frame = CALLS.load(Relaxed);
    frame(&mut tree);
    let idle_calls = CALLS.load(Relaxed) - after_frame;
    let retained = LIVE.load(Relaxed) - start;
    let peak = PEAK.load(Relaxed) - start;
    let count = tree.element_count();
    println!(
        "command_slot={} layer_kind={} published_command_bytes={}",
        size_of::<incular_rendering::PaintCommand>(),
        size_of::<incular_rendering::LayerKind>(),
        commands * size_of::<incular_rendering::PaintCommand>()
    );
    println!(
        "descriptors={descriptors} layout_live={} compositor_live={} commands={commands} layout_calls={} compositor_calls={} paint_calls={} semantics_nodes={}",
        layout.0,
        compositor.0,
        layout.1 - before_frame,
        compositor.1 - layout.1,
        after_frame - compositor.1,
        tree.semantics().len()
    );
    println!(
        "elements={count} Widget={} Element={} RenderKind={}",
        size_of::<Widget>(),
        size_of::<Element>(),
        size_of::<RenderKind>()
    );
    println!(
        "mounted={mounted} retained={retained} peak={peak} bytes_per_element={:.1}",
        retained as f64 / count as f64
    );
    println!(
        "first_frame_allocations={} idle_frame_allocations={idle_calls}",
        after_frame - before_frame
    );
    for (name, png) in ["rgba", "rgb"].into_iter().zip(&encoded) {
        let before = LIVE.load(Relaxed);
        PEAK.store(before, Relaxed);
        let calls = CALLS.load(Relaxed);
        let preview = ImageHandle::from_bytes(png).unwrap();
        let extra = PEAK.load(Relaxed) - before;
        let calls = CALLS.load(Relaxed) - calls;
        println!(
            "{name}_decode_peak={extra} {name}_tree_plus_decode={} {name}_decode_allocations={calls}",
            retained + extra
        );
        std::hint::black_box(preview);
    }
    std::hint::black_box(tree);
    // Isolate the cost of one widget collecting signal dependencies. A
    // single-source consumer is the control for shared observer storage.
    for source_count in [1, 8] {
        let context = incular_core::BuildContext::new();
        let sources = vec![(); source_count]
            .into_iter()
            .map(|()| incular_core::reactivity::DependencySource::default())
            .collect::<Vec<_>>();
        let before = CALLS.load(Relaxed);
        context.run(|| {
            for source in &sources {
                source.track();
            }
        });
        let calls = CALLS.load(Relaxed) - before;
        println!("consumer_{source_count}_sources_allocations={calls}");
    }
    cards();
}

/// A list of cards, which repeats a few plain configurations in turn. Their
/// render objects are to share them, also those that hash alike.
fn cards() {
    let cards: Vec<Widget> = (0..1_000)
        .map(|index| {
            let line = Row::new(vec![
                Widget::from(Text::new("Read")),
                SizedBox::new().width(8.).into(),
                Text::new("Reply").into(),
            ]);
            let content = Column::new(vec![
                Widget::from(Text::new(format!("Card {index}"))),
                line.into(),
            ]);
            Padding::all(
                4.,
                Container::new()
                    .background(Color::rgba(240, 240, 240, 255))
                    .radius(8.)
                    .child(Padding::all(12., content)),
            )
            .into()
        })
        .collect();
    let (start, calls) = (LIVE.load(Relaxed), CALLS.load(Relaxed));
    let mut tree = WidgetTree::new();
    tree.mount(Directionality::new(TextDirection::Ltr, Column::new(cards)).into())
        .unwrap();
    tree.layout(Constraints::tight(Size::new(640., 80_000.)))
        .unwrap();
    println!(
        "cards_elements={} cards_layout_live={} cards_layout_allocations={}",
        tree.element_count(),
        LIVE.load(Relaxed) - start,
        CALLS.load(Relaxed) - calls
    );
}
