//! Window frames of a page of text whose glyphs are all new: each frame
//! lays the page out at a font size no earlier frame used, as zooming or
//! first showing a screen does, so every glyph misses the atlas and is
//! rasterized in that frame. Prints the share of the frame spent
//! rasterizing (`cold_text_raster_share_percent`) and the masks per frame.
use std::sync::Arc;
use std::time::Duration;

use criterion::{Criterion, Throughput, criterion_group, criterion_main};
use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_platform::PhysicalSize;
use incular_rendering::{DisplayList, LayerTree, PaintCommand};
use incular_text::{TextAlign, TextEngine, TextStyle};
use incular_wgpu::WgpuRenderer;

const WIDTH: f32 = 800.;
const HEIGHT: f32 = 1000.;
const LINES: usize = 40;

/// A page of `LINES` lines of mixed text at `size` logical pixels.
fn page(text: &mut TextEngine, size: f32) -> DisplayList {
    let style = TextStyle {
        size,
        ..TextStyle::default()
    };
    let mut list = DisplayList::new();
    for line in 0..LINES {
        let content = format!(
            "{line:02} The quick brown fox jumps over the lazy dog; \
             PACK MY BOX WITH FIVE DOZEN LIQUOR JUGS? 0123456789 #{}",
            line * 37
        );
        let layout = text.layout(&content, &style, None, TextAlign::Start);
        list.push(PaintCommand::PushTransform {
            transform: Transform::translation(Offset::new(8., line as f32 * HEIGHT / LINES as f32)),
        });
        for run in layout.lines[0].runs.iter() {
            list.push(PaintCommand::GlyphRun {
                run: Arc::clone(run),
                color: Color::BLACK,
            });
        }
        list.push(PaintCommand::PopTransform);
    }
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let picture = tree.create_picture(
        list,
        Rect::from_origin_size(Offset::ZERO, Size::new(WIDTH, HEIGHT)),
    );
    tree.set_children(root, vec![picture]);
    tree.set_root(root);
    tree.flatten()
}

fn cold_text(c: &mut Criterion) {
    let Ok(mut gpu) = pollster::block_on(WgpuRenderer::new_headless()) else {
        eprintln!("No GPU renderer; skipping cold text benches");
        return;
    };
    gpu.resize(PhysicalSize::new(WIDTH as u32, HEIGHT as u32));
    let mut text = TextEngine::new();
    // Sizes 11.00, 11.01, ...: every one rasterizes new masks.
    let mut size_step = 0_u32;
    let mut next_page = move |text: &mut TextEngine| {
        size_step += 1;
        page(text, 11. + (size_step % 1200) as f32 / 100.)
    };

    // Report the raster share over a few frames before timing them.
    let pages: Vec<_> = (0..8).map(|_| next_page(&mut text)).collect();
    let before = gpu.counters();
    let started = std::time::Instant::now();
    for page in &pages {
        gpu.render(page, 1.).expect("cold frame");
    }
    let elapsed = started.elapsed();
    let after = gpu.counters();
    let raster = after.raster_time_total - before.raster_time_total;
    let masks = after.glyphs_rasterized - before.glyphs_rasterized;
    println!("cold_text_masks_per_frame={}", masks / pages.len() as u64);
    println!(
        "cold_text_raster_share_percent={}",
        (raster.as_secs_f64() / elapsed.max(Duration::from_nanos(1)).as_secs_f64() * 100.).round()
    );

    let mut group = c.benchmark_group("cold_text");
    group.throughput(Throughput::Elements(LINES as u64));
    group.bench_function("new_size_each_frame", |b| {
        b.iter_batched(
            || next_page(&mut text),
            |page| gpu.render(&page, 1.).expect("cold frame"),
            criterion::BatchSize::PerIteration,
        );
    });
    group.finish();
}

criterion_group!(benches, cold_text);
criterion_main!(benches);
