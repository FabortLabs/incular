//! Cold renderer counters and pixel controls for gradient/path cost work.
#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]
use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{
    Brush, Canvas, DisplayList, FillRule, GradientStop, GradientStops, LayerImageScene, LayerTree,
    LinearGradient, Paint, Path,
};
use incular_wgpu::WgpuRenderer;
use std::{hint::black_box, sync::Arc, time::Instant};

fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_origin_size(Offset::new(x, y), Size::new(w, h))
}

fn scene(list: DisplayList, w: f32, h: f32, scale: f64) -> LayerImageScene {
    let bounds = rect(0., 0., w, h);
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let picture = tree.create_picture(list, bounds);
    tree.set_children(root, vec![picture]);
    tree.set_root(root);
    tree.record_offset_layer_for_image(root, bounds, scale)
        .unwrap()
}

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

fn mask_bytes(gpu: &WgpuRenderer) -> u64 {
    gpu.memory_usage()
        .iter()
        .find(|e| e.name == "Compute tile masks")
        .map_or(0, |e| e.bytes)
}

fn islands(n: usize, spread: f32, height: f32) -> Arc<Path> {
    let mut p = Path::builder();
    for i in 0..n {
        p.add_rect(rect(3. + i as f32 * spread, 5., 2., height));
    }
    Arc::new(p.build())
}

fn hard_scene(
    path: Arc<Path>,
    brush: Color,
    transform: Transform,
    rule: FillRule,
    scale: f64,
) -> LayerImageScene {
    let mut canvas = Canvas::default();
    canvas.draw_rect(
        rect(0., 0., 1024., 256.),
        &Paint::new().color(Color::rgba(20, 80, 150, 92)),
    );
    canvas.save_transform(transform);
    canvas.draw_path(path, &Paint::new().color(brush).anti_alias(false), rule);
    canvas.restore();
    canvas.draw_rect(
        rect(13., 3., 1., 130.),
        &Paint::new().color(Color::rgba(201, 20, 50, 119)),
    );
    scene(canvas.finish(), 1024., 256., scale)
}

#[test]
#[ignore = "explicit sparse tile/mesh measurement"]
fn sparse_hard_fill_cost() {
    for (count, spread, h) in [(16, 12., 4.), (32, 27., 100.), (16, 3., 32.)] {
        let image = hard_scene(
            islands(count, spread, h),
            Color::rgba(80, 20, 180, 255),
            Transform::IDENTITY,
            FillRule::NonZero,
            1.,
        );
        let Some(mut gpu) = renderer() else { return };
        let reference = gpu.capture_layer_image(&image).unwrap().rgba8;
        let mesh = gpu.counters();
        let Some(mut gpu) = renderer() else { return };
        assert!(gpu.set_experimental_tile_raster(true));
        let start = Instant::now();
        let actual = gpu.capture_layer_image(&image).unwrap().rgba8;
        assert_eq!(actual, reference);
        let c = gpu.counters();
        eprintln!(
            "sparse {count} spacing {spread} h{h}: mesh {} vertices {} indices {} occupied bytes; tile-enabled {} dispatches {} groups {} bin bytes {} mask bytes {} meshes {} mesh bytes {} buffer upload bytes {} draw calls, {} us",
            mesh.path_cpu_vertices,
            mesh.path_cpu_indices,
            mesh.path_mesh_bytes,
            c.tile_raster_dispatches,
            c.tile_raster_workgroups,
            c.tile_raster_upload_bytes,
            mask_bytes(&gpu),
            c.path_gpu_uploads,
            c.path_mesh_bytes,
            c.buffer_upload_bytes,
            c.draw_calls,
            start.elapsed().as_micros()
        );
        let mut warm_times = Vec::new();
        for _ in 0..5 {
            let start = Instant::now();
            assert_eq!(actual, gpu.capture_layer_image(&image).unwrap().rgba8);
            warm_times.push(start.elapsed().as_micros());
        }
        warm_times.sort_unstable();
        let warm = gpu.counters();
        eprintln!(
            "warm 5 captures: {} tile hits, {} additional mesh uploads, {} buffer upload bytes, {} draws, p50/max {} / {} us",
            warm.tile_raster_hits - c.tile_raster_hits,
            warm.path_gpu_uploads - c.path_gpu_uploads,
            warm.buffer_upload_bytes - c.buffer_upload_bytes,
            warm.draw_calls - c.draw_calls,
            warm_times[2],
            warm_times[4]
        );
    }
}

