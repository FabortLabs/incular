//! Retained geometry across pages, cache eviction and deferred readback.
#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_platform::PhysicalSize;
use incular_rendering::{
    Brush, Canvas, ClipCoverage, DisplayList, FillRule, LayerImageScene, LayerTree, PaintCommand,
    Path, VertexMode, Vertices,
};
use incular_wgpu::WgpuRenderer;
use std::sync::Arc;

#[path = "../src/renderer/mesh_ranges.rs"]
mod mesh_ranges;

#[test]
fn reclaimed_ranges_coalesce_without_crossing_a_live_mesh() {
    let mut page = mesh_ranges::FreeRanges::new(120);
    let ranges: Vec<_> = (0..6).map(|_| page.take(20)).collect();
    for i in [1, 3, 2, 5] {
        page.release(ranges[i].clone());
    }
    assert_eq!(page.largest(), 60);
    assert_eq!(page.take(60), 20..80);
    assert_eq!(page.take(20), 100..120);
    assert_eq!(page.largest(), 0);
}

fn renderer() -> Option<WgpuRenderer> {
    match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(gpu) => Some(gpu),
        Err(e) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No GPU for mesh arenas: {e}");
            None
        }
        Err(e) => panic!("Required GPU: {e}"),
    }
}

const SIDE: usize = 192;

fn bounds() -> Rect {
    Rect::from_origin_size(Offset::ZERO, Size::new(SIDE as f32, SIDE as f32))
}

fn scene(list: DisplayList) -> LayerImageScene {
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let picture = tree.create_picture(list, bounds());
    tree.set_children(root, vec![picture]);
    tree.set_root(root);
    tree.record_offset_layer_for_image(root, bounds(), 1.)
        .unwrap()
}

fn icon(i: usize, notch: f32) -> Arc<Path> {
    let x = (i % 16 * 12) as f32;
    let y = (i / 16 * 12) as f32;
    let mut p = Path::builder();
    p.move_to(Offset::new(x + 1., y + 1.))
        .line_to(Offset::new(x + 11., y + 1.))
        .line_to(Offset::new(x + 11., y + 10.))
        .line_to(Offset::new(x + 6., y + notch))
        .line_to(Offset::new(x + 1., y + 10.))
        .close();
    Arc::new(p.build())
}

fn icons(range: std::ops::Range<usize>, notch: f32) -> DisplayList {
    let mut list = DisplayList::new();
    for i in range {
        list.push(PaintCommand::FillPath {
            path: icon(i, notch),
            brush: Brush::Solid(Color::rgba(i as u8, 42, 215, 255)),
            fill_rule: FillRule::NonZero,
        });
    }
    list
}

fn pixel(bytes: &[u8], x: usize, y: usize) -> &[u8] {
    let i = 4 * (SIDE * y + x);
    &bytes[i..i + 4]
}

#[test]
fn distinct_meshes_share_pages_and_replay_after_resize() {
    let Some(mut gpu) = renderer() else { return };
    let image = scene(icons(0..256, 6.));
    let first = gpu.capture_layer_image(&image).unwrap().rgba8;
    let cold = gpu.counters();
    assert_eq!(cold.path_gpu_uploads, 256);
    assert!(cold.path_buffers > 2 && cold.path_buffers < 16);
    assert_eq!(cold.path_buffers, cold.path_buffer_allocations);
    assert!(cold.path_mesh_bytes > 0 && cold.path_mesh_bytes <= cold.path_buffer_bytes);
    assert!(cold.path_index_buffer_binds < 16);
    let usage = gpu
        .memory_usage()
        .into_iter()
        .find(|e| e.name == "Path meshes")
        .unwrap();
    assert_eq!(
        (usage.count, usage.bytes),
        (cold.path_buffers, cold.path_buffer_bytes)
    );
    eprintln!(
        "256 icons: {} buffers, {} vertex / {} index binds, {} live / {} reserved bytes",
        cold.path_buffers,
        cold.path_vertex_buffer_binds,
        cold.path_index_buffer_binds,
        cold.path_mesh_bytes,
        cold.path_buffer_bytes
    );
    for i in 0..256 {
        assert_eq!(
            pixel(&first, i % 16 * 12 + 6, i / 16 * 12 + 3),
            [i as u8, 42, 215, 255]
        );
    }
    gpu.resize(PhysicalSize::new(120, 96));
    assert!(first == gpu.capture_layer_image(&image).unwrap().rgba8);
    assert_eq!(gpu.counters().path_gpu_uploads, cold.path_gpu_uploads);
}

