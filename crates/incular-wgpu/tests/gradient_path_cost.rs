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
