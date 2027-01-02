//! Actual renderer readbacks, with the experiment both off and on.
//! The fixture is a retained scrolling list with real text and fixed chrome.
#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_image::ImageHandle;
use incular_platform::PhysicalSize;
use incular_rendering::{
    BlendMode, DisplayList, GaussianBlur, ImageSampling, LayerId, LayerTree, PaintCommand,
    SlotTiming,
};
use incular_text::{TextAlign, TextEngine, TextStyle};
use incular_wgpu::{CapturedFrame, FrameOutcome, RenderStats, RendererError, WgpuRenderer};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

const W: f32 = 640.;
const H: f32 = 480.;
const X: f32 = 128.;
const Y: f32 = 64.;
const VW: f32 = 512.;
const VH: f32 = 416.;
const ROW: f32 = 32.;

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::from_origin_size(Offset::new(x, y), Size::new(width, height))
}

fn picture(tree: &mut LayerTree, bounds: Rect, color: Color) -> LayerId {
    let mut list = DisplayList::new();
    list.push(PaintCommand::Rect {
        rect: bounds,
        color,
    });
    tree.create_picture(list, bounds)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Variant {
    List,
    Rects,
    Aligned,
    Nested,
    Alpha,
    Sticky,
    Caret,
    Image,
    Blur,
    Backdrop,
    Transparent,
}

struct List {
    tree: LayerTree,
    scroll: LayerId,
    clip: LayerId,
    row: LayerId,
    overlay: Option<LayerId>,
}

impl List {
    fn new(variant: Variant) -> Self {
        let mut tree = LayerTree::new();
        let root = tree.create_transform(Transform::IDENTITY);
        let background = picture(
            &mut tree,
            rect(0., 0., W, H),
            Color::rgba(
                245,
                245,
                249,
                if variant == Variant::Transparent {
                    128
                } else {
                    255
                },
            ),
        );
        let header = picture(&mut tree, rect(0., 0., W, Y), Color::rgba(20, 25, 33, 255));
        let sidebar = picture(
            &mut tree,
            rect(0., Y, X, H - Y),
            Color::rgba(44, 50, 55, 255),
        );
        let stripe = picture(
            &mut tree,
            rect(X + 40., Y, VW - 40., VH),
            Color::rgba(190, 180, 210, 255),
        );
        let mut text = TextEngine::with_system_fonts(false);
        assert!(text.register_font_bytes_as("Inter", incular_tests::fonts::inter()));
        let image = ImageHandle::from_rgba8(
            2,
            2,
            [
                255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 0, 255,
            ],
        )
        .unwrap();
        let mut rows = Vec::new();
        let mut editable_row = None;
        // Long enough for the overscan and a jump larger than the viewport.
        for i in 0..160 {
            let bounds = rect(0., 0., VW + 80., ROW);
            let mut list = DisplayList::new();
            list.push(PaintCommand::Rect {
                rect: bounds,
                color: Color::rgba(
                    220 + (i % 28) as u8,
                    230 + (i % 24) as u8,
                    238 + (i % 13) as u8,
                    255,
                ),
            });
            list.push(PaintCommand::Rect {
                rect: rect(0., 0., 12., ROW),
                color: Color::rgba((i * 33) as u8, (i * 61) as u8, 172, 255),
            });
            let rule = if variant == Variant::Aligned { 4. } else { 1. };
            list.push(PaintCommand::Rect {
                rect: rect(32., ROW - rule, VW - 32., rule),
                color: Color::rgba(45, 55, 65, 255),
            });
            if variant != Variant::Rects {
                let layout = text.layout(
                    &format!(
                        "INC-{i:04}  |  Investigate retained rows – priority {}",
                        i % 5
                    ),
                    &TextStyle::new().font_family("Inter").font_size(16.),
                    None,
                    TextAlign::Start,
                );
                list.push(PaintCommand::PushTransform {
                    transform: Transform::translation(Offset::new(20., 6.)),
                });
                for run in layout.lines[0].runs.iter() {
                    list.push(PaintCommand::GlyphRun {
                        run: Arc::clone(run),
                        color: Color::BLACK,
                    });
                }
                list.push(PaintCommand::PopTransform);
            }
            if variant == Variant::Image {
                list.push(PaintCommand::Image {
                    image: image.clone(),
                    source: rect(0., 0., 2., 2.),
                    destination: rect(440., 4., 24., 24.),
                    sampling: ImageSampling::Linear,
                    is_anti_alias: false,
                    opacity: 1.,
                });
            }
            let p = tree.create_picture(list, bounds);
            if i == 2 {
                editable_row = Some(p);
            }
            let row =
                tree.create_transform(Transform::translation(Offset::new(0., i as f32 * ROW)));
            tree.set_children(row, [p]);
            rows.push(row);
        }
        let scroll = tree.create_transform(Transform::translation(Offset::new(X, Y)));
        tree.set_children(scroll, rows);
        let clip = tree.create_clip_rect(rect(X, Y, VW, VH));
        let group = match variant {
            Variant::Nested => {
                Some(tree.create_clip_rect(rect(X + 12., Y + 12., VW - 24., VH - 24.)))
            }
            Variant::Alpha => Some(tree.create_opacity(0.7)),
            Variant::Blur => Some(tree.create_blur(GaussianBlur::uniform(2.))),
            _ => None,
        };
        if let Some(group) = group {
            tree.set_children(group, [scroll]);
            tree.set_children(clip, [group]);
        } else {
            tree.set_children(clip, [scroll]);
        }
        let mut children = vec![background, header, sidebar];
        if variant == Variant::Alpha {
            children.push(stripe);
        }
        children.push(clip);
        let mut overlay = None;
        if matches!(
            variant,
            Variant::Sticky | Variant::Caret | Variant::Backdrop
        ) {
            let marker = picture(
                &mut tree,
                rect(X + 20., Y + 20., 120., 28.),
                Color::rgba(225, 100, 30, 255),
            );
            overlay = Some(marker);
            if variant == Variant::Backdrop {
                let effect = tree.create_backdrop_filter(
                    GaussianBlur::uniform(3.),
                    BlendMode::SrcOver,
                    true,
                );
                let effect_clip = tree.create_clip_rect(rect(X + 16., Y + 16., 128., 32.));
                tree.set_children(effect, [marker]);
                tree.set_children(effect_clip, [effect]);
                children.push(effect_clip);
            } else {
                children.push(marker);
            }
        }
        tree.set_children(root, children);
        tree.set_root(root);
        Self {
            tree,
            scroll,
            clip,
            row: editable_row.unwrap(),
            overlay,
        }
    }

    fn place(&mut self, dx: f32, dy: f32) -> DisplayList {
        self.tree.update_transform(
            self.scroll,
            Transform::translation(Offset::new(X + dx, Y + dy)),
        );
        self.tree.flatten()
    }
}

fn renderer(dpr: f64) -> Option<WgpuRenderer> {
    match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(mut gpu) => {
            gpu.resize(PhysicalSize::new(
                (f64::from(W) * dpr) as u32,
                (f64::from(H) * dpr) as u32,
            ));
            Some(gpu)
        }
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("no GPU for scroll reuse checks: {error}");
            None
        }
        Err(error) => panic!("required GPU unavailable: {error}"),
    }
}

