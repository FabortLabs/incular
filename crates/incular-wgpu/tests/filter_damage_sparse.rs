//! Retained effect damage fixtures: compare the actual rasterized work with
//! an independent full recompute and compare every captured color byte.
#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_platform::PhysicalSize;
use incular_rendering::{
    BackdropEffect, BlendMode, BlurProfile, ClipCoverage, DisplayList, FillRule, GaussianBlur,
    ImageFilter, LayerId, Morphology, MorphologyOp, PaintCommand, Path, TileMode,
};
use incular_wgpu::{CapturedFrame, FrameOutcome, GpuCounters, WgpuRenderer};
use std::{sync::Arc, time::Instant};

fn renderer(width: u32, height: u32) -> Option<WgpuRenderer> {
    match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(mut renderer) => {
            renderer.resize(PhysicalSize::new(width, height));
            Some(renderer)
        }
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No wgpu renderer for filter damage: {error}");
            None
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    }
}

fn frame(gpu: &mut WgpuRenderer, scene: &DisplayList, scale: f64) -> CapturedFrame {
    gpu.request_capture();
    assert!(matches!(
        gpu.render(scene, scale).unwrap(),
        FrameOutcome::Presented(_)
    ));
    gpu.take_capture().expect("requested capture").unwrap()
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_origin_size(Offset::new(x, y), Size::new(w, h))
}

fn fill(list: &mut DisplayList, bounds: Rect, color: Color) {
    list.push(PaintCommand::Rect {
        rect: bounds,
        color,
    });
}

// Distinct clip runs prevent lowering from treating both marks as one draw.
fn marked(list: &mut DisplayList, bounds: Rect, marks: &[(f32, f32, f32, Color)], bg: Color) {
    fill(list, bounds, bg);
    for &(x, y, size, color) in marks {
        let clip = rect(x, y, size, size);
        list.push(PaintCommand::PushClip { rect: clip });
        fill(list, clip, color);
        list.push(PaintCommand::PopClip);
    }
}

fn blur_scene(
    id: u32,
    generation: u64,
    area: Rect,
    sigma: [f32; 2],
    tile: TileMode,
    backdrop: bool,
    marks: &[(f32, f32, f32, Color)],
    bg: Color,
) -> DisplayList {
    let mut list = DisplayList::new();
    let blur = GaussianBlur::new(sigma[0], sigma[1]);
    if backdrop {
        marked(&mut list, area, marks, bg);
        list.push(PaintCommand::PushClip { rect: area });
        list.push(PaintCommand::PushBackdropFilter {
            layer: LayerId::canvas_group(id),
            effect: Arc::new(BackdropEffect {
                image_filter: Some(Arc::new(ImageFilter::blur_with_tile_mode(
                    sigma[0], sigma[1], tile,
                ))),
                ..blur.into()
            }),
            blend_mode: BlendMode::Src,
            enabled: true,
            stage: None,
            backdrop_key: None,
            generation,
            bounds: area,
        });
        list.push(PaintCommand::PopEffect);
        list.push(PaintCommand::PopClip);
    } else {
        list.push(PaintCommand::PushBlur {
            layer: LayerId::canvas_group(id),
            blur,
            profile: BlurProfile::Gaussian,
            tile_mode: tile,
            sample_bounds: None,
            placement: None,
            generation,
            bounds: area,
        });
        marked(&mut list, area, marks, bg);
        list.push(PaintCommand::PopEffect);
    }
    list
}

fn morphology_scene(
    id: u32,
    generation: u64,
    area: Rect,
    radii: [u32; 2],
    op: MorphologyOp,
    backdrop: bool,
    projection: Option<Transform>,
    marks: &[(f32, f32, f32, Color)],
    bg: Color,
) -> DisplayList {
    // Zero *device* taps are reachable with an active subpixel logical
    // radius. A literal logical zero bypasses the filter entirely.
    let logical = radii.map(|r| if r == 0 { 0.125 } else { r as f32 });
    let mut list = DisplayList::new();
    if backdrop {
        marked(&mut list, area, marks, bg);
        let effect = match op {
            MorphologyOp::Dilate => ImageFilter::dilate(logical[0], logical[1]),
            MorphologyOp::Erode => ImageFilter::erode(logical[0], logical[1]),
        };
        list.push(PaintCommand::PushBackdropFilter {
            layer: LayerId::canvas_group(id),
            effect: Arc::new(BackdropEffect {
                image_filter: Some(Arc::new(effect)),
                ..GaussianBlur::uniform(0.).into()
            }),
            blend_mode: BlendMode::Src,
            enabled: true,
            stage: None,
            backdrop_key: None,
            generation,
            bounds: area,
        });
        list.push(PaintCommand::PopEffect);
    } else {
        list.push(PaintCommand::PushMorphology {
            layer: LayerId::canvas_group(id),
            filter: Morphology::new(op, logical[0], logical[1]),
            stage: Arc::new(Transform::IDENTITY),
            projection: projection.map(Arc::new),
            generation,
            bounds: area,
        });
        marked(&mut list, area, marks, bg);
        list.push(PaintCommand::PopEffect);
    }
    list
}