fn gradients(
    count: usize,
    distinct: bool,
    exact: bool,
    stops: usize,
    area: f32,
) -> LayerImageScene {
    let mut canvas = Canvas::default();
    let common = GradientStops::even(&[Color::BLACK, Color::WHITE]);
    for i in 0..count {
        let stops = if exact {
            // Duplicate interior offsets select the last color at the tie.
            GradientStops::new(
                (0..stops)
                    .map(|j| GradientStop {
                        offset: (j / 2) as f32 / (stops / 2 - 1).max(1) as f32,
                        color: Color::rgba(
                            (j * 13) as u8,
                            (j * 7) as u8,
                            200,
                            128 + (j % 128) as u8,
                        ),
                    })
                    .collect(),
            )
        } else if distinct {
            GradientStops::even(&[
                Color::rgba(i as u8, 10, 220, 255),
                Color::rgba(220, 200, i as u8, 255),
            ])
        } else {
            common.clone()
        };
        let x = (i % 16) as f32 * area;
        let y = (i / 16) as f32 * area;
        let brush = Brush::from(LinearGradient::new(
            Offset::new(x, y),
            Offset::new(x + area, y),
            stops,
        ));
        canvas.draw_rect(rect(x, y, area, area), &Paint::new().brush(brush));
    }
    scene(
        canvas.finish(),
        if count == 1 { area } else { 16. * area },
        count.div_ceil(16) as f32 * area,
        1.,
    )
}

#[test]
#[ignore = "explicit gradient bind and exact-stop measurement"]
fn gradient_cost() {
    let Some(mut gpu) = renderer() else { return };
    for (count, distinct) in [
        (1, false),
        (16, false),
        (128, false),
        (16, true),
        (128, true),
    ] {
        let old = gpu.counters();
        let bytes = gpu
            .shared_context()
            .diagnostics()
            .shared_gradient_texel_bytes;
        let frame = gradients(count, distinct, false, 2, 16.);
        let start = Instant::now();
        let cold = gpu.capture_layer_image(&frame).unwrap().rgba8;
        let c = gpu.counters();
        assert_eq!(cold, gpu.capture_layer_image(&frame).unwrap().rgba8);
        let warm = gpu.counters();
        eprintln!(
            "ramps {count} distinct {distinct}: draws {} uploads {} retained delta {} B warm uploads {} time {} us",
            c.draw_calls - old.draw_calls,
            c.gradient_resource_uploads - old.gradient_resource_uploads,
            gpu.shared_context()
                .diagnostics()
                .shared_gradient_texel_bytes
                .saturating_sub(bytes),
            warm.gradient_resource_uploads - c.gradient_resource_uploads,
            start.elapsed().as_micros()
        );
    }
    for count in [4, 16, 64] {
        for area in [16., 512.] {
            let old = gpu.counters();
            let bytes = gpu
                .shared_context()
                .diagnostics()
                .shared_gradient_texel_bytes;
            let start = Instant::now();
            let frame = gradients(1, true, true, count, area);
            let image = gpu.capture_layer_image(&frame).unwrap();
            let c = gpu.counters();
            assert_eq!(image.rgba8, gpu.capture_layer_image(&frame).unwrap().rgba8);
            eprintln!(
                "exact {count} stops area {area}: draws {} upload {} retained delta {} B time {} us",
                c.draw_calls - old.draw_calls,
                c.gradient_resource_uploads - old.gradient_resource_uploads,
                gpu.shared_context()
                    .diagnostics()
                    .shared_gradient_texel_bytes
                    .saturating_sub(bytes),
                start.elapsed().as_micros()
            );
        }
    }
}

#[test]
#[ignore = "explicit animated stroke mesh-churn measurement"]
fn stroke_width_cost() {
    for points in [64, 1000] {
        let Some(mut gpu) = renderer() else { return };
        let mut path = Path::builder();
        path.move_to(Offset::new(4., 20.));
        for i in 1..points {
            path.line_to(Offset::new(
                4. + i as f32,
                20. + (i as f32 * 0.025).sin() * 5.,
            ));
        }
        let path = Arc::new(path.build());
        let start = Instant::now();
        for i in 0..120 {
            let mut canvas = Canvas::default();
            canvas.draw_path(
                path.clone(),
                &Paint::new()
                    .stroke()
                    .stroke_width(1. + i as f32 * 0.05)
                    .color(Color::rgba(100, 60, 80, 255)),
                FillRule::NonZero,
            );
            black_box(
                gpu.capture_layer_image(&scene(canvas.finish(), 1024., 60., 1.))
                    .unwrap(),
            );
        }
        let c = gpu.counters();
        eprintln!(
            "stroke {points}: {} uploads {} vertices {} indices {} live mesh bytes {} us",
            c.path_gpu_uploads,
            c.path_cpu_vertices,
            c.path_cpu_indices,
            c.path_mesh_bytes,
            start.elapsed().as_micros()
        );
    }
}

