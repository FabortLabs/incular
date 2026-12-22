//! Retained bytes per laid-out label.
//! Run this test binary alone with --nocapture for the measured numbers.

use incular_rendering::GlyphPosition;
use incular_tests::alloc::LIVE;
use incular_text::{TextAlign, TextClusterSpan, TextEngine, TextStyle};
use std::hint::black_box;
use std::mem::size_of;
use std::sync::atomic::Ordering::Relaxed;

const LABELS: usize = 512;

#[test]
fn cluster_spans_cost_no_more_than_glyphs() {
    let style = TextStyle::default();
    let mut engine = TextEngine::new();
    let _ = engine.layout("font warmup", &style, None, TextAlign::Start);
    // About 65 glyphs each, like a long button or list label.
    let labels: Vec<String> = (0..LABELS)
        .map(|index| format!("{index:04} label text of a typical width for a list row or button"))
        .collect();

    let before = LIVE.load(Relaxed);
    let mut glyphs = 0;
    for label in &labels {
        glyphs += engine
            .layout(label, &style, None, TextAlign::Start)
            .glyph_count();
    }
    let retained = (LIVE.load(Relaxed) - before) as usize;
    black_box(&labels);
    println!(
        "LABEL_MEMORY labels={LABELS} glyphs_per_label={} bytes_per_label={} \
         cluster_span_bytes={} glyph_bytes={}",
        glyphs / LABELS,
        retained / LABELS,
        size_of::<TextClusterSpan>(),
        size_of::<GlyphPosition>()
    );
    assert_eq!(size_of::<TextClusterSpan>(), 16);
    assert!(size_of::<TextClusterSpan>() <= size_of::<GlyphPosition>());
}
