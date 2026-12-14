//! Compare worker-eligible draws with cold serial equivalents through WGPU.
#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_platform::PhysicalSize;
use incular_rendering::{ClipCoverage, DisplayList, FillRule, GlyphRun, PaintCommand, Path};
use incular_text::{TextAlign, TextEngine, TextStyle};
use incular_wgpu::{FrameOutcome, WgpuRenderer};
use std::sync::Arc;

fn renderer() -> Option<WgpuRenderer> {
    match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(mut gpu) => {
            gpu.resize(PhysicalSize::new(1024, 256));
            Some(gpu)
        }
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No GPU: {error}");
            None
        }
        Err(error) => panic!("Required GPU: {error}"),
    }
}

fn capture(gpu: &mut WgpuRenderer, list: &DisplayList) -> Vec<u8> {
    gpu.request_capture();
    assert!(matches!(
        gpu.render(list, 1.).unwrap(),
        FrameOutcome::Presented(_)
    ));
    gpu.take_capture().unwrap().unwrap().rgba8
}

fn check_workers(count: u64) {
    eprintln!("Helper jobs: {count}");
    if std::thread::available_parallelism().is_ok_and(|n| n.get() <= 2) {
        assert_eq!(count, 0);
    } else if std::env::var_os("INCULAR_WGPU_REQUIRE_PATH_WORKERS").is_some() {
        assert!(count > 0);
    }
}

fn text(engine: &mut TextEngine, serial: bool) -> DisplayList {
    // Keep the original shaped IDs, glyph offsets and variation location,
    // splitting only the serial control into runs too short to parallelize.
    let mut list = DisplayList::new();
    for (index, value) in [
        "ABCDE ABCDE FGHIJKLMNOPQRSTUVWXYZ abcdefghijklmnopqrstuvwxyz 0123456789",
        "ÅÉß œ résumé Καλημέρα κόσμε Здравствуйте Привет мир",
        "abcdefghijklmnopqrstuvwxyz مرحبا بالعالم",
    ]
    .iter()
    .enumerate()
    {
        let layout = engine.layout(
            value,
            &TextStyle {
                size: 18.25,
                ..Default::default()
            },
            None,
            TextAlign::Start,
        );
        for run in layout.lines[0].runs.iter() {
            let mut positions = run.glyphs.to_vec();
            if index == 0 && positions.len() > 20 {
                // Invalid glyph in the middle must not consume its successor.
                positions[14].id = u16::MAX;
                // Same mask twice, exact duplicate then another quarter phase.
                positions[16] = positions[15];
                positions[17] = positions[15];
                positions[17].offset.x += 0.25;
            }
            for chunk in positions.chunks(if serial { 4 } else { usize::MAX }) {
                let mut positioned = GlyphRun {
                    glyphs: Arc::from(chunk),
                    ..run.as_ref().clone()
                };
                positioned.origin = positioned.origin + Offset::new(0.25, 40. * index as f32);
                list.push(PaintCommand::GlyphRun {
                    run: Arc::new(positioned),
                    color: Color::rgba(18, 63, 197, 173),
                });
            }
        }
    }
    list
}

#[test]
fn cold_unicode_phases_and_warm_masks_preserve_exact_order() {
    let Some(mut gpu) = renderer() else { return };
    let mut engine = TextEngine::new();
    let list = text(&mut engine, false);
    let first = capture(&mut gpu, &list);
    assert!(first.as_chunks::<4>().0.iter().any(|p| p[3] > 0));
    let cold = gpu.counters();
    check_workers(cold.glyph_worker_rasters);
    assert!(cold.glyph_worker_rasters < cold.glyphs_rasterized);
    assert!(cold.glyph_cache_hits > 0);
    assert!(capture(&mut gpu, &list) == first);
    let warm = gpu.counters();
    assert_eq!(cold.glyph_worker_rasters, warm.glyph_worker_rasters);
    assert_eq!(cold.glyph_atlas_uploads, warm.glyph_atlas_uploads);
    drop(gpu);

    let mut reference = renderer().unwrap();
    assert!(capture(&mut reference, &text(&mut engine, true)) == first);
    let control = reference.counters();
    assert_eq!(control.glyph_worker_rasters, 0);
    assert_eq!(cold.glyph_cache_hits, control.glyph_cache_hits);
    assert_eq!(cold.glyph_cache_misses, control.glyph_cache_misses);
    assert_eq!(cold.glyphs_rasterized, control.glyphs_rasterized);
    assert_eq!(cold.glyph_atlas_uploads, control.glyph_atlas_uploads);
    assert_eq!(cold.texture_upload_bytes, control.texture_upload_bytes);
    assert_eq!(cold.glyphs_skipped, control.glyphs_skipped);
}

