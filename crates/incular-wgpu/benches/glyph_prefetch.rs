//! Glyph masks a scrolled list rasterizes in the frames that show them.
//!
//! A 400×300 viewport scrolls 12 px a frame through 240 rows of text in
//! sizes that change from row to row, so rows keep bringing glyphs no
//! earlier row had. Without prefetching, each row's new masks are
//! rasterized in the frame it scrolls in; with it, the renderer prepares
//! them in earlier frames, so the visible-frame counts here stay near zero.
//!
//! Prints exact counts: the masks rasterized in visible frames (all, and
//! the worst single frame after the first) and the masks prefetched.
//! Needs a GPU adapter (lavapipe in CI); prints nothing without one.

use std::sync::Arc;

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_platform::PhysicalSize;
use incular_rendering::{DisplayList, LayerTree, PaintCommand};
use incular_text::{TextAlign, TextEngine, TextStyle};
use incular_wgpu::{FrameOutcome, WgpuRenderer};

const WIDTH: f32 = 400.;
const HEIGHT: f32 = 300.;
const ROW: f32 = 28.;
const ROWS: usize = 240;
const STEP: f32 = 12.;
const WORDS: [&str; 8] = [
    "quartz", "glyph", "vexing", "jumbo", "frisky", "whelk", "pixmap", "zebra",
];

fn main() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) => {
            eprintln!("glyph_prefetch: no GPU adapter ({error}); skipped");
            return;
        }
    };
    renderer.resize(PhysicalSize::new(WIDTH as u32, HEIGHT as u32));
    let mut text = TextEngine::new();
    let mut tree = LayerTree::new();
    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(WIDTH, ROW));
    let rows: Vec<_> = (0..ROWS)
        .map(|index| {
            let style = TextStyle {
                size: 11. + (index % 13) as f32,
                ..TextStyle::default()
            };
            let words = format!(
                "{index} {} {} {}",
                WORDS[index % 8],
                WORDS[(index / 8) % 8],
                WORDS[(index / 3) % 8]
            );
            let layout = text.layout(&words, &style, None, TextAlign::Start);
            let mut list = DisplayList::new();
            for run in layout.lines[0].runs.iter() {
                list.push(PaintCommand::GlyphRun {
                    run: Arc::clone(run),
                    color: Color::BLACK,
                });
            }
            let picture = tree.create_picture(list, bounds);
            let row =
                tree.create_transform(Transform::translation(Offset::new(0., index as f32 * ROW)));
            tree.set_children(row, vec![picture]);
            row
        })
        .collect();
    let scroll = tree.create_transform(Transform::IDENTITY);
    tree.set_children(scroll, rows);
    let clip = tree.create_clip_rect(Rect::from_origin_size(
        Offset::ZERO,
        Size::new(WIDTH, HEIGHT),
    ));
    tree.set_children(clip, vec![scroll]);
    tree.set_root(clip);

    let end = ROWS as f32 * ROW - HEIGHT;
    let (mut total, mut worst) = (0, 0);
    let mut offset = 0.;
    let mut first = true;
    while offset <= end {
        tree.update_transform(scroll, Transform::translation(Offset::new(0., -offset)));
        let scene = tree.flatten();
        let before = renderer.counters().glyph_cache_misses;
        let outcome = renderer.render(&scene, 1.).expect("frame renders");
        assert!(matches!(outcome, FrameOutcome::Presented(_)));
        let misses = renderer.counters().glyph_cache_misses - before;
        total += misses;
        if !first {
            worst = worst.max(misses);
        }
        first = false;
        offset += STEP;
    }
    let prefetched = renderer.counters().glyphs_prefetched;
    println!(
        "scroll_visible_glyph_misses={total} scroll_worst_frame_glyph_misses={worst} \
         scroll_glyphs_prefetched={prefetched}"
    );
}