fn identical(a: &CapturedFrame, b: &CapturedFrame) {
    assert_eq!((a.width, a.height), (b.width, b.height));
    if let Some(i) = a.rgba8.iter().zip(&b.rgba8).position(|(a, b)| a != b) {
        panic!(
            "pixel ({}, {}) channel {} differs: {:?} vs {:?}",
            (i / 4) as u32 % a.width,
            (i / 4) as u32 / a.width,
            i % 4,
            &a.rgba8[i / 4 * 4..i / 4 * 4 + 4],
            &b.rgba8[i / 4 * 4..i / 4 * 4 + 4]
        );
    }
}

fn blur_work(before: GpuCounters, after: GpuCounters) -> [u64; 4] {
    [
        after.blur_downsample_texels - before.blur_downsample_texels,
        after.blur_horizontal_texels - before.blur_horizontal_texels,
        after.blur_vertical_texels - before.blur_vertical_texels,
        after.blur_output_texels - before.blur_output_texels,
    ]
}

fn morph_work(before: GpuCounters, after: GpuCounters) -> [u64; 2] {
    [
        after.morphology_horizontal_texels - before.morphology_horizontal_texels,
        after.morphology_vertical_texels - before.morphology_vertical_texels,
    ]
}

#[test]
fn opposite_corner_blur_damage() {
    let Some(mut gpu) = renderer(2048, 2048) else {
        return;
    };
    let mut fresh = renderer(2048, 2048).unwrap();
    let area = rect(0., 0., 2048., 2048.);
    let bg = Color::rgba(24, 36, 48, 255);
    for (j, (sigma, backdrop)) in [([3., 3.], false), ([14., 14.], true)]
        .into_iter()
        .enumerate()
    {
        let id = 1 + j as u32;
        let before_marks = [
            (40., 40., 8., Color::WHITE),
            (1960., 1960., 8., Color::rgba(40, 180, 255, 255)),
        ];
        let after_marks = [
            (40., 40., 8., Color::rgba(255, 42, 9, 255)),
            (1960., 1960., 8., Color::rgba(11, 20, 240, 255)),
        ];
        let (a, b) = (&before_marks[..], &after_marks[..]);
        let initial = frame(
            &mut gpu,
            &blur_scene(id, 1, area, sigma, TileMode::Decal, backdrop, a, bg),
            1.,
        );
        let before = gpu.counters();
        let now = Instant::now();
        let actual = frame(
            &mut gpu,
            &blur_scene(id, 2, area, sigma, TileMode::Decal, backdrop, b, bg),
            1.,
        );
        let elapsed = now.elapsed();
        let after = gpu.counters();
        assert!(initial.rgba8 != actual.rgba8);
        fresh.trim_idle();
        let old = fresh.counters();
        let expected = frame(
            &mut fresh,
            &blur_scene(20 + id, 2, area, sigma, TileMode::Decal, backdrop, b, bg),
            1.,
        );
        let new = fresh.counters();
        identical(&actual, &expected);
        eprintln!(
            "blur opposite corners sigma={sigma:?} backdrop={backdrop} down/H/V/out={:?} cold={:?} passes={}/{} filter_draws={}/{} patch={} wall_ms={:.3}",
            blur_work(before, after),
            blur_work(old, new),
            after.offscreen_render_passes - before.offscreen_render_passes,
            new.offscreen_render_passes - old.offscreen_render_passes,
            after.filter_raster_draws - before.filter_raster_draws,
            new.filter_raster_draws - old.filter_raster_draws,
            after.partial_effect_updates - before.partial_effect_updates,
            elapsed.as_secs_f64() * 1000.
        );
    }
}