fn render(gpu: &mut WgpuRenderer, scene: &DisplayList, dpr: f64) -> RenderStats {
    let FrameOutcome::Presented(stats) = gpu.render(scene, dpr).unwrap() else {
        panic!("expected presented frame")
    };
    stats
}

fn capture(gpu: &mut WgpuRenderer, scene: &DisplayList, dpr: f64) -> (CapturedFrame, RenderStats) {
    gpu.request_capture();
    let stats = render(gpu, scene, dpr);
    (gpu.take_capture().unwrap().unwrap(), stats)
}

struct Pair {
    full: WgpuRenderer,
    reuse: WgpuRenderer,
    dpr: f64,
    supported: bool,
}
impl Pair {
    fn new(dpr: f64) -> Option<Self> {
        let mut full = renderer(dpr)?;
        full.set_experimental_scroll_reuse(false);
        let mut reuse = renderer(dpr)?;
        let supported = reuse.set_experimental_scroll_reuse(true);
        if reuse.shared_context().gpu().device().adapter_info().backend == wgpu::Backend::Vulkan {
            assert!(supported, "headless Vulkan RGBA8 supports both copies");
        } else {
            assert!(!supported, "other backends intentionally fall back");
        }
        Some(Self {
            full,
            reuse,
            dpr,
            supported,
        })
    }

    fn compare(&mut self, scene: &DisplayList) -> RenderStats {
        let (expected, _) = capture(&mut self.full, scene, self.dpr);
        let (actual, stats) = capture(&mut self.reuse, scene, self.dpr);
        let count = expected
            .rgba8
            .as_chunks::<4>()
            .0
            .iter()
            .zip(actual.rgba8.as_chunks::<4>().0.iter())
            .filter(|(a, b)| a != b)
            .count();
        assert_eq!(
            (actual.width, actual.height),
            (expected.width, expected.height)
        );
        assert_eq!(count, 0, "complete readback differs at {count} pixels");
        stats
    }

