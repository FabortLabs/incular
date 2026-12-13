//! Focused allocation census for a populated text-layout cache.
//! Run this test binary alone with --nocapture; the output is diagnostic evidence.

use incular_tests::alloc::LIVE;
use incular_text::{TextAlign, TextEngine, TextStyle};
use std::hint::black_box;
use std::sync::atomic::Ordering::Relaxed;

#[test]
fn retained_cache_allocation_census() {
    let style = TextStyle::default();
    let mut engine = TextEngine::new();
    let _ = engine.layout("font warmup", &style, None, TextAlign::Start);
    let texts: Vec<String> = (0..512)
        .map(|index| format!("{index:04} unique label with enough characters to expose cloned key capacity and retained text allocation"))
        .collect();

    let before = LIVE.load(Relaxed);
    for text in &texts {
        black_box(engine.layout(text, &style, None, TextAlign::Start));
    }
    let after = LIVE.load(Relaxed);
    let cold_misses = engine.diagnostics().cache_misses;
    for text in &texts {
        black_box(engine.layout(text, &style, None, TextAlign::Start));
    }
    assert_eq!(engine.diagnostics().cache_misses, cold_misses);
    assert_eq!(engine.diagnostics().cache_hits, 512);
    println!(
        "CACHE_KEY_CENSUS entries=512 retained_delta_bytes={} hits=512",
        after - before
    );
}
