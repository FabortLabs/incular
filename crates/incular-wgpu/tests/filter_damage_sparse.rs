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

#[expect(
    clippy::too_many_arguments,
    reason = "fixture exposes all filter and damage control dimensions"
)]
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

#[expect(
    clippy::too_many_arguments,
    reason = "fixture exposes all filter and damage control dimensions"
)]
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
            stage: projection.map(Arc::new),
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
#[ignore = "explicit GPU work measurement; run with --ignored"]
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
        let work = blur_work(before, after);
        let cold = blur_work(old, new);
        for (warm, full) in work.into_iter().zip(cold) {
            assert!(if full == 0 {
                warm == 0
            } else {
                warm > 0 && warm * 10 < full
            });
        }
        assert_eq!(
            after.partial_effect_updates - before.partial_effect_updates,
            1
        );
        assert_eq!(
            after.offscreen_render_passes - before.offscreen_render_passes,
            new.offscreen_render_passes - old.offscreen_render_passes
        );
        assert_eq!(
            after.filter_raster_draws - before.filter_raster_draws,
            2 * (new.filter_raster_draws - old.filter_raster_draws)
        );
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
#[ignore = "explicit GPU work measurement; run with --ignored"]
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
        let work = morph_work(before, after);
        let cold = morph_work(old, new);
        for (warm, full) in work.into_iter().zip(cold) {
            assert!(if full == 0 {
                warm == 0
            } else {
                warm > 0 && warm * 100 < full
            });
        }
        assert_eq!(
            after.partial_effect_updates - before.partial_effect_updates,
            1
        );
        assert_eq!(
            after.offscreen_render_passes - before.offscreen_render_passes,
            new.offscreen_render_passes - old.offscreen_render_passes
        );
        assert_eq!(
            after.filter_raster_draws - before.filter_raster_draws,
            new.filter_raster_draws - old.filter_raster_draws
        );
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
#[ignore = "explicit GPU work measurement; run with --ignored"]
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
#[ignore = "explicit GPU work measurement; run with --ignored"]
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