    fn step(&mut self, list: &mut List, dx: f32, dy: f32, reuse: bool) -> RenderStats {
        let before = self.reuse.counters();
        let stats = self.compare(&list.place(dx, dy));
        assert_eq!(
            self.reuse.counters().scroll_reused_frames - before.scroll_reused_frames,
            u64::from(reuse && self.supported)
        );
        stats
    }

    fn prime(&mut self, list: &mut List) {
        self.step(list, 0., -8., false);
        self.step(list, 0., -12., false); // slot promotion
        self.step(list, 0., -16., true);
    }

    fn history(&self) -> u64 {
        self.reuse
            .memory_usage()
            .iter()
            .find(|entry| entry.name == "Scroll viewport history")
            .map_or(0, |entry| entry.bytes)
    }
}

#[test]
fn integer_one_pixel_large_diagonal_reversal_and_static_are_exact() {
    let Some(mut pair) = Pair::new(1.) else {
        return;
    };
    let mut list = List::new(Variant::List);
    pair.prime(&mut list);
    let before = pair.reuse.counters();
    let stats = pair.step(&mut list, 0., -17., true);
    if pair.supported {
        let after = pair.reuse.counters();
        assert_eq!(
            after.scroll_reused_pixels - before.scroll_reused_pixels,
            212_480
        );
        assert_eq!(
            after.scroll_redrawn_pixels - before.scroll_redrawn_pixels,
            512
        );
        assert_eq!(
            after.scroll_copy_bytes - before.scroll_copy_bytes,
            1_701_888
        );
        assert_eq!(pair.history(), 851_968);
        assert_eq!(stats.render_passes, 1);
    }
    pair.step(&mut list, 0., -16., true);
    let stats = pair.step(&mut list, -4., -20., true);
    if pair.supported {
        assert_eq!(stats.render_passes, 2);
    }
    pair.step(&mut list, 0., -16., true);
    pair.step(&mut list, 0., -16.5, false);
    assert_eq!(pair.history(), 0);
    pair.step(&mut list, 0., -20., false);
    pair.step(&mut list, 0., -24., true);
    pair.step(&mut list, 0., -600., false);
    pair.step(&mut list, 0., -604., true);
    let scene = list.tree.flatten();
    let before = pair.reuse.counters();
    assert!(matches!(
        pair.reuse.render(&scene, 1.).unwrap(),
        FrameOutcome::Unchanged
    ));
    pair.compare(&scene); // forced static readback still runs normal frame
    assert_eq!(
        pair.reuse.counters().scroll_copy_bytes,
        before.scroll_copy_bytes
    );
}

#[test]
fn mixed_dpr_uses_only_integral_physical_deltas_and_edges() {
    for dpr in [1.25, 1.5] {
        let Some(mut pair) = Pair::new(dpr) else {
            return;
        };
        let mut list = List::new(Variant::Aligned);
        pair.prime(&mut list); // 4 logical pixels = 5 or 6 physical
        pair.step(&mut list, 0., -17., false); // fractional delta
        pair.step(&mut list, 0., -20., false); // re-prime
        pair.step(&mut list, -4., -24., true); // diagonal exact
        pair.step(&mut list, 0., -20., true);
        let mut list = List::new(Variant::List); // one-logical-pixel rule
        for y in [-8., -12., -16., -20.] {
            pair.step(&mut list, 0., y, false);
        }
        assert_eq!(pair.history(), 0, "fractional physical edges rejected");
    }
}

#[test]
fn occluders_nested_transparency_effects_images_and_transforms_fall_back() {
    let Some(mut pair) = Pair::new(1.) else {
        return;
    };
    for variant in [
        Variant::Nested,
        Variant::Alpha,
        Variant::Sticky,
        Variant::Caret,
        Variant::Image,
        Variant::Blur,
        Variant::Backdrop,
        Variant::Transparent,
    ] {
        let mut list = List::new(variant);
        for i in 0..5 {
            if variant == Variant::Caret && i == 3 {
                let bounds = rect(X + 21., Y + 20., 3., 28.);
                let mut changed = DisplayList::new();
                changed.push(PaintCommand::Rect {
                    rect: bounds,
                    color: Color::BLACK,
                });
                list.tree
                    .update_picture(list.overlay.unwrap(), changed, bounds);
            }
            pair.step(&mut list, 0., -8. - i as f32 * 4., false);
        }
        assert_eq!(pair.history(), 0, "{variant:?}");
    }
    let mut list = List::new(Variant::List);
    pair.prime(&mut list);
    list.tree.update_transform(
        list.scroll,
        Transform::translation(Offset::new(X, Y - 16.)).then(Transform::rotation(0.03)),
    );
    let before = pair.reuse.counters().scroll_reused_frames;
    pair.compare(&list.tree.flatten());
    assert_eq!(pair.reuse.counters().scroll_reused_frames, before);
    assert_eq!(pair.history(), 0);
}