#[test]
#[ignore = "explicit repeated metric vs retained handle measurement"]
fn retained_metric_cost() {
    let mut b = Path::builder();
    b.move_to(Offset::ZERO);
    for i in 0..64 {
        let x = i as f32 * 5.;
        b.cubic_to(
            Offset::new(x + 1., 20.),
            Offset::new(x + 4., -20.),
            Offset::new(x + 5., 0.),
        );
    }
    let path = b.build();
    let retained = path.compute_metrics(false).next().unwrap();
    let start = Instant::now();
    let expected = (0..120)
        .map(|i| black_box(retained.tangent_for_offset(retained.length() * i as f32 / 120.)))
        .collect::<Vec<_>>();
    let reused = start.elapsed();
    let start = Instant::now();
    let actual = (0..120)
        .map(|i| {
            let m = black_box(path.compute_metrics(false).next().unwrap());
            m.tangent_for_offset(m.length() * i as f32 / 120.)
        })
        .collect::<Vec<_>>();
    assert_eq!(expected, actual);
    eprintln!(
        "metrics repeated 120 preparations {} us; retained 1 preparation / 120 queries {} us",
        start.elapsed().as_micros(),
        reused.as_micros()
    );
}

fn compound_spans() -> Arc<Path> {
    let mut p = Path::builder();
    for i in 0..18 {
        p.add_rect(rect(2. + i as f32 * 20., 8., 4., 12.));
    }
    // Winding, shared edges, reverse hole, overlap, open implicit closure.
    p.add_rect(rect(82., 18., 4., 4.));
    p.add_rect(rect(102., 10., 4., 8.));
    p.move_to(Offset::new(142., 10.))
        .line_to(Offset::new(142., 14.))
        .line_to(Offset::new(144., 14.))
        .line_to(Offset::new(144., 10.))
        .close();
    p.move_to(Offset::new(182., 8.))
        .line_to(Offset::new(186., 8.))
        .line_to(Offset::new(186., 16.))
        .line_to(Offset::new(182., 16.));
    Arc::new(p.build())
}

fn span_scene(
    path: Arc<Path>,
    transform: Transform,
    rule: FillRule,
    scale: f64,
    alpha: u8,
    aa: bool,
    clipped: bool,
) -> LayerImageScene {
    let mut canvas = Canvas::default();
    canvas.draw_rect(
        rect(0., 0., 420., 420.),
        &Paint::new().color(Color::rgba(100, 130, 20, 109)),
    );
    canvas.save();
    if clipped {
        canvas.clip_rect(
            rect(4., 10., 352., 350.),
            incular_rendering::ClipOp::Intersect,
            false,
        );
    }
    canvas.save_transform(transform);
    canvas.draw_path(
        path,
        &Paint::new()
            .color(Color::rgba(22, 80, 200, alpha))
            .anti_alias(aa),
        rule,
    );
    canvas.restore();
    canvas.restore();
    // Foreground overlap must remain in painter order.
    canvas.draw_rect(
        rect(103., 11., 30., 15.),
        &Paint::new().color(Color::rgba(200, 50, 100, 144)),
    );
    scene(canvas.finish(), 420., 420., scale)
}

#[test]
fn sparse_spans_are_pixel_exact_and_skip_masks_and_meshes() {
    let Some(mut gpu) = renderer() else { return };
    if !gpu.set_experimental_tile_raster(true) {
        assert!(
            std::env::var_os("INCULAR_REQUIRE_TILE_RASTER").is_none(),
            "compute required"
        );
        return;
    }
    let path = compound_spans();
    for (transform, scale, clipped) in [
        (Transform::IDENTITY, 1., true),
        (Transform::translation(Offset::new(4., 10.)), 1.5, true),
        (
            Transform::from_coefficients([-1., 0., 0., 1., 360., 10.]),
            1.,
            false,
        ),
        (
            Transform::from_coefficients([0., 1., -1., 0., 380., 2.]),
            2.,
            false,
        ),
    ] {
        for rule in [FillRule::NonZero, FillRule::EvenOdd] {
            let frame = span_scene(path.clone(), transform, rule, scale, 255, false, clipped);
            gpu.set_experimental_tile_raster(false);
            let expected = gpu.capture_layer_image(&frame).unwrap().rgba8;
            // Fresh renderer: no previously cached mesh/compute can hide the
            // actual selected path or make its upload count inconclusive.
            let Some(mut span_gpu) = renderer() else {
                return;
            };
            assert!(span_gpu.set_experimental_tile_raster(true));
            let actual = span_gpu.capture_layer_image(&frame).unwrap().rgba8;
            assert_eq!(actual, expected, "{transform:?}, {rule:?}, scale {scale}");
            let c = span_gpu.counters();
            assert_eq!(c.tile_raster_dispatches, 0);
            assert_eq!(c.path_gpu_uploads, 0);
            assert_eq!(c.path_tessellation_requests, 0);
            assert_eq!(c.draw_breakdown.paths, 0);
            assert_eq!(c.draw_breakdown.layers, 0);
            assert_eq!(mask_bytes(&span_gpu), 0);
            assert_eq!(actual, span_gpu.capture_layer_image(&frame).unwrap().rgba8);
            span_gpu.trim_idle();
            assert_eq!(actual, span_gpu.capture_layer_image(&frame).unwrap().rgba8);
        }
    }
}