#[test]
fn sparse_blur_tiles_moves_removals_and_conservative_fallbacks() {
    let Some(mut gpu) = renderer(385, 257) else {
        return;
    };
    let mut fresh =
        pollster::block_on(WgpuRenderer::new_headless_with_shared(gpu.shared_context())).unwrap();
    fresh.resize(PhysicalSize::new(385, 257));
    let area = rect(3.25, 5.5, 246., 157.);
    let scale = 1.5;
    let bg = Color::rgba(23, 45, 67, 255);
    let red = Color::rgba(230, 40, 70, 255);
    let blue = Color::rgba(40, 80, 240, 220);
    let yellow = Color::rgba(230, 220, 30, 200);
    let far = [(10., 10., 6., red), (225., 145., 6., blue)];
    let moved = [(11., 11., 6., blue), (224., 144., 6., yellow)];
    let one = [(11., 11., 6., blue)];
    let next = [(11., 11., 6., red), (224., 144., 6., yellow)];
    for (i, tile) in [
        TileMode::Decal,
        TileMode::Mirror,
        TileMode::Clamp,
        TileMode::Repeated,
    ]
    .into_iter()
    .enumerate()
    {
        let id = 201 + i as u32;
        let sigma = [5., 3.];
        let _ = frame(
            &mut gpu,
            &blur_scene(id, 1, area, sigma, tile, true, &far, bg),
            scale,
        );
        for (j, (marks, base)) in [
            (&moved[..], bg),
            (&one[..], bg),
            (&next[..], bg),
            (&next[..], Color::rgba(60, 40, 21, 255)),
        ]
        .into_iter()
        .enumerate()
        {
            let before = gpu.counters();
            let actual = frame(
                &mut gpu,
                &blur_scene(id, j as u64 + 2, area, sigma, tile, true, marks, base),
                scale,
            );
            let after = gpu.counters();
            fresh.trim_idle();
            let old = fresh.counters();
            let expected = frame(
                &mut fresh,
                &blur_scene(
                    300 + id + j as u32,
                    j as u64 + 2,
                    area,
                    sigma,
                    tile,
                    true,
                    marks,
                    base,
                ),
                scale,
            );
            let new = fresh.counters();
            identical(&actual, &expected);
            let draws = after.filter_raster_draws - before.filter_raster_draws;
            let cold = new.filter_raster_draws - old.filter_raster_draws;
            eprintln!(
                "blur tile={tile:?} case={j} work={:?} draws={draws}/{cold} partial={}",
                blur_work(before, after),
                after.partial_effect_updates - before.partial_effect_updates
            );
            if tile == TileMode::Repeated {
                assert_eq!(
                    after.partial_effect_updates - before.partial_effect_updates,
                    0
                );
                assert_eq!(draws, cold);
            } else if j == 0 || j == 2 {
                assert_eq!(
                    after.partial_effect_updates - before.partial_effect_updates,
                    1
                );
                assert_eq!(draws, 2 * cold, "separated local damage in {tile:?}");
            } else if j == 1 {
                assert_eq!(
                    after.partial_effect_updates - before.partial_effect_updates,
                    1
                );
                assert_eq!(draws, cold, "one removed mark needs one scissor");
            } else {
                assert_eq!(after.partial_effect_updates, before.partial_effect_updates);
                assert_eq!(draws, cold, "dense background edit keeps a full pass");
            }
        }
    }
    for (i, tile) in [
        TileMode::Decal,
        TileMode::Clamp,
        TileMode::Mirror,
        TileMode::Repeated,
    ]
    .into_iter()
    .enumerate()
    {
        let id = 450 + i as u32;
        let sigma = [3., 1.];
        let _ = frame(
            &mut gpu,
            &blur_scene(id, 1, area, sigma, tile, false, &far, bg),
            scale,
        );
        let before = gpu.counters();
        let actual = frame(
            &mut gpu,
            &blur_scene(id, 2, area, sigma, tile, false, &moved, bg),
            scale,
        );
        let after = gpu.counters();
        fresh.trim_idle();
        let old = fresh.counters();
        let expected = frame(
            &mut fresh,
            &blur_scene(id + 10, 2, area, sigma, tile, false, &moved, bg),
            scale,
        );
        let new = fresh.counters();
        identical(&actual, &expected);
        if tile == TileMode::Decal {
            assert_eq!(
                after.partial_effect_updates - before.partial_effect_updates,
                1
            );
            assert_eq!(
                after.filter_raster_draws - before.filter_raster_draws,
                2 * (new.filter_raster_draws - old.filter_raster_draws)
            );
        } else {
            // A padded foreground extends beyond the source's sampling
            // period. The conservative original tile fallback survives.
            assert_eq!(after.partial_effect_updates, before.partial_effect_updates);
        }
    }
    // Overlapping expanded halos must use the single-union chain, even
    // when the unexpanded source rectangles were separate.
    let close = [(51., 51., 4., red), (63., 61., 4., blue)];
    let close_changed = [(51., 51., 4., blue), (63., 61., 4., yellow)];
    let tri = [
        (10., 10., 4., red),
        (115., 80., 4., blue),
        (225., 146., 4., yellow),
    ];
    let tri_changed = [
        (10., 10., 4., blue),
        (115., 80., 4., yellow),
        (225., 146., 4., red),
    ];
    for (i, (initial, changed)) in [
        (&close[..], &close_changed[..]),
        (&tri[..], &tri_changed[..]),
    ]
    .into_iter()
    .enumerate()
    {
        let id = 400 + i as u32;
        let sigma = [14., 3.];
        let _ = frame(
            &mut gpu,
            &blur_scene(id, 1, area, sigma, TileMode::Decal, true, initial, bg),
            scale,
        );
        let before = gpu.counters();
        let actual = frame(
            &mut gpu,
            &blur_scene(id, 2, area, sigma, TileMode::Decal, true, changed, bg),
            scale,
        );
        let after = gpu.counters();
        fresh.trim_idle();
        let old = fresh.counters();
        let expected = frame(
            &mut fresh,
            &blur_scene(id + 10, 2, area, sigma, TileMode::Decal, true, changed, bg),
            scale,
        );
        let new = fresh.counters();
        identical(&actual, &expected);
        assert_eq!(
            after.filter_raster_draws - before.filter_raster_draws,
            new.filter_raster_draws - old.filter_raster_draws,
            "joined halos or region overflow must not encode overlapping draws"
        );
    }
}