#[test]
fn revisions_clip_resize_trim_and_independent_capture_never_reuse_stale_pixels() {
    let Some(mut pair) = Pair::new(1.) else {
        return;
    };
    let mut list = List::new(Variant::List);
    pair.prime(&mut list);
    let bounds = rect(0., 0., VW + 80., ROW);
    let mut changed = DisplayList::new();
    changed.push(PaintCommand::Rect {
        rect: bounds,
        color: Color::rgba(40, 180, 90, 255),
    });
    list.tree.update_picture(list.row, changed, bounds);
    pair.step(&mut list, 0., -20., false);
    pair.step(&mut list, 0., -24., true);
    list.tree
        .update_clip(list.clip, rect(X + 4., Y, VW - 4., VH));
    pair.step(&mut list, 0., -28., false);
    pair.step(&mut list, 0., -32., true);
    pair.reuse.trim_idle();
    assert_eq!(pair.history(), 0);
    pair.step(&mut list, 0., -36., false);
    pair.step(&mut list, 0., -40., true);
    // A distinct layer capture must not replace the viewport backing.
    let mut independent = LayerTree::new();
    let child = picture(&mut independent, rect(0., 0., 8., 8.), Color::WHITE);
    let layer = independent.create_transform(Transform::IDENTITY);
    independent.set_children(layer, [child]);
    independent.set_root(layer);
    let image = independent
        .record_offset_layer_for_image(layer, rect(0., 0., 8., 8.), 1.)
        .unwrap();
    let actual = pair.reuse.capture_layer_image(&image).unwrap();
    assert!(actual.rgba8.iter().all(|&byte| byte == 255));
    pair.compare(&list.place(0., -44.));
    pair.reuse.forget_presented_scene();
    assert_eq!(pair.history(), 0);
    pair.step(&mut list, 0., -48., false);
    pair.step(&mut list, 0., -52., true);
    for gpu in [&mut pair.full, &mut pair.reuse] {
        gpu.resize(PhysicalSize::new(644, 484));
    }
    assert_eq!(pair.history(), 0);
    pair.step(&mut list, 0., -56., false);
    pair.step(&mut list, 0., -60., true);
    // A scale-only change on the same physical target invalidates history;
    // its half-device-pixel rule cannot prove exact square edges.
    pair.dpr = 0.5;
    pair.step(&mut list, 0., -64., false);
    assert_eq!(pair.history(), 0);
    pair.dpr = 1.;
    pair.step(&mut list, 0., -68., false);
    pair.step(&mut list, 0., -72., true);
    for gpu in [&mut pair.full, &mut pair.reuse] {
        gpu.set_scene_origin(Offset::new(4., 0.));
    }
    assert_eq!(pair.history(), 0);
    pair.step(&mut list, 0., -76., false);
    // Disabled experiment releases ownership and re-establishes default path.
    assert!(!pair.reuse.set_experimental_scroll_reuse(false));
    assert_eq!(pair.history(), 0);
    pair.step(&mut list, 0., -80., false);
}