#[test]
fn span_ineligible_paths_preserve_mesh_and_dense_tile_fallback() {
    let Some(mut gpu) = renderer() else { return };
    if !gpu.set_experimental_tile_raster(true) {
        assert!(
            std::env::var_os("INCULAR_REQUIRE_TILE_RASTER").is_none(),
            "compute required"
        );
        return;
    }
    let path = compound_spans();
    for (transform, alpha, aa) in [
        (Transform::IDENTITY, 128, false),
        (Transform::IDENTITY, 255, true),
        (Transform::translation(Offset::new(0.25, 0.)), 255, false),
        (Transform::rotation(0.1), 255, false),
    ] {
        let frame = span_scene(
            path.clone(),
            transform,
            FillRule::NonZero,
            1.,
            alpha,
            aa,
            false,
        );
        gpu.set_experimental_tile_raster(false);
        let expected = gpu.capture_layer_image(&frame).unwrap().rgba8;
        gpu.set_experimental_tile_raster(true);
        let before = gpu.counters();
        assert_eq!(expected, gpu.capture_layer_image(&frame).unwrap().rgba8);
        let after = gpu.counters();
        assert_eq!(after.tile_raster_dispatches, before.tile_raster_dispatches);
        assert!(after.path_tessellation_requests > before.path_tessellation_requests);
    }
    let dense = hard_scene(
        islands(16, 3., 32.),
        Color::WHITE,
        Transform::IDENTITY,
        FillRule::NonZero,
        1.,
    );
    let before = gpu.counters();
    let actual = gpu.capture_layer_image(&dense).unwrap().rgba8;
    assert_eq!(
        gpu.counters().tile_raster_dispatches,
        before.tile_raster_dispatches + 1
    );
    gpu.set_experimental_tile_raster(false);
    assert_eq!(actual, gpu.capture_layer_image(&dense).unwrap().rgba8);
}

fn detail_group(p: &mut incular_rendering::PathBuilder, x: f32, y: f32) {
    p.move_to(Offset::new(x, y))
        .cubic_to(
            Offset::new(x + 16., y - 2.),
            Offset::new(x + 24., y + 19.),
            Offset::new(x + 12., y + 24.),
        )
        .quadratic_to(Offset::new(x - 4., y + 20.), Offset::new(x, y))
        .close();
    p.move_to(Offset::new(x + 4., y + 6.))
        .line_to(Offset::new(x + 13., y + 17.))
        .line_to(Offset::new(x + 3., y + 17.))
        .line_to(Offset::new(x + 13., y + 6.))
        .close();
}

#[test]
fn indexed_curved_compound_aa_matches_independently_tessellated_groups() {
    let Some(mut gpu) = renderer() else { return };
    let paint = Paint::new().color(Color::rgba(40, 90, 200, 153));
    let mut compound = Path::builder();
    let mut groups = Vec::new();
    for i in 0..24 {
        let x = 8. + (i % 8) as f32 * 29.;
        let y = 8. + (i / 8) as f32 * 34.;
        detail_group(&mut compound, x, y);
        let mut p = Path::builder();
        detail_group(&mut p, x, y);
        groups.push(Arc::new(p.build()));
    }
    let compound = Arc::new(compound.build());
    for (transform, scale) in [
        (Transform::IDENTITY, 1.),
        (
            Transform::from_coefficients([-0.95, 0.02, 0.06, 1., 241., 2.]),
            1.5,
        ),
    ] {
        for rule in [FillRule::NonZero, FillRule::EvenOdd] {
            let run = |gpu: &mut WgpuRenderer, separate| {
                let mut canvas = Canvas::default();
                canvas.draw_rect(
                    rect(0., 0., 260., 120.),
                    &Paint::new().color(Color::rgba(110, 70, 20, 97)),
                );
                canvas.save_transform(transform);
                if separate {
                    for p in &groups {
                        canvas.draw_path(p.clone(), &paint, rule);
                    }
                } else {
                    canvas.draw_path(compound.clone(), &paint, rule);
                }
                canvas.restore();
                gpu.capture_layer_image(&scene(canvas.finish(), 260., 120., scale))
                    .unwrap()
                    .rgba8
            };
            assert_eq!(
                run(&mut gpu, false),
                run(&mut gpu, true),
                "scale {scale} {rule:?}"
            );
        }
    }
}
