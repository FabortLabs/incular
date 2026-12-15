//! Snapped text takes a narrower stream than transformed text, without
//! changing how atlas-page draws merge or how glyphs sample their masks.
#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_platform::PhysicalSize;
use incular_rendering::{DisplayList, GlyphRun, LayerTree, PaintCommand};
use incular_text::{TextAlign, TextEngine, TextStyle};
use incular_wgpu::{FrameOutcome, WgpuRenderer};
use std::sync::Arc;

fn renderer() -> Option<WgpuRenderer> {
    match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(mut renderer) => {
            renderer.resize(PhysicalSize::new(512, 128));
            Some(renderer)
        }
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for glyph streams: {error}");
            None
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    }
}

fn run(engine: &mut TextEngine, n: usize) -> Arc<GlyphRun> {
    let layout = engine.layout(
        &"M".repeat(n),
        &TextStyle {
            size: 12.,
            ..Default::default()
        },
        None,
        TextAlign::Start,
    );
    let run = layout.lines[0].runs[0].clone();
    assert_eq!(run.glyphs.len(), n);
    run
}

fn paint(list: &mut DisplayList, run: &Arc<GlyphRun>, transform: Transform, clear: bool) {
    list.push(PaintCommand::PushTransform { transform });
    list.push(if clear {
        PaintCommand::ClearGlyphRun { run: run.clone() }
    } else {
        PaintCommand::GlyphRun {
            run: run.clone(),
            color: Color::rgba(42, 178, 96, 187),
        }
    });
    list.push(PaintCommand::PopTransform);
}

fn render(gpu: &mut WgpuRenderer, list: &DisplayList, scale: f64) -> Vec<u8> {
    gpu.request_capture();
    assert!(matches!(
        gpu.render(list, scale).unwrap(),
        FrameOutcome::Presented(_)
    ));
    gpu.take_capture().unwrap().unwrap().rgba8
}

#[test]
fn compact_text_uploads_one_record_per_glyph_without_splitting_mixed_runs() {
    let mut engine = TextEngine::new();
    let label = run(&mut engine, 32);
    for (first, second, stride) in [
        (Transform::IDENTITY, Transform::IDENTITY, 48),
        (Transform::scale(1.1), Transform::rotation(0.1), 72),
        (Transform::IDENTITY, Transform::rotation(0.1), 72),
    ] {
        let Some(mut gpu) = renderer() else { return };
        let mut list = DisplayList::new();
        for (y, transform) in [(3.4, first), (38.7, second)] {
            list.push(PaintCommand::PushTransform {
                transform: Transform::translation(Offset::new(2.25, y)),
            });
            paint(&mut list, &label, transform, false);
            list.push(PaintCommand::PopTransform);
        }
        let instance_memory = |gpu: &WgpuRenderer| {
            gpu.memory_usage()
                .into_iter()
                .find(|entry| entry.name == "Instance buffers")
                .unwrap()
                .bytes
        };
        let initial = instance_memory(&gpu);
        let before = gpu.counters();
        let rgba = render(&mut gpu, &list, 1.);
        assert!(rgba.as_chunks::<4>().0.iter().any(|p| p[3] != 0));
        let cold = gpu.counters();
        // A fresh renderer has room for one 72-byte affine glyph. Other
        // instance streams stay idle, so only the glyph buffer grows.
        assert_eq!(instance_memory(&gpu) - initial, 64 * stride - 72);
        assert_eq!(
            cold.glyph_instance_buffer_reallocations - before.glyph_instance_buffer_reallocations,
            1
        );
        assert_eq!(cold.glyph_instances - before.glyph_instances, 64);
        assert_eq!(cold.draw_breakdown.text - before.draw_breakdown.text, 1);
        assert_eq!(
            cold.buffer_upload_bytes - before.buffer_upload_bytes,
            64 * stride
        );
        assert_eq!(render(&mut gpu, &list, 1.), rgba);
        let warm = gpu.counters();
        assert_eq!(warm.buffer_upload_bytes, cold.buffer_upload_bytes);
        assert_eq!(
            warm.glyph_instance_buffer_reallocations,
            cold.glyph_instance_buffer_reallocations
        );
        assert_eq!(warm.draw_breakdown.text - cold.draw_breakdown.text, 1);
    }
}

fn line(x: f32, y: f32) -> Transform {
    Transform::translation(Offset::new(x, y))
}