#[test]
fn disabled_atlas_does_not_start_work_and_recovers_on_restore() {
    let Some(mut gpu) = renderer() else { return };
    let list = text(&mut TextEngine::new(), false);
    gpu.set_glyph_page_budget(0);
    let _ = capture(&mut gpu, &list);
    assert_eq!(gpu.counters().glyph_worker_rasters, 0);
    assert_eq!(gpu.counters().glyph_atlas_uploads, 0);
    gpu.set_glyph_page_budget(1);
    assert!(
        capture(&mut gpu, &list)
            .as_chunks::<4>()
            .0
            .iter()
            .any(|p| p[3] > 0)
    );
    check_workers(gpu.counters().glyph_worker_rasters);
}

fn clips(serial: bool, unique: bool) -> DisplayList {
    let mut list = DisplayList::new();
    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(1024., 256.));
    for index in 0..64 {
        let mut p = Path::builder();
        for k in 0..96 {
            let (s, c) = (std::f32::consts::TAU * k as f32 / 96.).sin_cos();
            let radius = if k % 2 == 0 {
                if unique {
                    30. - index as f32 * 0.05
                } else {
                    30.
                }
            } else {
                15.
            };
            let point = Offset::new(31. + c * radius, 31. + s * radius);
            if k == 0 {
                p.move_to(point);
            } else {
                p.line_to(point);
            }
        }
        p.close();
        let path = Arc::new(p.build());
        if serial {
            list.push(PaintCommand::PushClip { rect: bounds });
        }
        list.push(PaintCommand::PushTransform {
            transform: Transform::translation(Offset::new(
                (index % 16) as f32 * 58.25,
                (index / 16) as f32 * 55.,
            )),
        });
        let clip = PaintCommand::PushClipPath {
            path,
            fill_rule: if index % 2 == 0 {
                FillRule::NonZero
            } else {
                FillRule::EvenOdd
            },
            coverage: if index % 3 == 0 {
                ClipCoverage::AntiAlias
            } else {
                ClipCoverage::HardEdge
            },
            isolation: None,
        };
        list.push(clip.clone());
        if index % 4 == 0 {
            list.push(clip);
        }
        list.push(PaintCommand::Rect {
            rect: bounds,
            color: Color::rgba(index as u8, 81, 214, 172),
        });
        if index % 4 == 0 {
            list.push(PaintCommand::PopClip);
        }
        list.push(PaintCommand::PopClip);
        list.push(PaintCommand::PopTransform);
        if serial {
            list.push(PaintCommand::PopClip);
        }
    }
    list
}

#[test]
fn repeated_nested_stencils_keep_serial_mesh_order_and_pixels() {
    let Some(mut gpu) = renderer() else { return };
    let list = clips(false, true);
    let first = capture(&mut gpu, &list);
    let cold = gpu.counters();
    check_workers(cold.path_worker_tessellations);
    assert_eq!(cold.path_gpu_uploads, 64);
    assert_eq!(cold.path_tessellation_cache_hits, 16);
    assert!(first.as_chunks::<4>().0.iter().any(|p| p[3] > 0));
    assert!(capture(&mut gpu, &list) == first);
    let warm = gpu.counters();
    assert_eq!(
        warm.path_worker_tessellations,
        cold.path_worker_tessellations
    );
    assert_eq!(warm.path_gpu_uploads, cold.path_gpu_uploads);
    drop(gpu);
    let mut reference = renderer().unwrap();
    assert!(capture(&mut reference, &clips(true, true)) == first);
    let control = reference.counters();
    assert_eq!(control.path_worker_tessellations, 0);
    assert_eq!(control.path_gpu_uploads, cold.path_gpu_uploads);
    assert_eq!(control.path_cpu_vertices, cold.path_cpu_vertices);
    assert_eq!(control.path_cpu_indices, cold.path_cpu_indices);
    assert_eq!(control.path_mesh_bytes, cold.path_mesh_bytes);
}

#[test]
fn identical_stencils_across_transforms_only_build_each_fill_rule_once() {
    let Some(mut gpu) = renderer() else { return };
    let _ = capture(&mut gpu, &clips(false, false));
    let c = gpu.counters();
    assert_eq!(c.path_gpu_uploads, 2);
    assert_eq!(c.path_worker_tessellations, 0);
    assert_eq!(c.path_tessellation_cache_hits, 78);
}
