//! Allocation count (not time) of the WGPU renderer's window frames over a
//! list of rows whose colours change every frame, so each frame lowers,
//! packs and uploads every row (the scenes of `list_rows`). Build, layout,
//! paint and frame submission must not allocate in the steady state; this
//! counts what a lowered frame still allocates. The frames of a window being
//! resized count the pictures lowered again too. Prints `metric=value` pairs
//! that `scripts/bench.py` records.
//!
//! Only the rendering thread counts: the renderer compiles its pipelines on
//! background threads while the first frames render, and those one-time
//! allocations would otherwise land in whichever frames they overlap.
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_platform::PhysicalSize;
use incular_rendering::{
    Brush, DisplayList, FillRule, GlyphRun, ImageSampling, LayerTree, PaintCommand, Path, RRect,
};
use incular_text::{TextAlign, TextEngine, TextStyle};
use incular_wgpu::{GpuDevice, WgpuRenderer, external_texture};

struct Count;
static CALLS: AtomicUsize = AtomicUsize::new(0);
thread_local! {
    /// Set on the thread whose frames are measured.
    static COUNTED: Cell<bool> = const { Cell::new(false) };
}
fn count() {
    if COUNTED.try_with(Cell::get).unwrap_or(false) {
        CALLS.fetch_add(1, Relaxed);
    }
}
// SAFETY: forward the supplied pointer and layout to the system allocator.
unsafe impl GlobalAlloc for Count {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count();
        unsafe { System.alloc(layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        count();
        unsafe { System.realloc(ptr, layout, size) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}
#[global_allocator]
static ALLOC: Count = Count;

const WIDTH: f32 = 360.;
const ROW: f32 = 24.;
const ROWS: usize = 100;

fn label(text: &mut TextEngine) -> Arc<GlyphRun> {
    let style = TextStyle {
        size: 13.,
        ..TextStyle::default()
    };
    let layout = text.layout("Inbox: 12 unread messages", &style, None, TextAlign::Start);
    Arc::clone(&layout.lines[0].runs[0])
}

/// A star-like icon, as a vector icon set draws it.
fn icon() -> Arc<Path> {
    let mut builder = Path::builder();
    builder
        .move_to(Offset::new(7., 0.))
        .line_to(Offset::new(9., 5.))
        .line_to(Offset::new(14., 5.))
        .line_to(Offset::new(10., 8.))
        .line_to(Offset::new(12., 14.))
        .line_to(Offset::new(7., 10.))
        .line_to(Offset::new(2., 14.))
        .line_to(Offset::new(4., 8.))
        .line_to(Offset::new(0., 5.))
        .line_to(Offset::new(5., 5.))
        .close();
    Arc::new(builder.build())
}

/// A window frame of `ROWS` rows tinted by `hue`, each marked by an accent bar or, given
/// one, `icon`.
fn scene(run: &Arc<GlyphRun>, icon: Option<&Arc<Path>>, hue: u8) -> DisplayList {
    let frame = Rect::from_origin_size(Offset::ZERO, Size::new(WIDTH, ROW * ROWS as f32));
    let mut list = DisplayList::new();
    for index in 0..ROWS {
        let origin = Offset::new(0., ROW * index as f32);
        list.push(PaintCommand::RRect {
            rrect: RRect::uniform(
                Rect::from_origin_size(
                    origin + Offset::new(4., 1.),
                    Size::new(WIDTH - 8., ROW - 2.),
                ),
                6.,
            ),
            brush: Brush::Solid(Color::rgba(hue, (index * 7 % 251) as u8, 230, 255)),
        });
        if let Some(icon) = icon {
            list.push(PaintCommand::PushTransform {
                transform: Transform::translation(origin + Offset::new(6., 5.)),
            });
            list.push(PaintCommand::FillPath {
                path: Arc::clone(icon),
                brush: Brush::Solid(Color::rgba(200, hue, 40, 255)),
                fill_rule: FillRule::NonZero,
            });
            list.push(PaintCommand::PopTransform);
        } else {
            list.push(PaintCommand::Rect {
                rect: Rect::from_origin_size(origin + Offset::new(10., 6.), Size::new(4., 12.)),
                color: Color::rgba(200, hue, 40, 255),
            });
        }
        list.push(PaintCommand::PushTransform {
            transform: Transform::translation(origin + Offset::new(24., 4.)),
        });
        list.push(PaintCommand::GlyphRun {
            run: Arc::clone(run),
            color: Color::rgba(20, 20, hue, 255),
        });
        list.push(PaintCommand::PopTransform);
    }
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let picture = tree.create_picture(list, frame);
    tree.set_children(root, vec![picture]);
    tree.set_root(root);
    tree.flatten()
}

/// Frames each measurement averages over, after as many to warm up.
const FRAMES: usize = 32;

fn main() {
    COUNTED.set(true);
    let Ok(mut gpu) = pollster::block_on(WgpuRenderer::new_headless()) else {
        eprintln!("No GPU renderer; skipping lowering allocation bench");
        return;
    };
    gpu.resize(PhysicalSize::new(WIDTH as u32, (ROW * ROWS as f32) as u32));
    let run = label(&mut TextEngine::new());
    let icon = icon();
    for (metric, icon) in [
        ("list_frame_allocations", None),
        ("icon_list_frame_allocations", Some(&icon)),
    ] {
        let scenes: Vec<_> = (0..8_u8)
            .map(|hue| scene(&run, icon, hue.wrapping_mul(29)))
            .collect();
        for scene in &scenes {
            gpu.render(scene, 1.).expect("warm-up frame");
        }
        let before = CALLS.load(Relaxed);
        for frame in 0..FRAMES {
            std::hint::black_box(
                gpu.render(&scenes[frame % scenes.len()], 1.)
                    .expect("frame"),
            );
        }
        println!("{metric}={}", (CALLS.load(Relaxed) - before) / FRAMES);
    }
    external_texture_frames(&mut gpu);
    resized_frames(&mut gpu, &run);
}

/// Frames of a window that grows and shrinks by a pixel, as while its edge
/// is dragged. Its rows, a recording each, stay as they are.
fn resized_frames(gpu: &mut WgpuRenderer, run: &Arc<GlyphRun>) {
    let mut tree = LayerTree::new();
    let row = Rect::from_origin_size(Offset::ZERO, Size::new(WIDTH, ROW));
    let rows: Vec<_> = (0..ROWS)
        .map(|index| {
            let mut list = DisplayList::new();
            list.push(PaintCommand::RRect {
                rrect: RRect::uniform(row, 6.),
                brush: Brush::Solid(Color::rgba(40, (index * 7 % 251) as u8, 230, 255)),
            });
            list.push(PaintCommand::PushTransform {
                transform: Transform::translation(Offset::new(24., 4.)),
            });
            list.push(PaintCommand::GlyphRun {
                run: Arc::clone(run),
                color: Color::BLACK,
            });
            list.push(PaintCommand::PopTransform);
            let picture = tree.create_picture(list, row);
            let place =
                tree.create_transform(Transform::translation(Offset::new(0., ROW * index as f32)));
            tree.set_children(place, vec![picture]);
            place
        })
        .collect();
    let clip = tree.create_clip_rect(row);
    tree.set_children(clip, rows);
    tree.set_root(clip);
    let mut frame = |step: usize| {
        let width = WIDTH as u32 + step.min(2 * FRAMES - step) as u32;
        let height = (ROW * ROWS as f32) as u32;
        gpu.resize(PhysicalSize::new(width, height));
        tree.update_clip(
            clip,
            Rect::from_origin_size(Offset::ZERO, Size::new(width as f32, height as f32)),
        );
        let scene = tree.flatten();
        let reused = gpu.counters().pictures_reused;
        let before = CALLS.load(Relaxed);
        std::hint::black_box(gpu.render(&scene, 1.).expect("resized frame"));
        let calls = CALLS.load(Relaxed) - before;
        let reused = gpu.counters().pictures_reused - reused;
        (calls, ROWS - reused as usize)
    };
    for step in 0..FRAMES {
        frame(step);
    }
    let (mut calls, mut misses) = (0, 0);
    for step in FRAMES..2 * FRAMES {
        let (frame_calls, frame_misses) = frame(step);
        calls += frame_calls;
        misses += frame_misses;
    }
    println!("resized_list_frame_allocations={}", calls / FRAMES);
    println!("resized_list_picture_misses={}", misses / FRAMES);
}

/// Frames of a texture its producer keeps and announces every time.
fn external_texture_frames(gpu: &mut WgpuRenderer) {
    let texture = gpu
        .shared_context()
        .gpu()
        .create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width: 64,
                height: 64,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::empty(),
            view_formats: &[],
        })
        .expect("texture");
    let external = external_texture(move |_: &GpuDevice, _| Some(texture.clone()));
    let scenes: Vec<_> = (0..2 * FRAMES)
        .map(|_| {
            external.advance();
            let mut list = DisplayList::new();
            list.push(PaintCommand::ExternalTexture {
                frame: external.latest(),
                destination: Rect::from_origin_size(Offset::ZERO, Size::new(WIDTH, WIDTH)),
                sampling: ImageSampling::Linear,
            });
            list
        })
        .collect();
    let (warm_up, measured) = scenes.split_at(FRAMES);
    for scene in warm_up {
        gpu.render(scene, 1.).expect("warm-up frame");
    }
    let before = CALLS.load(Relaxed);
    for scene in measured {
        std::hint::black_box(gpu.render(scene, 1.).expect("frame"));
    }
    println!(
        "external_texture_frame_allocations={}",
        (CALLS.load(Relaxed) - before) / FRAMES
    );
}