#[test]
fn animated_future_endpoint_and_failed_frame_do_not_publish_history() {
    let Some(mut pair) = Pair::new(1.) else {
        return;
    };
    let mut list = List::new(Variant::List);
    pair.prime(&mut list);
    // A future animation's frame is deterministic at its start value; both
    // renders can compare every byte without wall-clock jitter.
    let future = incular_core::time::Instant::now() + Duration::from_secs(60);
    assert!(list.tree.animate_transform(
        list.scroll,
        Transform::translation(Offset::new(X, Y - 32.)),
        SlotTiming::linear(future, Duration::from_secs(2))
    ));
    let animating = list.tree.flatten();
    assert!(animating.slot_table().unwrap().animation(1).is_some());
    let before = pair.reuse.counters();
    pair.compare(&animating);
    assert_eq!(
        pair.reuse.counters().scroll_reused_frames,
        before.scroll_reused_frames
    );
    assert_eq!(pair.history(), 0);
    pair.step(&mut list, 0., -36., false);
    pair.step(&mut list, 0., -40., true);
    for gpu in [&mut pair.full, &mut pair.reuse] {
        gpu.resize(PhysicalSize::new(0, 0));
    }
    assert_eq!(pair.history(), 0);
    let next = list.place(0., -44.);
    assert!(matches!(
        pair.reuse.render(&next, 1.).unwrap(),
        FrameOutcome::Skipped(_)
    ));
    for gpu in [&mut pair.full, &mut pair.reuse] {
        gpu.resize(PhysicalSize::new(W as u32, H as u32));
    }
    pair.step(&mut list, 0., -48., false);
    pair.step(&mut list, 0., -52., true);
    let device = pair.reuse.shared_context().gpu().clone();
    device.device().destroy();
    let _ = device.device().poll(wgpu::PollType::Poll);
    assert!(device.is_lost());
    assert!(matches!(
        pair.reuse.render(&list.place(0., -56.), 1.),
        Err(RendererError::DeviceLost)
    ));
    assert_eq!(pair.history(), 0);
    // A fresh device cannot inherit the lost device's viewport.
    pair.reuse = renderer(1.).unwrap();
    pair.supported = pair.reuse.set_experimental_scroll_reuse(true);
    pair.step(&mut list, 0., -60., false);
    pair.step(&mut list, 0., -64., true);
}

#[test]
#[ignore = "paired warmed GPU work and timing engineering probe, not a CI threshold"]
fn warmed_list_scroll_cost() {
    for variant in [Variant::List, Variant::Rects] {
        let Some(mut pair) = Pair::new(1.) else {
            return;
        };
        if !pair.supported {
            return;
        }
        let mut list = List::new(variant);
        let wait = |gpu: &WgpuRenderer| {
            gpu.shared_context()
                .gpu()
                .device()
                .poll(wgpu::PollType::Wait {
                    submission_index: None,
                    timeout: Some(Duration::from_secs(10)),
                })
                .unwrap();
        };
        for i in 0..12 {
            let scene = list.place(0., -(i as f32));
            render(&mut pair.full, &scene, 1.);
            wait(&pair.full);
            render(&mut pair.reuse, &scene, 1.);
            wait(&pair.reuse);
        }
        let old = pair.full.counters();
        let new = pair.reuse.counters();
        let mut cpu = [Vec::new(), Vec::new()];
        let mut total = [Vec::new(), Vec::new()];
        let mut counts = [[0u64; 4]; 2];
        for i in 12..76 {
            let scene = list.place(0., -(i as f32));
            for j in if i % 2 == 0 { [0, 1] } else { [1, 0] } {
                let gpu = if j == 0 {
                    &mut pair.full
                } else {
                    &mut pair.reuse
                };
                let start = Instant::now();
                let stats = render(gpu, &scene, 1.);
                cpu[j].push(start.elapsed().as_micros());
                wait(gpu);
                total[j].push(start.elapsed().as_micros());
                counts[j][0] += u64::from(stats.draw_calls);
                counts[j][1] += u64::from(stats.total_instances());
                counts[j][2] += u64::from(stats.render_passes);
                counts[j][3] += u64::from(stats.queue_submissions);
            }
        }
        for j in 0..2 {
            cpu[j].sort_unstable();
            total[j].sort_unstable();
        }
        let a = pair.full.counters();
        let b = pair.reuse.counters();
        println!(
            "{variant:?}: draws/prepared/pass/submits {:?} -> {:?}, CPU p50/p95 us {}/{} -> {}/{}, completion p50/p95 us {}/{} -> {}/{}, reused_frames={}, pixels={}, redrawn={}, copies_B={}, slot_skips={} -> {}, history_B={}",
            counts[0],
            counts[1],
            cpu[0][32],
            cpu[0][60],
            cpu[1][32],
            cpu[1][60],
            total[0][32],
            total[0][60],
            total[1][32],
            total[1][60],
            b.scroll_reused_frames - new.scroll_reused_frames,
            b.scroll_reused_pixels - new.scroll_reused_pixels,
            b.scroll_redrawn_pixels - new.scroll_redrawn_pixels,
            b.scroll_copy_bytes - new.scroll_copy_bytes,
            a.slot_instances_skipped - old.slot_instances_skipped,
            b.slot_instances_skipped - new.slot_instances_skipped,
            pair.history()
        );
        assert!(b.scroll_reused_frames - new.scroll_reused_frames > 40);
        pair.compare(&list.tree.flatten());
    }
}
