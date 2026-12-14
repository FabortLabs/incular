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

    pub(super) fn renderer() -> Option<WgpuRenderer> {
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

    pub(super) fn generous_budget() -> incular_wgpu::PrefetchBudget<'static> {
        incular_wgpu::PrefetchBudget::until(
            incular_core::time::Instant::now() + std::time::Duration::from_secs(60),
        )
    }

    #[test]
    fn missed_deadlines_and_waiting_frames_defer_only_speculation() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let Some(mut gpu) = renderer() else { return };
        let mut text = TextEngine::new();
        let (mut tree, scroll) = list(&mut text);
        let scene = tree.flatten();
        let queued = AtomicUsize::new(1);
        let busy = incular_wgpu::PrefetchBudget::until(incular_core::time::Instant::now());
        let capture = |gpu: &mut WgpuRenderer, budget| {
            gpu.request_capture();
            assert!(matches!(
                gpu.render_with_budget(&scene, 1., budget).unwrap(),
                FrameOutcome::Presented(_)
            ));
            gpu.take_capture().unwrap().unwrap().rgba8
        };
        let late = capture(&mut gpu, busy);
        assert_eq!(gpu.counters().glyph_cache_misses, 2);
        assert_eq!(gpu.counters().glyphs_prefetched, 0);
        let schedule = generous_budget().yield_to(&queued);
        assert_eq!(capture(&mut gpu, schedule), late);
        assert_eq!(gpu.counters().glyphs_prefetched, 0);
        queued.store(0, Ordering::Relaxed);
        assert_eq!(capture(&mut gpu, schedule), late);
        let prepared = gpu.counters().glyphs_prefetched;
        assert_eq!(prepared as usize, scene.prefetch_pictures().len());
        assert!(prepared >= 10);
        eprintln!("optional masks: late=0, queued=0, spare={prepared}");
        assert_eq!(frame(&mut gpu, &mut tree, scroll, 2.), 0);
    }

    #[test]
    fn command_limit_resumes_inside_a_transformed_picture_after_a_late_frame() {
        let Some(mut gpu) = renderer() else { return };
        let mut text = TextEngine::new();
        let mut tree = LayerTree::new();
        let mut picture = DisplayList::new();
        let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(200., ROW));
        // Only the final command needs raster work. Exhaust the command
        // budget with the inner fractional translation still on the stack.
        for _ in 0..2047 {
            picture.push(PaintCommand::Rect {
                rect: bounds,
                color: Color::WHITE,
            });
        }
        picture.push(PaintCommand::PushTransform {
            transform: Transform::translation(Offset::new(0.5, 0.)),
        });
        picture.push(PaintCommand::GlyphRun {
            run: layout(&mut text, "G", 14.).lines[0].runs[0].clone(),
            color: Color::BLACK,
        });
        picture.push(PaintCommand::PopTransform);
        let hidden = tree.create_picture(picture, bounds);
        let move_row = tree.create_transform(Transform::translation(Offset::new(0., 60.)));
        tree.set_children(move_row, vec![hidden]);
        let clip =
            tree.create_clip_rect(Rect::from_origin_size(Offset::ZERO, Size::new(200., 40.)));
        tree.set_children(clip, vec![move_row]);
        tree.set_root(clip);
        let scene = tree.flatten();
        assert_eq!(scene.prefetch_pictures().len(), 1);
        gpu.render_with_budget(&scene, 1., generous_budget())
            .unwrap();
        assert_eq!(gpu.counters().glyphs_prefetched, 0);
        let late = incular_wgpu::PrefetchBudget::until(incular_core::time::Instant::now());
        gpu.render_with_budget(&scene, 1., late).unwrap();
        assert_eq!(gpu.counters().glyphs_prefetched, 0);
        gpu.render_with_budget(&scene, 1., generous_budget())
            .unwrap();
        assert_eq!(gpu.counters().glyphs_prefetched, 1);
        assert_eq!(
            frame(&mut gpu, &mut tree, move_row, 0.),
            0,
            "fractional mask phase retained"
        );
    }

    #[test]
    fn a_full_lookup_lane_yields_the_next_turn_to_picture_text() {
        let Some(mut gpu) = renderer() else {
            return;
        };
        let mut text = TextEngine::new();
        let (mut tree, scroll) = list(&mut text);
        let mut scene = tree.flatten();
        let nearby = scene.prefetch_pictures().len();
        assert!(nearby >= 10);
        // Even if all 2,048 lookups hit, this re-lowered direct run
        // consumes the whole per-frame cap if always scheduled first.
        let mut busy = first_run(&layout(&mut text, "Z", 14.)).clone();
        busy.glyphs = vec![busy.glyphs[0]; 2048].into();
        scene.push(PaintCommand::PushTransform {
            transform: Transform::translation(Offset::new(0., 70.)),
        });
        scene.push(PaintCommand::GlyphRun {
            run: Arc::new(busy),
            color: Color::BLACK,
        });
        scene.push(PaintCommand::PopTransform);
        let draw = |gpu: &mut WgpuRenderer, budget| {
            gpu.request_capture();
            gpu.render_with_budget(&scene, 1., budget).unwrap();
            gpu.take_capture().unwrap().unwrap().rgba8
        };
        let visible = draw(&mut gpu, generous_budget());
        assert_eq!(gpu.counters().glyphs_prefetched, 1);
        let late = incular_wgpu::PrefetchBudget::until(incular_core::time::Instant::now());
        assert_eq!(draw(&mut gpu, late), visible);
        assert_eq!(gpu.counters().glyphs_prefetched, 1);
        assert_eq!(draw(&mut gpu, generous_budget()), visible);
        assert_eq!(gpu.counters().glyphs_prefetched as usize, nearby + 1);
        let misses = frame(&mut gpu, &mut tree, scroll, 2.);
        assert_eq!(misses, 0);
        eprintln!(
            "2,048 repeated lookups: {nearby} approaching masks on next spare turn, {misses} scroll misses"
        );
    }

    #[test]
    fn re_lowering_a_long_culled_run_keeps_its_lookup_cursor() {
        let Some(mut gpu) = renderer() else { return };
        let mut text = TextEngine::new();
        let mut scene = DisplayList::new();
        let mut run = first_run(&layout(&mut text, "AB", 14.)).clone();
        let mut glyphs = vec![run.glyphs[0]; 2048];
        glyphs.push(run.glyphs[1]);
        run.glyphs = glyphs.into();
        scene.push(PaintCommand::PushTransform {
            transform: Transform::translation(Offset::new(0., 70.)),
        });
        scene.push(PaintCommand::GlyphRun {
            run: Arc::new(run),
            color: Color::BLACK,
        });
        scene.push(PaintCommand::PopTransform);
        gpu.render_with_budget(&scene, 1., generous_budget())
            .unwrap();
        assert_eq!(gpu.counters().glyphs_prefetched, 1);
        gpu.forget_presented_scene();
        gpu.render_with_budget(&scene, 1., generous_budget())
            .unwrap();
        assert_eq!(
            gpu.counters().glyphs_prefetched,
            2,
            "resumed after 2048 cached lookups"
        );
        gpu.render_with_budget(&scene, 2., generous_budget())
            .unwrap();
        assert_eq!(
            gpu.counters().glyphs_prefetched,
            3,
            "DPI change restarted the run"
        );
    }
    #[test]
    fn reversing_a_list_prepares_the_approaching_row_before_a_busy_trailing_row() {
        let Some(mut gpu) = renderer() else { return };
        let mut text = TextEngine::new();
        let mut tree = LayerTree::new();
        let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(200., ROW - 2.));
        // A long row behind the scroll consumes all 2,048 lookups if visited
        // first. The next approaching row needs masks not used anywhere else.
        let normal = layout(&mut text, "A", 14.);
        let distinct = layout(&mut text, "Z", 14.);
        let approaching = layout(&mut text, "BCDEFGHIJK", 14.);
        let busy = layout(&mut text, &"A".repeat(2048), 14.);
        let rows = (0..80)
            .map(|i| {
                let layout = match i {
                    39 => &approaching,
                    40 => &distinct,
                    43 => &busy,
                    _ => &normal,
                };
                let mut list = DisplayList::new();
                list.push(PaintCommand::GlyphRun {
                    run: layout.lines[0].runs[0].clone(),
                    color: Color::BLACK,
                });
                let picture = tree.create_picture(list, bounds);
                let row = tree
                    .create_transform(Transform::translation(Offset::new(0., i as f32 * ROW + 1.)));
                tree.set_children(row, vec![picture]);
                row
            })
            .collect();
        let scroll = tree.create_transform(Transform::translation(Offset::new(0., -41. * ROW)));
        tree.set_children(scroll, rows);
        let clip =
            tree.create_clip_rect(Rect::from_origin_size(Offset::ZERO, Size::new(200., 40.)));
        tree.set_children(clip, vec![scroll]);
        tree.set_root(clip);
        let late = incular_wgpu::PrefetchBudget::until(incular_core::time::Instant::now());
        gpu.render_with_budget(&tree.flatten(), 1., late).unwrap();
        assert_eq!(gpu.counters().glyphs_prefetched, 0);
        frame(&mut gpu, &mut tree, scroll, 40.);
        let prepared = gpu.counters().glyphs_prefetched;
        gpu.request_capture();
        let misses = frame(&mut gpu, &mut tree, scroll, 39.);
        let warm = gpu.take_capture().unwrap().unwrap().rgba8;
        let Some(mut cold) = renderer() else { return };
        cold.request_capture();
        cold.render_with_budget(&tree.flatten(), 1., late).unwrap();
        assert_eq!(warm, cold.take_capture().unwrap().unwrap().rgba8);
        eprintln!("approaching row: prepared {prepared}, visible misses {misses}");
        assert!(prepared >= 10);
        assert_eq!(misses, 0);
    }
}