#[test]
fn morphology_damage_edges_projection_dense_and_resize() {
    let Some(mut gpu) = renderer(385, 257) else {
        return;
    };
    let mut fresh =
        pollster::block_on(WgpuRenderer::new_headless_with_shared(gpu.shared_context())).unwrap();
    fresh.resize(PhysicalSize::new(385, 257));
    let scale = 1.5;
    let area = rect(-4., 3.25, 248., 158.);
    // Non-opaque mixed color and a transparent eroding mark exercise
    // premultiplied extrema and the absorbing transparent exterior.
    let bg = Color::rgba(110, 130, 170, 180);
    let bright = Color::rgba(240, 80, 190, 220);
    let dim = Color::rgba(10, 30, 50, 90);
    let zero = Color::TRANSPARENT;
    for (i, (op, r, backdrop, projection)) in [
        (MorphologyOp::Dilate, [4, 2], false, None),
        (MorphologyOp::Erode, [3, 7], false, None),
        (MorphologyOp::Dilate, [64, 2], true, None),
        (MorphologyOp::Erode, [3, 0], true, None),
        (
            MorphologyOp::Dilate,
            [4, 2],
            false,
            Some(Transform::rotation(0.18)),
        ),
        (
            MorphologyOp::Erode,
            [3, 2],
            true,
            Some(Transform::rotation(0.18)),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let id = 501 + i as u32;
        let ink = if op == MorphologyOp::Dilate {
            bright
        } else {
            zero
        };
        let changed_ink = if op == MorphologyOp::Dilate {
            Color::rgba(250, 220, 90, 255)
        } else {
            dim
        };
        let initial = [(0.25, 4., 1., ink), (180., 100., 7., ink)];
        let changed = [(1., 4.5, 1., changed_ink), (182., 101., 7., changed_ink)];
        let removal = [(182., 101., 7., changed_ink)];
        let _ = frame(
            &mut gpu,
            &morphology_scene(id, 1, area, r, op, backdrop, projection, &initial, bg),
            scale,
        );
        for (j, marks) in [&changed[..], &removal[..]].into_iter().enumerate() {
            let before = gpu.counters();
            let actual = frame(
                &mut gpu,
                &morphology_scene(
                    id,
                    j as u64 + 2,
                    area,
                    r,
                    op,
                    backdrop,
                    projection,
                    marks,
                    bg,
                ),
                scale,
            );
            let after = gpu.counters();
            fresh.trim_idle();
            let old = fresh.counters();
            let expected = frame(
                &mut fresh,
                &morphology_scene(
                    id + 20 + j as u32,
                    j as u64 + 2,
                    area,
                    r,
                    op,
                    backdrop,
                    projection,
                    marks,
                    bg,
                ),
                scale,
            );
            let new = fresh.counters();
            identical(&actual, &expected);
            eprintln!(
                "morphology clipped op={op:?} r={r:?} backdrop={backdrop} projected={} case={j} work={:?}/ {:?} patch={}",
                projection.is_some(),
                morph_work(before, after),
                morph_work(old, new),
                after.partial_effect_updates - before.partial_effect_updates
            );
            if projection.is_some() {
                assert_eq!(after.partial_effect_updates, before.partial_effect_updates);
            } else {
                assert_eq!(
                    after.partial_effect_updates - before.partial_effect_updates,
                    1
                );
                let work = morph_work(before, after);
                let cold = morph_work(old, new);
                assert!(work.into_iter().sum::<u64>() < cold.into_iter().sum::<u64>());
            }
        }
    }
    // Full-source edits should not force a retained load; surface resizing
    // invalidates history. Independent cold render must match both.
    let full = rect(0., 0., 385., 257.);
    let r = [3, 2];
    for backdrop in [false, true] {
        let id = 600 + u32::from(backdrop);
        let _ = frame(
            &mut gpu,
            &morphology_scene(
                id,
                1,
                full,
                r,
                MorphologyOp::Dilate,
                backdrop,
                None,
                &[],
                bg,
            ),
            1.,
        );
        let before = gpu.counters();
        let actual = frame(
            &mut gpu,
            &morphology_scene(
                id,
                2,
                full,
                r,
                MorphologyOp::Dilate,
                backdrop,
                None,
                &[],
                bright,
            ),
            1.,
        );
        let after = gpu.counters();
        fresh.trim_idle();
        identical(
            &actual,
            &frame(
                &mut fresh,
                &morphology_scene(
                    id + 3,
                    2,
                    full,
                    r,
                    MorphologyOp::Dilate,
                    backdrop,
                    None,
                    &[],
                    bright,
                ),
                1.,
            ),
        );
        assert_eq!(after.partial_effect_updates, before.partial_effect_updates);
    }
    let id = 700;
    let _ = frame(
        &mut gpu,
        &morphology_scene(
            id,
            1,
            full,
            r,
            MorphologyOp::Dilate,
            false,
            None,
            &[(10., 10., 3., bright)],
            bg,
        ),
        1.,
    );
    let before = gpu.counters();
    gpu.resize(PhysicalSize::new(301, 201));
    fresh.resize(PhysicalSize::new(301, 201));
    let scene = morphology_scene(
        id,
        2,
        full,
        r,
        MorphologyOp::Dilate,
        false,
        None,
        &[(12., 10., 3., bright)],
        bg,
    );
    let actual = frame(&mut gpu, &scene, 1.);
    fresh.trim_idle();
    identical(&actual, &frame(&mut fresh, &scene, 1.));
    assert_eq!(
        gpu.counters().partial_effect_updates,
        before.partial_effect_updates
    );
    drop(gpu);
    let mut replacement = renderer(301, 201).unwrap();
    identical(&frame(&mut replacement, &scene, 1.), &actual);
    assert_eq!(replacement.counters().partial_effect_updates, 0);
}

#[test]
fn disjoint_shared_backdrop_reader_uses_the_producer_capture() {
    use incular_rendering::BackdropKey;
    let Some(mut gpu) = renderer(512, 320) else {
        return;
    };
    let mut fresh =
        pollster::block_on(WgpuRenderer::new_headless_with_shared(gpu.shared_context())).unwrap();
    fresh.resize(PhysicalSize::new(512, 320));
    let key = BackdropKey::new();
    let make = |id: u32, generation: u64, first: Color, last: Color| {
        let area = rect(0., 0., 512., 320.);
        let mut list = DisplayList::new();
        marked(
            &mut list,
            area,
            &[(90., 28., 8., first), (440., 273., 8., last)],
            Color::rgba(30, 55, 74, 255),
        );
        for (index, clip) in [rect(0., 0., 45., 320.), rect(52., 0., 460., 320.)]
            .into_iter()
            .enumerate()
        {
            if index == 1 {
                // Must not leak into the group's shared producer capture.
                fill(&mut list, clip, Color::rgba(20, 200, 50, 255));
            }
            list.push(PaintCommand::PushClip { rect: clip });
            list.push(PaintCommand::PushBackdropFilter {
                layer: LayerId::canvas_group(id + index as u32),
                effect: Arc::new(GaussianBlur::uniform(3.).into()),
                blend_mode: BlendMode::SrcOver,
                enabled: true,
                stage: None,
                backdrop_key: Some(key),
                generation,
                bounds: clip,
            });
            list.push(PaintCommand::PopEffect);
            list.push(PaintCommand::PopClip);
        }
        list
    };
    let _ = frame(
        &mut gpu,
        &make(1, 1, Color::WHITE, Color::rgba(25, 40, 200, 255)),
        1.,
    );
    let before = gpu.counters();
    let actual = frame(
        &mut gpu,
        &make(1, 2, Color::rgba(240, 20, 40, 255), Color::WHITE),
        1.,
    );
    let after = gpu.counters();
    let expected = frame(
        &mut fresh,
        &make(11, 2, Color::rgba(240, 20, 40, 255), Color::WHITE),
        1.,
    );
    identical(&actual, &expected);
    assert_eq!(
        after.backdrop_results_reused - before.backdrop_results_reused,
        1
    );
    assert_eq!(
        after.partial_effect_updates - before.partial_effect_updates,
        1
    );
    assert_eq!(after.filter_raster_draws - before.filter_raster_draws, 4);
}

#[test]
#[ignore = "4K GPU work measurement; run explicitly with --ignored"]
fn morphology_one_pixel_4k_cost() {
    let Some(mut gpu) = renderer(128, 128) else {
        return;
    };
    let warm = morphology_scene(
        999,
        1,
        rect(0., 0., 128., 128.),
        [3, 0],
        MorphologyOp::Erode,
        true,
        None,
        &[(20., 20., 1., Color::BLACK)],
        Color::WHITE,
    );
    let _ = frame(&mut gpu, &warm, 1.);
    gpu.resize(PhysicalSize::new(3840, 2160));
    let mut fresh =
        pollster::block_on(WgpuRenderer::new_headless_with_shared(gpu.shared_context())).unwrap();
    fresh.resize(PhysicalSize::new(3840, 2160));
    let area = rect(0., 0., 3840., 2160.);
    let bg = Color::rgba(120, 140, 180, 255);
    let op = MorphologyOp::Erode;
    let initial = [(1., 1., 1., Color::rgba(80, 90, 100, 255))];
    let changed = [(1., 1., 1., Color::TRANSPARENT)];
    let original = frame(
        &mut gpu,
        &morphology_scene(801, 1, area, [3, 0], op, true, None, &initial, bg),
        1.,
    );
    let before = gpu.counters();
    let actual = frame(
        &mut gpu,
        &morphology_scene(801, 2, area, [3, 0], op, true, None, &changed, bg),
        1.,
    );
    let after = gpu.counters();
    let old = fresh.counters();
    let expected = frame(
        &mut fresh,
        &morphology_scene(802, 2, area, [3, 0], op, true, None, &changed, bg),
        1.,
    );
    let new = fresh.counters();
    assert!(original.rgba8 != actual.rgba8);
    identical(&actual, &expected);
    let work = morph_work(before, after);
    let cold = morph_work(old, new);
    eprintln!(
        "4K one-pixel backdrop morphology H/V={work:?}/{cold:?} patch={}",
        after.partial_effect_updates - before.partial_effect_updates
    );
    assert_eq!(
        after.partial_effect_updates - before.partial_effect_updates,
        1
    );
    assert!(work[0] > 0 && work[0] * 100 < cold[0]);
    assert_eq!(work[1], cold[1]);
}

#[test]
fn morphology_transparent_gaps_and_composed_backdrop_fallback() {
    use incular_rendering::ColorFilter;
    let Some(mut gpu) = renderer(321, 257) else {
        return;
    };
    let mut fresh =
        pollster::block_on(WgpuRenderer::new_headless_with_shared(gpu.shared_context())).unwrap();
    fresh.resize(PhysicalSize::new(321, 257));
    let area = rect(0., 0., 321., 257.);
    // Stable extreme anchors keep the source crop fixed, but the gaps
    // between these translucent rectangles really are transparent.
    let fixed = Color::rgba(140, 90, 60, 160);
    let initial = [
        (4., 4., 16., fixed),
        (301., 237., 16., fixed),
        (150., 120., 20., Color::rgba(60, 170, 120, 150)),
    ];
    let changed = [
        initial[0],
        initial[1],
        (152., 121., 20., Color::rgba(220, 150, 90, 190)),
    ];
    for (i, op) in [MorphologyOp::Dilate, MorphologyOp::Erode]
        .into_iter()
        .enumerate()
    {
        for backdrop in [false, true] {
            let id = 901 + i as u32 * 2 + u32::from(backdrop);
            let _ = frame(
                &mut gpu,
                &morphology_scene(
                    id,
                    1,
                    area,
                    [3, 2],
                    op,
                    backdrop,
                    None,
                    &initial,
                    Color::TRANSPARENT,
                ),
                1.,
            );
            let before = gpu.counters();
            let actual = frame(
                &mut gpu,
                &morphology_scene(
                    id,
                    2,
                    area,
                    [3, 2],
                    op,
                    backdrop,
                    None,
                    &changed,
                    Color::TRANSPARENT,
                ),
                1.,
            );
            let after = gpu.counters();
            fresh.trim_idle();
            identical(
                &actual,
                &frame(
                    &mut fresh,
                    &morphology_scene(
                        id + 10,
                        2,
                        area,
                        [3, 2],
                        op,
                        backdrop,
                        None,
                        &changed,
                        Color::TRANSPARENT,
                    ),
                    1.,
                ),
            );
            assert_eq!(
                after.partial_effect_updates - before.partial_effect_updates,
                1
            );
            let alpha = |x: usize, y: usize| actual.rgba8[(y * actual.width as usize + x) * 4 + 3];
            assert_eq!(
                alpha(85, 90),
                0,
                "a distant transparent gap must remain transparent"
            );
            assert!(alpha(160, 132) > 0);
        }
    }
    // A subsequent pointwise color stage cannot patch a previous
    // morphology intermediate; the multi-stage chain remains full.
    let chain = |id: u32, generation: u64, marks: &[(f32, f32, f32, Color)]| {
        let mut list = DisplayList::new();
        marked(&mut list, area, marks, Color::rgba(40, 90, 130, 255));
        list.push(PaintCommand::PushBackdropFilter {
            layer: LayerId::canvas_group(id),
            effect: Arc::new(BackdropEffect {
                image_filter: Some(Arc::new(ImageFilter::compose(
                    ImageFilter::color(ColorFilter::linear_to_srgb_gamma()),
                    ImageFilter::dilate(3., 2.),
                ))),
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
        list
    };
    let _ = frame(&mut gpu, &chain(930, 1, &initial), 1.);
    let before = gpu.counters();
    let actual = frame(&mut gpu, &chain(930, 2, &changed), 1.);
    let after = gpu.counters();
    fresh.trim_idle();
    identical(&actual, &frame(&mut fresh, &chain(931, 2, &changed), 1.));
    assert_eq!(after.partial_effect_updates, before.partial_effect_updates);
}