fn row_scene(label: &Arc<GlyphRun>, isolated: bool, clear: bool) -> DisplayList {
    let mut list = DisplayList::new();
    if clear {
        list.push(PaintCommand::Rect {
            rect: Rect::from_origin_size(Offset::ZERO, Size::new(512., 128.)),
            color: Color::WHITE,
        });
    }
    for (index, transform) in [
        Transform::IDENTITY,
        Transform::rotation(0.025),
        Transform::IDENTITY,
    ]
    .into_iter()
    .enumerate()
    {
        let y = 24. * index as f32;
        if isolated {
            list.push(PaintCommand::PushClip {
                rect: Rect::from_origin_size(Offset::new(0., y), Size::new(240., 24.)),
            });
        }
        list.push(PaintCommand::PushTransform {
            transform: line(4.25, y + 2.45),
        });
        paint(&mut list, label, transform, clear);
        list.push(PaintCommand::PopTransform);
        if isolated {
            list.push(PaintCommand::PopClip);
        }
    }
    list
}

#[test]
fn adjacent_compact_and_affine_draws_match_unsplit_mixed_draw() {
    let Some(mut gpu) = renderer() else { return };
    let label = run(&mut TextEngine::new(), 8);
    for scale in [1., 1.5] {
        for clear in [false, true] {
            let before = gpu.counters();
            let reference = render(&mut gpu, &row_scene(&label, false, clear), scale);
            let mixed = gpu.counters();
            assert_eq!(mixed.draw_breakdown.text - before.draw_breakdown.text, 1);
            let split = render(&mut gpu, &row_scene(&label, true, clear), scale);
            assert_eq!(
                gpu.counters().draw_breakdown.text - mixed.draw_breakdown.text,
                3
            );
            assert!(
                reference
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|p| p[3] != if clear { 255 } else { 0 })
            );
            assert!(split == reference, "scale {scale}, clear {clear}");
        }
    }
}

#[test]
fn promoted_text_slots_match_fresh_lowering_across_baseline_rounding_and_resize() {
    let Some(mut gpu) = renderer() else { return };
    let Some(mut reference) = renderer() else {
        return;
    };
    let label = run(&mut TextEngine::new(), 12);
    let mut tree = LayerTree::new();
    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(136., 20.));
    let mut picture = DisplayList::new();
    paint(&mut picture, &label, line(2.25, 1.25), false);
    let layer = tree.create_picture(picture, bounds);
    let scroll = tree.create_transform(Transform::IDENTITY);
    tree.set_children(scroll, vec![layer]);
    let clip = tree.create_clip_rect(Rect::from_origin_size(
        Offset::new(8., 0.),
        Size::new(84., 56.),
    ));
    tree.set_children(clip, vec![scroll]);
    let root = tree.create_transform(Transform::IDENTITY);
    tree.set_children(root, vec![clip]);
    tree.set_root(root);
    for (index, (x, y)) in [
        (0., 0.),
        (1., 2.),
        (2., 5.),
        (3., 5.625),
        (2., 6.125),
        (2.25, 7.),
        (4.25, 9.),
    ]
    .into_iter()
    .enumerate()
    {
        if index == 6 {
            for renderer in [&mut gpu, &mut reference] {
                renderer.resize(PhysicalSize::new(230, 117));
            }
        }
        tree.update_transform(scroll, line(x, y));
        let scene = tree.flatten();
        let before = gpu.counters();
        let actual = render(&mut gpu, &scene, 2.);
        let after = gpu.counters();
        if index == 3 || index == 4 {
            assert_eq!(after.slot_table_frames, before.slot_table_frames + 1);
            assert_eq!(after.buffer_upload_bytes, before.buffer_upload_bytes);
            assert!(after.slot_table_upload_bytes > before.slot_table_upload_bytes);
        }
        if index >= 5 {
            assert_eq!(after.slot_table_frames, before.slot_table_frames);
        }
        let mut list = DisplayList::new();
        list.push(PaintCommand::PushClip {
            rect: Rect::from_origin_size(Offset::new(8., 0.), Size::new(84., 56.)),
        });
        paint(&mut list, &label, line(x + 2.25, y + 1.25), false);
        list.push(PaintCommand::PopClip);
        let expected = render(&mut reference, &list, 2.);
        assert!(expected.as_chunks::<4>().0.iter().any(|p| p[3] != 0));
        assert!(actual == expected, "scroll position {x},{y}");
    }
}