#[test]
fn eviction_reuses_holes_without_mutating_an_earlier_submission() {
    let Some(mut gpu) = renderer() else { return };
    // Two such sets cannot fit in the same two buffers without returning
    // the old ranges. Keep one mesh pinned on each page through the trim.
    let original = scene(icons(0..160, 6.));
    let survivor = scene(icons(159..160, 6.));
    let replacement = scene(icons(0..159, 3.));
    let expected = gpu.capture_layer_image(&original).unwrap().rgba8;
    let pending = gpu.submit_layer_image(&original).unwrap();
    let first = gpu.counters();
    assert_eq!(first.path_buffers, 2);
    assert!(first.path_mesh_bytes * 2 > first.path_buffer_bytes);
    gpu.submit_layer_image(&survivor).unwrap();
    gpu.trim_idle();
    assert_eq!(gpu.counters().path_gpu_evictions, 159);
    let new = gpu.capture_layer_image(&replacement).unwrap().rgba8;
    assert_eq!(
        gpu.counters().path_buffer_allocations,
        first.path_buffer_allocations
    );
    assert_eq!(pixel(&new, 6, 5)[3], 0);
    assert!(pending.read_rgba8().unwrap().rgba8 == expected);
    assert!(gpu.capture_layer_image(&original).unwrap().rgba8 == expected);
    gpu.submit_layer_image(&scene(DisplayList::new())).unwrap();
    gpu.trim_idle();
    assert_eq!(gpu.counters().path_buffer_bytes, 0);
    assert_eq!(gpu.counters().path_buffers, 0);
    assert_eq!(gpu.counters().path_mesh_bytes, 0);
}

#[test]
fn stencil_and_color_meshes_survive_interleaved_quads_and_reordering() {
    let Some(mut gpu) = renderer() else { return };
    let mut list = icons(0..1, 6.);
    for i in 1..4 {
        list.push(PaintCommand::PushClipPath {
            path: icon(i, 5.),
            coverage: ClipCoverage::HardEdge,
            fill_rule: FillRule::NonZero,
            isolation: None,
        });
        list.push(PaintCommand::Rect {
            rect: bounds(),
            color: Color::rgba(50, i as u8, 190, 255),
        });
        list.push(PaintCommand::PopClip);
    }
    list.push(PaintCommand::FillPath {
        path: icon(4, 6.),
        brush: Brush::Solid(Color::rgba(5, 44, 60, 255)),
        fill_rule: FillRule::NonZero,
    });
    let image = scene(list);
    let first = gpu.capture_layer_image(&image).unwrap().rgba8;
    assert!(gpu.counters().stencil_mask_draws > 0);
    for i in 1..4 {
        assert_eq!(pixel(&first, 12 * i + 6, 3), [50, i as u8, 190, 255]);
        assert_eq!(pixel(&first, 12 * i + 6, 9)[3], 0);
    }
    assert_eq!(pixel(&first, 54, 3), [5, 44, 60, 255]);
    gpu.submit_layer_image(&scene(icons(5..32, 4.))).unwrap();
    gpu.trim_idle();
    assert!(first == gpu.capture_layer_image(&image).unwrap().rgba8);
}