#[cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]
mod images {
    use super::*;
    use incular_image::ImageHandle;
    use incular_platform::PhysicalSize;
    use incular_rendering::ImageSampling;
    use incular_wgpu::{PrefetchBudget, WgpuRenderer};

    fn list() -> (LayerTree, LayerId, Vec<ImageHandle>) {
        let mut tree = LayerTree::new();
        let mut images = Vec::new();
        let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(40., 20.));
        let rows = (0..18)
            .map(|i| {
                let side = if i == 2 { 128 } else { 32 };
                let image = ImageHandle::from_rgba8(
                    side,
                    side,
                    [i * 10, 23, 87, 255].repeat((side * side) as usize),
                )
                .unwrap();
                images.push(image.clone());
                let mut list = DisplayList::new();
                list.push(PaintCommand::Image {
                    image,
                    source: Rect::from_origin_size(
                        Offset::ZERO,
                        Size::new(side as f32, side as f32),
                    ),
                    destination: bounds,
                    sampling: if i == 3 {
                        ImageSampling::Nearest
                    } else {
                        ImageSampling::Linear
                    },
                    is_anti_alias: false,
                    opacity: 1.,
                });
                let picture = tree.create_picture(list, bounds);
                let row = tree
                    .create_transform(Transform::translation(Offset::new(0., 20. * f32::from(i))));
                tree.set_children(row, vec![picture]);
                row
            })
            .collect();
        let scroll = tree.create_transform(Transform::IDENTITY);
        tree.set_children(scroll, rows);
        let clip = tree.create_clip_rect(Rect::from_origin_size(Offset::ZERO, Size::new(40., 40.)));
        tree.set_children(clip, vec![scroll]);
        tree.set_root(clip);
        (tree, scroll, images)
    }

    #[test]
    fn visible_uploads_move_to_idle_budget_without_changing_scroll_pixels() {
        use std::sync::atomic::AtomicUsize;
        let Some(mut gpu) = super::renderer::renderer() else {
            return;
        };
        let Some(mut reference) = super::renderer::renderer() else {
            return;
        };
        let (mut tree, scroll, images) = list();
        let shared = gpu.shared_context();
        let mut other =
            pollster::block_on(WgpuRenderer::new_headless_with_shared(shared.clone())).unwrap();
        for r in [&mut gpu, &mut reference, &mut other] {
            r.resize(PhysicalSize::new(40, 40));
        }
        let draw = |r: &mut WgpuRenderer, scene: &DisplayList, budget: PrefetchBudget<'_>| {
            r.request_capture();
            let before = r.counters().texture_upload_bytes;
            r.render_with_budget(scene, 1., budget).unwrap();
            (
                r.take_capture().unwrap().unwrap().rgba8,
                r.counters().texture_upload_bytes - before,
            )
        };
        let expired = || PrefetchBudget::until(incular_core::time::Instant::now());
        let idle = super::renderer::generous_budget;
        let scene = tree.flatten();
        let queued = AtomicUsize::new(1);
        assert_eq!(
            draw(&mut gpu, &scene, idle().yield_to(&queued)),
            draw(&mut reference, &scene, expired())
        );
        let resident = |i: usize| shared.image_resource_identity(images[i].id()).is_some();
        assert!(resident(0) && resident(1) && !resident(4));
        let input = AtomicUsize::new(1);
        let interrupted = draw(&mut gpu, &scene, idle().yield_on_change(&input, 0));
        assert_eq!(interrupted, draw(&mut reference, &scene, expired()));
        assert_eq!(interrupted.1, 0);
        assert!(!resident(4));
        let before = shared.image_eviction_revision();
        let (_, prep) = draw(&mut gpu, &scene, idle());
        assert_eq!(prep, 2 * 32 * 32 * 4);
        assert!(!resident(2) && !resident(3) && resident(4) && resident(5) && !resident(6));
        assert_eq!(shared.image_eviction_revision(), before);
        tree.update_transform(scroll, Transform::translation(Offset::new(0., -80.)));
        let scene = tree.flatten();
        let (actual, warm) = draw(&mut other, &scene, expired());
        let (expected, cold) = draw(&mut reference, &scene, expired());
        assert!(actual == expected && actual.iter().any(|&b| b != 0));
        assert_eq!((cold, warm), (prep, 0));
        eprintln!(
            "input: 0 speculative bytes, spare {prep}, scroll {cold} -> {warm}, {} bytes equal",
            actual.len()
        );
        assert_eq!(draw(&mut gpu, &scene, expired()).1, 0);
    }

    #[test]
    fn a_busy_shared_cache_keeps_its_visible_working_set() {
        let Some(mut gpu) = super::renderer::renderer() else {
            return;
        };
        let shared = gpu.shared_context();
        let mut working = DisplayList::new();
        let rect = Rect::from_origin_size(Offset::ZERO, Size::new(1., 1.));
        let mut held = Vec::new();
        for i in 0..128 {
            let image = ImageHandle::from_rgba8(1, 1, vec![i, 33, 17, 255]).unwrap();
            held.push(image.clone());
            working.push(PaintCommand::Image {
                image,
                source: rect,
                destination: rect,
                sampling: ImageSampling::Linear,
                is_anti_alias: false,
                opacity: 1.,
            });
        }
        gpu.render(&working, 1.).unwrap();
        let revision = shared.image_eviction_revision();
        let (mut tree, _, images) = list();
        gpu.render_with_budget(&tree.flatten(), 1., super::renderer::generous_budget())
            .unwrap();
        assert!(
            held.iter()
                .all(|img| shared.image_resource_identity(img.id()).is_some())
        );
        assert!(
            images[2..]
                .iter()
                .all(|img| shared.image_resource_identity(img.id()).is_none())
        );
        assert_eq!(shared.image_eviction_revision(), revision);
    }
}
