//! Glyph masks prepared ahead: the atlas prefetches only into free space,
//! and the renderer rasterizes text just outside a clip after a frame, so
//! the frame that scrolls it into view finds its masks resident.

use std::collections::HashSet;
use std::sync::Arc;

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{DisplayList, GlyphRun, LayerId, LayerTree, PaintCommand};
use incular_text::{TextAlign, TextEngine, TextLayout, TextStyle};
use incular_wgpu::{GlyphAtlas, GlyphPrefetch, GlyphRasterRequest};

fn layout(text: &mut TextEngine, value: &str, size: f32) -> Arc<TextLayout> {
    let style = TextStyle {
        size,
        ..TextStyle::default()
    };
    text.layout(value, &style, None, TextAlign::Start)
}

fn first_run(layout: &TextLayout) -> &GlyphRun {
    &layout.lines[0].runs[0]
}

#[test]
fn a_prefetched_glyph_is_served_from_the_cache() {
    let mut atlas = GlyphAtlas::with_max_pages(4);
    let mut text = TextEngine::new();
    let layout = layout(&mut text, "g", 24.);
    let run = first_run(&layout);
    let request = GlyphRasterRequest::new(run.font_size, 1.);
    let glyph = run.glyphs[0].id;
    let protected = HashSet::new();
    assert!(matches!(
        atlas.prefetch_request(run, request, glyph, [0, 0], &protected),
        GlyphPrefetch::Rasterized(_)
    ));
    let counters = atlas.counters();
    assert_eq!(counters.glyphs_prefetched, 1);
    // Prefetch work stays out of the frame counters.
    assert_eq!(counters.glyphs_rasterized, 0);
    assert_eq!(counters.glyph_cache_misses, 0);
    assert!(matches!(
        atlas.prefetch_request(run, request, glyph, [0, 0], &protected),
        GlyphPrefetch::Cached
    ));
    let raster = atlas
        .lookup_or_rasterize_request(run, request, glyph, [0, 0], &protected)
        .expect("prefetched mask");
    assert!(raster.bitmap.is_none(), "served from the cache");
    let counters = atlas.counters();
    assert_eq!(
        (counters.glyph_cache_hits, counters.glyph_cache_misses),
        (1, 0)
    );
}

#[test]
fn prefetching_never_evicts_or_grows_the_atlas() {
    let mut atlas = GlyphAtlas::with_max_pages(1);
    let mut text = TextEngine::new();
    let layout = layout(&mut text, "ABCDEFGHIJKLMNOPQRSTUVWXYZ", 10.);
    let run = first_run(&layout);
    let protected = HashSet::new();
    let mut placed = Vec::new();
    let mut refused = false;
    'fill: for size in (40..400).step_by(3) {
        let request = GlyphRasterRequest::new(size as f32, 1.);
        for glyph in run.glyphs.iter() {
            match atlas.prefetch_request(run, request, glyph.id, [0, 0], &protected) {
                GlyphPrefetch::Rasterized(_) => placed.push((request, glyph.id)),
                GlyphPrefetch::Refused => {
                    refused = true;
                    break 'fill;
                }
                GlyphPrefetch::Cached | GlyphPrefetch::Unavailable => {}
            }
        }
    }
    assert!(refused, "the page filled up");
    assert!(placed.len() > 10);
    assert_eq!(atlas.live_page_count(), 1);
    let counters = atlas.counters();
    assert_eq!(counters.glyph_prefetch_refusals, 1);
    assert_eq!(counters.glyphs_prefetched, placed.len() as u64);
    assert_eq!(counters.glyph_page_evictions, 0);
    assert_eq!(counters.glyph_page_budget, 1);
    // Everything placed is still resident.
    for (request, glyph) in placed {
        let raster = atlas
            .lookup_or_rasterize_request(run, request, glyph, [0, 0], &protected)
            .expect("resident");
        assert!(raster.bitmap.is_none());
    }
    assert_eq!(atlas.counters().glyph_cache_misses, 0);
}

#[cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]
mod renderer {
    use super::*;
    use incular_platform::PhysicalSize;
    use incular_wgpu::{FrameOutcome, WgpuRenderer};

    const ROW: f32 = 20.;
    const LETTERS: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";

    fn renderer() -> Option<WgpuRenderer> {
        match pollster::block_on(WgpuRenderer::new_headless()) {
            Ok(mut renderer) => {
                renderer.resize(PhysicalSize::new(200, 40));
                Some(renderer)
            }
            Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
                eprintln!("No WGPU renderer for glyph prefetch: {error}");
                None
            }
            Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
        }
    }

    /// A 200×40 clipped list with one row per letter, each a picture of
    /// that letter alone, so every row brings a glyph no other row has.
    fn list(text: &mut TextEngine) -> (LayerTree, LayerId) {
        let mut tree = LayerTree::new();
        let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(200., ROW));
        let rows = LETTERS
            .chars()
            .enumerate()
            .map(|(index, letter)| {
                let layout = layout(text, &letter.to_string(), 14.);
                let mut list = DisplayList::new();
                list.push(PaintCommand::GlyphRun {
                    run: Arc::new(first_run(&layout).clone()),
                    color: Color::BLACK,
                });
                let picture = tree.create_picture(list, bounds);
                let row = tree
                    .create_transform(Transform::translation(Offset::new(0., index as f32 * ROW)));
                tree.set_children(row, vec![picture]);
                row
            })
            .collect();
        let scroll = tree.create_transform(Transform::IDENTITY);
        tree.set_children(scroll, rows);
        let clip =
            tree.create_clip_rect(Rect::from_origin_size(Offset::ZERO, Size::new(200., 40.)));
        tree.set_children(clip, vec![scroll]);
        tree.set_root(clip);
        (tree, scroll)
    }

    /// Scrolls to `rows` rows down and renders, returning the masks that
    /// frame had to rasterize.
    fn frame(renderer: &mut WgpuRenderer, tree: &mut LayerTree, scroll: LayerId, rows: f32) -> u64 {
        tree.update_transform(scroll, Transform::translation(Offset::new(0., -rows * ROW)));
        let scene = tree.flatten();
        let before = renderer.counters().glyph_cache_misses;
        assert!(matches!(
            renderer.render(&scene, 1.).unwrap(),
            FrameOutcome::Presented(_)
        ));
        renderer.counters().glyph_cache_misses - before
    }

    #[test]
    fn rows_scrolled_into_view_were_rasterized_ahead() {
        let Some(mut renderer) = renderer() else {
            return;
        };
        let mut text = TextEngine::new();
        let (mut tree, scroll) = list(&mut text);
        assert_eq!(frame(&mut renderer, &mut tree, scroll, 0.), 2, "A and B");
        let prefetched = renderer.counters().glyphs_prefetched;
        assert!(prefetched >= 10, "rows within the margin: {prefetched}");
        assert_eq!(renderer.counters().glyph_prefetch_refusals, 0);
        // C and D were prepared after the first frame.
        assert_eq!(frame(&mut renderer, &mut tree, scroll, 2.), 0);
        // Rows beyond the margin of both frames were not prepared.
        let far = frame(&mut renderer, &mut tree, scroll, 20.);
        assert!(far >= 2, "U and V at least: {far}");
    }
}
