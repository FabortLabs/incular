//! Cold path runs and serial equivalents through the real renderer.
#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{
    Brush, DisplayList, FillRule, LayerImageScene, LayerTree, PaintCommand, Path, Stroke,
};
use incular_wgpu::WgpuRenderer;
use std::sync::Arc;

fn renderer() -> Option<WgpuRenderer> {
    match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(gpu) => Some(gpu),
        Err(e) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No GPU: {e}");
            None
        }
        Err(e) => panic!("Required GPU: {e}"),
    }
}

fn stars(count: usize, serial: bool) -> LayerImageScene {
    let mut list = DisplayList::new();
    for i in 0..count {
        let mut p = Path::builder();
        let x = 14. + (i % 8) as f32 * 20.;
        let y = 14. + (i / 8 % 8) as f32 * 20.;
        p.move_to(Offset::new(x + 13., y));
        for j in 1..96 {
            let (s, c) = (std::f32::consts::TAU * j as f32 / 96.).sin_cos();
            let radius = if j % 2 == 0 { 13. } else { 8. };
            p.line_to(Offset::new(x + c * radius, y + s * radius));
        }
        p.close();
        let path = Arc::new(p.build());
        let brush = Brush::Solid(Color::rgba(i as u8, 42, 215, 154));
        let command = match i % 4 {
            0 | 1 => PaintCommand::FillPath {
                path,
                brush,
                fill_rule: if i % 2 == 0 {
                    FillRule::NonZero
                } else {
                    FillRule::EvenOdd
                },
            },
            _ => PaintCommand::StrokePath {
                path,
                brush,
                stroke: Stroke {
                    width: if i % 2 == 0 { 0. } else { 0.35 },
                    ..Stroke::default()
                },
            },
        };
        if serial {
            list.push(PaintCommand::PushTransform {
                transform: Transform::IDENTITY,
            });
        }
        if i % 7 == 0 {
            list.push(command.clone());
        }
        list.push(command);
        if serial {
            list.push(PaintCommand::PopTransform);
        }
    }
    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(168., 168.));
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let picture = tree.create_picture(list, bounds);
    tree.set_children(root, vec![picture]);
    tree.set_root(root);
    tree.record_offset_layer_for_image(root, bounds, 1.)
        .unwrap()
}

#[test]
fn cold_mesh_run_matches_ordered_serial_draws_and_warm_replay() {
    let Some(mut gpu) = renderer() else { return };
    let image = stars(64, false);
    let first = gpu.capture_layer_image(&image).unwrap().rgba8;
    let cold = gpu.counters();
    assert_eq!(cold.path_gpu_uploads, 64);
    assert_eq!(cold.path_tessellation_cache_hits, 10);
    assert_eq!(cold.path_fill_tessellations, 32);
    assert_eq!(cold.path_stroke_tessellations, 32);
    // The first 48 draws contain 42 misses, the last 26 contain 22.
    // At most two helpers per batch, never one per path. A host can
    // legitimately decline a thread or have another renderer using them.
    assert!(cold.path_worker_tessellations <= 42);
    eprintln!("Helper jobs: {}", cold.path_worker_tessellations);
    if std::env::var_os("INCULAR_WGPU_REQUIRE_PATH_WORKERS").is_some() {
        assert!(cold.path_worker_tessellations > 0);
    }
    if std::thread::available_parallelism().is_ok_and(|n| n.get() <= 2) {
        assert_eq!(cold.path_worker_tessellations, 0);
    }
    assert!(first.as_chunks::<4>().0.iter().any(|rgba| rgba[3] > 154));
    assert!(first == gpu.capture_layer_image(&image).unwrap().rgba8);
    let warm = gpu.counters();
    assert_eq!(
        warm.path_worker_tessellations,
        cold.path_worker_tessellations
    );
    assert_eq!(warm.path_gpu_uploads, cold.path_gpu_uploads);
    assert_eq!(
        warm.path_tessellation_cache_hits - cold.path_tessellation_cache_hits,
        74
    );
    drop(gpu);

    // A separate renderer guarantees cold caches. Identity transforms
    // interrupt every run without altering placement or painter order.
    let mut reference = renderer().unwrap();
    let serial = reference
        .capture_layer_image(&stars(64, true))
        .unwrap()
        .rgba8;
    assert!(first == serial);
    let control = reference.counters();
    assert_eq!(control.path_worker_tessellations, 0);
    assert_eq!(control.path_gpu_uploads, cold.path_gpu_uploads);
    assert_eq!(control.path_cpu_vertices, cold.path_cpu_vertices);
    assert_eq!(control.path_cpu_indices, cold.path_cpu_indices);
    assert_eq!(control.path_mesh_bytes, cold.path_mesh_bytes);
}

#[test]
fn seven_unique_misses_with_a_duplicate_stay_serial() {
    let Some(mut gpu) = renderer() else { return };
    gpu.capture_layer_image(&stars(7, false)).unwrap();
    let cold = gpu.counters();
    assert_eq!(cold.path_gpu_uploads, 7);
    assert_eq!(cold.path_tessellation_requests, 8);
    assert_eq!(cold.path_worker_tessellations, 0);
}

/// A page that is built again records new paths with the geometry of the old
/// ones. Their meshes are still there.
#[test]
fn a_rebuilt_path_finds_its_mesh_after_the_old_path_is_gone() {
    let Some(mut gpu) = renderer() else { return };
    let first = gpu.capture_layer_image(&stars(8, false)).unwrap().rgba8;
    let cold = gpu.counters();
    assert_eq!(cold.path_gpu_uploads, 8);
    // No path of the first scene is left here, only what the renderer keeps.
    let again = gpu.capture_layer_image(&stars(8, false)).unwrap().rgba8;
    let warm = gpu.counters();
    assert!(first == again);
    assert_eq!(warm.path_gpu_uploads, cold.path_gpu_uploads);
    assert_eq!(
        warm.path_tessellation_cache_misses,
        cold.path_tessellation_cache_misses
    );
}
