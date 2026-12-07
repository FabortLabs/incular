//! One frame whose glyphs need more atlas pages than the configured budget.
//! A fixed budget evicts pages the same frame draws again and re-rasterizes
//! them every frame; the adaptive budget grows once and then serves hits.

use std::collections::HashSet;
use std::sync::Arc;

use criterion::{Criterion, criterion_group, criterion_main};
use incular_rendering::GlyphRun;
use incular_text::{TextAlign, TextEngine, TextStyle};
use incular_wgpu::GlyphAtlas;

fn frame(atlas: &mut GlyphAtlas, runs: &[Arc<GlyphRun>]) {
    let mut pinned = HashSet::new();
    for run in runs {
        if let Some(glyph) = atlas.lookup_or_rasterize(run, run.glyphs[0].id, 1., &pinned) {
            pinned.insert(glyph.entry.page);
        }
    }
    atlas.release_frame_protection();
}

fn bench(c: &mut Criterion) {
    let mut text = TextEngine::new();
    // Eight large glyphs: about four pages against a two-page budget.
    let runs: Vec<Arc<GlyphRun>> = (0..8)
        .map(|step| {
            let style = TextStyle {
                size: 640. + 25. * step as f32,
                ..TextStyle::default()
            };
            text.layout("A", &style, None, TextAlign::Start).lines[0].runs[0].clone()
        })
        .collect();
    let mut atlas = GlyphAtlas::with_max_pages(2);
    frame(&mut atlas, &runs);
    c.bench_function("glyph_budget/over_budget_frame", |b| {
        b.iter(|| frame(&mut atlas, &runs));
    });
}

criterion_group!(benches, bench);
criterion_main!(benches);
