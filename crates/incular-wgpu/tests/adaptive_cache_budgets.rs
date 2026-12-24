//! The glyph atlas and the shared texture caches grow their budgets while
//! frames keep evicting what they draw, and step back to the configured
//! budget after a long calm. Like the offscreen cache, each settles at the
//! size the screen actually reuses: a working set larger than the budget
//! stops being re-rasterized or re-uploaded every frame.

use std::collections::HashSet;

use incular_rendering::GlyphRun;
use incular_text::{TextAlign, TextEngine, TextStyle};
use incular_wgpu::{GlyphAtlas, SharedTextureBudget, SharedTextureCache};

/// Calm frames enough for every decay step back from the ceiling: one
/// step per ten seconds of 60 Hz frames, each an eighth of the budget.
const CALM_FRAMES: usize = 12 * 610;

/// An engine with only Flutter's test font, whose glyphs are full squares.
fn test_font() -> TextEngine {
    let mut text = TextEngine::with_system_fonts(false);
    assert!(text.register_font_bytes_as("FlutterTest", incular_tests::fonts::flutter_test()));
    text
}

/// Draws one frame of `sizes`, pinning every page it uses the way a
/// renderer pins its frame's pages, and ends it.
fn draw_frame(atlas: &mut GlyphAtlas, text: &mut TextEngine, sizes: &[f32]) {
    let mut pinned = HashSet::new();
    for &size in sizes {
        let style = TextStyle {
            size,
            ..TextStyle::default().font_family("FlutterTest")
        };
        let layout = text.layout("A", &style, None, TextAlign::Start);
        let run: &GlyphRun = &layout.lines[0].runs[0];
        let glyph = atlas
            .lookup_or_rasterize(run, run.glyphs[0].id, 1., &pinned)
            .expect("supported raster size");
        pinned.insert(glyph.entry.page);
    }
    atlas.release_frame_protection();
}

#[test]
fn glyph_pages_grow_to_a_frame_working_set_and_decay_after_a_calm() {
    let mut atlas = GlyphAtlas::with_max_pages(2);
    // The test font's glyphs are squares as large as the font size, so each
    // of these needs a page of its own. Six pages stay under the ceiling of
    // four times the configured budget.
    let mut text = test_font();
    let working_set: Vec<f32> = (0..6).map(|step| 640. + 25. * step as f32).collect();
    draw_frame(&mut atlas, &mut text, &working_set);
    assert_eq!(atlas.max_pages(), 6, "the first frame grew the budget");
    assert_eq!(atlas.live_page_count(), 6);
    let settled = atlas.counters();
    for _ in 0..10 {
        draw_frame(&mut atlas, &mut text, &working_set);
    }
    let counters = atlas.counters();
    assert_eq!(counters.glyph_page_evictions, settled.glyph_page_evictions);
    assert_eq!(counters.glyphs_rasterized, settled.glyphs_rasterized);
    assert_eq!(counters.glyph_pressure_skips, 0);
    assert_eq!(counters.glyph_page_budget, atlas.max_pages() as u64);

    // A calm screen draws one small glyph: the budget returns to the
    // configured two pages, retiring the rest.
    for _ in 0..CALM_FRAMES {
        draw_frame(&mut atlas, &mut text, &[14.]);
    }
    assert_eq!(atlas.max_pages(), 2);
    assert!(atlas.live_page_count() <= 2);
}

#[test]
fn glyph_pages_that_only_old_frames_drew_are_evicted_within_the_budget() {
    let mut atlas = GlyphAtlas::with_max_pages(2);
    let mut text = test_font();
    // Each frame draws a different large glyph, so no page is drawn again:
    // evicting the oldest is right, and the budget stays.
    for step in 0..24 {
        draw_frame(&mut atlas, &mut text, &[400. + 25. * step as f32]);
        for _ in 0..5 {
            atlas.release_frame_protection();
        }
    }
    assert_eq!(atlas.max_pages(), 2);
    assert!(atlas.counters().glyph_page_evictions > 0);
    assert_eq!(atlas.counters().glyph_budget_growths, 0);
}

const NONE_LIVE: fn(u32) -> bool = |_| false;

/// Uploads `ids` as one frame, 100 bytes each, and ends it. Returns how
/// many were admitted fresh rather than already retained.
fn upload_frame(cache: &mut SharedTextureCache<u32>, ids: &[u32]) -> usize {
    let mut uploads = 0;
    for &id in ids {
        if !cache.contains(&id) {
            uploads += 1;
        }
        let _ = cache.admit(id, 100, 1, &NONE_LIVE);
    }
    let _ = cache.end_frame(&NONE_LIVE);
    uploads
}

#[test]
fn texture_limits_grow_until_a_cycling_working_set_fits_and_decay_after_a_calm() {
    let base = SharedTextureBudget::new(100, 300);
    let mut cache = SharedTextureCache::with_limits(base);
    // Four images cycled through three slots evict the next one needed on
    // every upload until the limits grow.
    let working_set = [0, 1, 2, 3];
    for _ in 0..8 {
        upload_frame(&mut cache, &working_set);
    }
    assert!(cache.limits().max_bytes >= 400);
    assert!(cache.counters().budget_growths > 0);
    assert_eq!(cache.base_limits(), base);
    assert_eq!(upload_frame(&mut cache, &working_set), 0, "the set fits");

    for _ in 0..CALM_FRAMES {
        upload_frame(&mut cache, &[0]);
    }
    assert_eq!(cache.limits(), base);
    assert!(cache.retained_bytes() <= base.max_bytes);
}

#[test]
fn explicit_texture_limits_drop_adaptive_growth() {
    let mut cache = SharedTextureCache::with_limits(SharedTextureBudget::new(100, 300));
    for _ in 0..8 {
        upload_frame(&mut cache, &[0, 1, 2, 3]);
    }
    assert!(cache.limits().max_bytes > 300);
    let limits = SharedTextureBudget::new(100, 200);
    let _ = cache.set_limits(limits, &NONE_LIVE);
    assert_eq!(cache.limits(), limits);
    assert!(cache.retained_bytes() <= 200);
}