#[test]
fn morphology_retained_damage_metrics() {
    // Compile the morphology pipeline at a small extent before the large
    // software-adapter capture; the renderer's readback has a 5 s limit.
    let Some(mut gpu) = renderer(128, 128) else {
        return;
    };
    let warm = morphology_scene(
        999,
        1,
        rect(0., 0., 128., 128.),
        [4, 2],
        MorphologyOp::Dilate,
        false,
        None,
        &[(20., 20., 8., Color::WHITE)],
        Color::BLACK,
    );
    let _ = frame(&mut gpu, &warm, 1.);
    gpu.resize(PhysicalSize::new(2048, 2048));
    let mut fresh =
        pollster::block_on(WgpuRenderer::new_headless_with_shared(gpu.shared_context())).unwrap();
    fresh.resize(PhysicalSize::new(2048, 2048));
    let area = rect(0., 0., 2048., 2048.);
    for (i, (op, backdrop, radii)) in [
        (MorphologyOp::Dilate, false, [4, 2]),
        (MorphologyOp::Erode, false, [3, 7]),
        (MorphologyOp::Dilate, true, [2, 5]),
        (MorphologyOp::Erode, true, [3, 0]),
    ]
    .into_iter()
    .enumerate()
    {
        let id = 10 + i as u32;
        let (bg, ink, changed) = if op == MorphologyOp::Dilate {
            (
                Color::rgba(20, 35, 40, 255),
                Color::rgba(200, 170, 90, 255),
                Color::rgba(240, 200, 120, 255),
            )
        } else {
            (
                Color::rgba(200, 210, 220, 255),
                Color::rgba(30, 40, 80, 255),
                Color::rgba(10, 20, 30, 255),
            )
        };
        let initial_marks = [(800., 600., 32., ink)];
        let changed_marks = [(802., 601., 32., changed)];
        let original = frame(
            &mut gpu,
            &morphology_scene(id, 1, area, radii, op, backdrop, None, &initial_marks, bg),
            1.,
        );
        let before = gpu.counters();
        let now = Instant::now();
        let actual = frame(
            &mut gpu,
            &morphology_scene(id, 2, area, radii, op, backdrop, None, &changed_marks, bg),
            1.,
        );
        let elapsed = now.elapsed();
        let after = gpu.counters();
        assert!(original.rgba8 != actual.rgba8);
        fresh.trim_idle();
        let old = fresh.counters();
        let expected = frame(
            &mut fresh,
            &morphology_scene(
                30 + id,
                2,
                area,
                radii,
                op,
                backdrop,
                None,
                &changed_marks,
                bg,
            ),
            1.,
        );
        let new = fresh.counters();
        identical(&actual, &expected);
        eprintln!(
            "morphology op={op:?} backdrop={backdrop} r={radii:?} H/V={:?} cold={:?} passes={}/{} filter_draws={}/{} patch={} wall_ms={:.3}",
            morph_work(before, after),
            morph_work(old, new),
            after.offscreen_render_passes - before.offscreen_render_passes,
            new.offscreen_render_passes - old.offscreen_render_passes,
            after.filter_raster_draws - before.filter_raster_draws,
            new.filter_raster_draws - old.filter_raster_draws,
            after.partial_effect_updates - before.partial_effect_updates,
            elapsed.as_secs_f64() * 1000.
        );
    }
}

#[test]
fn wide_morphology_scalar_baseline() {
    let Some(mut gpu) = renderer(512, 512) else {
        return;
    };
    let area = rect(0., 0., 512., 512.);
    for (i, radius) in [0, 1, 4, 16, 64, 128].into_iter().enumerate() {
        let before = gpu.counters();
        let now = Instant::now();
        let _ = frame(
            &mut gpu,
            &morphology_scene(
                100 + i as u32,
                1,
                area,
                [radius, 0],
                MorphologyOp::Dilate,
                false,
                None,
                &[(200., 200., 32., Color::WHITE)],
                Color::rgba(25, 40, 90, 255),
            ),
            1.,
        );
        let after = gpu.counters();
        let work = morph_work(before, after);
        eprintln!(
            "wide morphology baseline r={radius} H/V={work:?} upper_bound_taps={} passes={} wall_ms={:.3}",
            (work[0] + work[1]) * u64::from(2 * radius + 1),
            after.offscreen_render_passes - before.offscreen_render_passes,
            now.elapsed().as_secs_f64() * 1000.
        );
    }
}

#[test]
fn small_complex_clips_at_large_target_baseline() {
    let Some(mut gpu) = renderer(512, 512) else {
        return;
    };
    let mut path = Path::builder();
    for i in 0..512 {
        let angle = std::f32::consts::TAU * i as f32 / 512.;
        let radius = if i % 2 == 0 { 55. } else { 30. };
        let p = Offset::new(64. + radius * angle.cos(), 64. + radius * angle.sin());
        if i == 0 {
            path.move_to(p);
        } else {
            path.line_to(p);
        }
    }
    path.close();
    let path = Arc::new(path.build());
    for [w, h] in [[512, 512], [3840, 2160]] {
        gpu.resize(PhysicalSize::new(w, h));
        for i in 0..3 {
            let mut list = DisplayList::new();
            for x in [0., 180.] {
                list.push(PaintCommand::PushTransform {
                    transform: Transform::translation(Offset::new(x, 0.)),
                });
                list.push(PaintCommand::PushClipPath {
                    path: path.clone(),
                    fill_rule: FillRule::NonZero,
                    coverage: ClipCoverage::HardEdge,
                    isolation: None,
                });
                fill(
                    &mut list,
                    rect(0., 0., 128., 128.),
                    Color::rgba(120 + i * 10, 50, 80, 255),
                );
                list.push(PaintCommand::PopClip);
                list.push(PaintCommand::PopTransform);
            }
            fill(&mut list, rect(315., 20., 12., 12.), Color::WHITE);
            let before = gpu.counters();
            let _ = frame(&mut gpu, &list, 1.);
            let after = gpu.counters();
            let retained = gpu
                .memory_usage()
                .into_iter()
                .find(|e| e.name == "Cached clip stacks")
                .map_or((0, 0), |e| (e.count, e.bytes));
            eprintln!(
                "clip baseline {w}x{h} frame={i} mask_draws={} allocations={} retained={retained:?} per_stack_budget_bytes={}",
                after.stencil_mask_draws - before.stencil_mask_draws,
                after.clip_stack_allocations - before.clip_stack_allocations,
                u64::from(w) * u64::from(h) * 4
            );
        }
    }
}