#[test]
fn cached_mixed_picture_keeps_the_affine_tail_when_replayed() {
    let Some(mut gpu) = renderer() else { return };
    let label = run(&mut TextEngine::new(), 8);
    let expected = render(&mut gpu, &row_scene(&label, true, false), 1.);
    let mut tree = LayerTree::new();
    let area = Rect::from_origin_size(Offset::ZERO, Size::new(512., 128.));
    let picture = tree.create_picture(row_scene(&label, false, false), area);
    let root = tree.create_transform(Transform::IDENTITY);
    tree.set_children(root, vec![picture]);
    tree.set_root(root);
    for replay in [false, true] {
        let scene = tree.record_offset_layer_for_image(root, area, 1.).unwrap();
        let before = gpu.counters();
        let actual = gpu.capture_layer_image(&scene).unwrap();
        let after = gpu.counters();
        assert_eq!(
            after.pictures_reused - before.pictures_reused,
            u64::from(replay)
        );
        assert_eq!(after.draw_breakdown.text - before.draw_breakdown.text, 1);
        assert!(actual.rgba8 == expected, "cached replay: {replay}");
    }
}

#[test]
fn odd_sized_text_batch_updates_just_one_aligned_color_word() {
    let Some(mut gpu) = renderer() else { return };
    let label = run(&mut TextEngine::new(), 1);
    let scene = |highlight| {
        let mut list = DisplayList::new();
        for i in 0..17 {
            list.push(PaintCommand::PushTransform {
                transform: line(i as f32 * 14. + 0.25, 4.),
            });
            list.push(PaintCommand::GlyphRun {
                run: label.clone(),
                color: if highlight && i == 7 {
                    Color::WHITE
                } else {
                    Color::BLACK
                },
            });
            list.push(PaintCommand::PopTransform);
        }
        list
    };
    let original = render(&mut gpu, &scene(false), 1.);
    let cold = gpu.counters();
    let highlighted = render(&mut gpu, &scene(true), 1.);
    let edited = gpu.counters();
    assert!(original != highlighted);
    assert_eq!(edited.buffer_upload_bytes - cold.buffer_upload_bytes, 4);
    assert_eq!(edited.draw_breakdown.text - cold.draw_breakdown.text, 1);
    assert!(render(&mut gpu, &scene(false), 1.) == original);
    assert_eq!(
        gpu.counters().buffer_upload_bytes - edited.buffer_upload_bytes,
        4
    );
}

#[test]
fn small_shared_atlas_matches_full_atlas_for_snapped_and_affine_glyphs() {
    let Some(mut compact) = renderer() else {
        return;
    };
    let Some(mut full) = renderer() else { return };
    full.set_glyph_page_budget(1); // Cold one-page configurations use the full side.
    let context = compact.shared_context();
    assert!(context.shared_memory_usage().is_empty());
    let mut engine = TextEngine::new();
    let layout = engine.layout(
        "ATLAS small 1.5x",
        &TextStyle::default(),
        None,
        TextAlign::Start,
    );
    let label = &layout.lines[0].runs[0];
    let mut scene = DisplayList::new();
    paint(
        &mut scene,
        label,
        Transform::translation(Offset::new(2.25, 4.)),
        false,
    );
    paint(
        &mut scene,
        label,
        Transform::translation(Offset::new(10., 30.)).then(Transform::rotation(0.1)),
        false,
    );
    let expected = render(&mut full, &scene, 1.5);
    assert!(expected.as_chunks::<4>().0.iter().any(|p| p[3] != 0));
    assert!(render(&mut compact, &scene, 1.5) == expected);
    let usage = |renderer: &WgpuRenderer| {
        renderer
            .shared_context()
            .shared_memory_usage()
            .into_iter()
            .find(|e| e.name == "Glyph atlas pages")
            .unwrap()
            .bytes
    };
    assert_eq!(usage(&full), 1024 * 1024);
    assert_eq!(usage(&compact), 512 * 512);
    assert_eq!(context.cache_usage().shared_bytes[2], 512 * 512);
    let mut sibling = pollster::block_on(WgpuRenderer::new_headless_with_shared(context)).unwrap();
    sibling.resize(PhysicalSize::new(512, 128));
    assert!(render(&mut sibling, &scene, 1.5) == expected);
    assert_eq!(sibling.counters().texture_upload_bytes, 0);
    assert_eq!(usage(&sibling), usage(&compact));
}