#[test]
fn oversized_canvas_mesh_has_its_own_buffer_and_keeps_local_indices() {
    let Some(mut gpu) = renderer() else { return };
    let mut canvas = Canvas::default();
    for (i, count) in [1, 300, 1].into_iter().enumerate() {
        let x = (i * 12) as f32;
        let vertices = Vertices::new(
            VertexMode::Triangles,
            &[
                Offset::new(x, 1.),
                Offset::new(x + 10., 1.),
                Offset::new(x, 10.),
            ],
            Some(&[0, 1, 2].repeat(count)),
        )
        .unwrap();
        canvas.draw_solid_vertices(&vertices, Color::rgba(128, 20, i as u8, 255));
    }
    let pixels = gpu
        .capture_layer_image(&scene(canvas.finish()))
        .unwrap()
        .rgba8;
    for i in 0..3 {
        assert_eq!(pixel(&pixels, i * 12 + 2, 2), [128, 20, i as u8, 255]);
    }
    let counts = gpu.counters();
    assert_eq!(counts.path_buffers, 3); // shared vertex, oversized vertex, shared index
    assert_eq!(counts.path_mesh_bytes, 302 * (4 * 68 + 6 * 4));
}

#[test]
fn an_offscreen_pass_and_main_pass_share_geometry_without_changing_pixels() {
    let Some(mut gpu) = renderer() else { return };
    let mut group = icons(0..8, 6.);
    // Opaque overlap requires group isolation. A second path then covers
    // that rectangle on the right; the window pass uses the same page.
    group.push(PaintCommand::Rect {
        rect: Rect::from_origin_size(Offset::new(0., 0.), Size::new(24., 12.)),
        color: Color::rgba(0, 0, 0, 255),
    });
    group.push(PaintCommand::FillPath {
        path: icon(1, 6.),
        brush: Brush::Solid(Color::rgba(255, 0, 0, 255)),
        fill_rule: FillRule::NonZero,
    });
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let opacity = tree.create_opacity(0.5);
    let child = tree.create_picture(group, bounds());
    let main = tree.create_picture(icons(8..16, 6.), bounds());
    tree.set_children(opacity, vec![child]);
    tree.set_children(root, vec![opacity, main]);
    tree.set_root(root);
    let image = tree
        .record_offset_layer_for_image(root, bounds(), 1.)
        .unwrap();
    let pixels = gpu.capture_layer_image(&image).unwrap().rgba8;
    assert!(gpu.counters().offscreen_composite_draws > 0);
    assert_eq!(gpu.counters().path_gpu_uploads, 16);
    assert_eq!(gpu.counters().path_buffers, 2);
    assert_eq!(pixel(&pixels, 18, 3), [255, 0, 0, 128]);
    assert_eq!(pixel(&pixels, 102, 3), [8, 42, 215, 255]);
    assert!(pixels == gpu.capture_layer_image(&image).unwrap().rgba8);
    assert_eq!(gpu.counters().path_gpu_uploads, 16);
}

#[path = "../src/renderer/frame_commands.rs"]
mod frame_commands;

#[test]
fn a_loaned_encoder_blocks_range_recycling_even_after_a_nested_flush() {
    let instance =
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let Ok(adapter) =
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
    else {
        assert!(std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none());
        return;
    };
    let (device, queue) =
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).unwrap();
    let commands = frame_commands::CommandSlot::default();
    assert!(commands.fully_submitted());
    let outer = commands.lease(&device);
    assert!(!commands.fully_submitted());
    drop(commands.lease(&device));
    queue.submit(commands.take());
    assert!(commands.is_empty());
    assert!(!commands.fully_submitted());
    drop(outer);
    assert!(!commands.fully_submitted());
    queue.submit(commands.take());
    assert!(commands.fully_submitted());
}

#[test]
fn capture_only_renderers_age_out_unseen_meshes() {
    let Some(mut gpu) = renderer() else { return };
    let image = scene(icons(0..1, 6.));
    gpu.submit_layer_image(&image).unwrap();
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    tree.set_root(root);
    let tiny = Rect::from_origin_size(Offset::ZERO, Size::new(1., 1.));
    let empty = tree.record_offset_layer_for_image(root, tiny, 1.).unwrap();
    for _ in 0..599 {
        gpu.submit_layer_image(&empty).unwrap();
    }
    assert_eq!(gpu.counters().path_gpu_evictions, 0);
    gpu.submit_layer_image(&empty).unwrap();
    assert_eq!(gpu.counters().path_gpu_evictions, 1);
    assert_eq!(gpu.counters().path_buffers, 0);
    let replay = gpu.capture_layer_image(&image).unwrap().rgba8;
    assert_eq!(pixel(&replay, 6, 3), [0, 42, 215, 255]);
}
