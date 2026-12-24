#![cfg(target_os = "linux")]

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{Canvas, FillRule, LayerTree, PathBuilder};
use incular_wgpu::WgpuRenderer;

#[test]
fn diagonal_polygon_edge_coverage() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(_) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => return,
        Err(error) => panic!("Required WGPU renderer unavailable: {error}"),
    };
    let fractions = [
        0., 0.0625, 0.125, 0.1875, 0.25, 0.375, 0.5, 0.625, 0.75, 0.875, 0.9, 0.9375,
    ];
    let mut canvas = Canvas::default();
    for (i, fraction) in fractions.into_iter().enumerate() {
        let start = 14. * i as f32 + fraction;
        let mut points = [
            Offset::new(4., start + 10.),
            Offset::new(12., start + 2.),
            Offset::new(20., start + 10.),
        ];
        let rule = if i % 2 == 0 {
            FillRule::NonZero
        } else {
            points.reverse();
            FillRule::EvenOdd
        };
        let mut polygon = PathBuilder::default();
        polygon
            .move_to(points[0])
            .line_to(points[1])
            .line_to(points[2])
            .close();
        canvas.fill_path(std::sync::Arc::new(polygon.build()), Color::WHITE, rule);
    }
    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(24., 14. * fractions.len() as f32));
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let picture = tree.create_picture(canvas.finish(), bounds);
    tree.set_root(root);
    tree.set_children(root, vec![picture]);
    let expected = [
        [
            [0, 128, 255, 255, 255, 255, 128, 0],
            [0, 128, 255, 255, 255, 255, 128, 0],
            [0, 72, 247, 255, 255, 247, 72, 0],
            [0, 72, 247, 255, 255, 247, 72, 0],
            [0, 72, 247, 255, 255, 247, 72, 0],
            [0, 32, 223, 255, 255, 223, 32, 0],
            [0, 32, 223, 255, 255, 223, 32, 0],
            [0, 8, 183, 255, 255, 183, 8, 0],
            [0, 8, 183, 255, 255, 183, 8, 0],
            [0, 0, 128, 255, 255, 128, 0, 0],
            [0, 0, 128, 255, 255, 128, 0, 0],
            [0, 0, 128, 255, 255, 128, 0, 0],
        ],
        [
            [0, 128, 255, 255, 255, 255, 128, 0],
            [0, 72, 247, 255, 255, 247, 72, 0],
            [0, 72, 247, 255, 255, 247, 72, 0],
            [0, 32, 223, 255, 255, 223, 32, 0],
            [0, 32, 223, 255, 255, 223, 32, 0],
            [0, 8, 183, 255, 255, 183, 8, 0],
            [0, 0, 128, 255, 255, 128, 0, 0],
            [0, 0, 72, 247, 247, 72, 0, 0],
            [0, 0, 32, 223, 223, 32, 0, 0],
            [0, 0, 8, 183, 183, 8, 0, 0],
            [0, 0, 8, 183, 183, 8, 0, 0],
            [0, 0, 0, 128, 128, 0, 0, 0],
        ],
    ];
    let mut mismatches = Vec::new();
    for ratio in [1_usize, 2] {
        let scene = tree
            .record_offset_layer_for_image(root, bounds, ratio as f64)
            .unwrap();
        let image = renderer.capture_layer_image(&scene).unwrap();
        assert_eq!(image.width as usize, 24 * ratio);
        assert_eq!(image.height as usize, 14 * fractions.len() * ratio);
        for (i, fraction) in fractions.into_iter().enumerate() {
            let l = 8 * ratio;
            let r = 16 * ratio;
            let alpha = [l - 2, l - 1, l, l + 1, r - 2, r - 1, r, r + 1]
                .map(|x| image.rgba8[(((14 * i + 6) * ratio) * 24 * ratio + x) * 4 + 3]);
            if alpha != expected[ratio - 1][i] {
                mismatches.push((ratio, fraction, alpha, expected[ratio - 1][i]));
            }
        }
    }
    assert!(
        mismatches.is_empty(),
        "scale, fraction, observed, pinned: {mismatches:?}"
    );
    let counters = renderer.counters();
    assert_eq!(counters.path_draw_calls, 2, "one batched draw per capture");
    assert_eq!(
        counters.path_triangles, 48,
        "both captures draw twelve quads"
    );
    assert_eq!(counters.path_fill_tessellations, 0);
    assert_eq!(
        counters.path_gpu_uploads, 1,
        "both captures reuse the unit mesh"
    );
}

#[test]
fn convex_path_pipeline_respects_hard_and_soft_clips() {
    use incular_rendering::{ClipCoverage, RRect};

    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(_) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => return,
        Err(error) => panic!("Required WGPU renderer unavailable: {error}"),
    };
    let mut canvas = Canvas::default();
    let mut polygon = PathBuilder::default();
    polygon
        .move_to(Offset::new(4., 10.))
        .line_to(Offset::new(12., 2.))
        .line_to(Offset::new(20., 10.))
        .close();
    let polygon = std::sync::Arc::new(polygon.build());
    for (index, coverage) in [ClipCoverage::HardEdge, ClipCoverage::AntiAlias]
        .into_iter()
        .enumerate()
    {
        canvas.save_transform(Transform::translation(Offset::new(0., 14. * index as f32)));
        canvas.save_clip_rrect_with_coverage(
            RRect::uniform(
                Rect::from_origin_size(Offset::new(10.25, 1.), Size::new(4.5, 11.)),
                0.,
            ),
            coverage,
        );
        canvas.fill_path(polygon.clone(), Color::WHITE, FillRule::NonZero);
        canvas.restore();
        canvas.restore();
    }
    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(24., 28.));
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let picture = tree.create_picture(canvas.finish(), bounds);
    tree.set_root(root);
    tree.set_children(root, vec![picture]);
    let scene = tree
        .record_offset_layer_for_image(root, bounds, 1.)
        .unwrap();
    let image = renderer.capture_layer_image(&scene).unwrap();
    let sample = |y: usize| [9, 10, 11, 13, 14, 15].map(|x| image.rgba8[(y * 24 + x) * 4 + 3]);
    assert_eq!(sample(8), [0, 255, 255, 255, 255, 0]);
    assert_eq!(sample(22), [0, 191, 255, 255, 191, 0]);
}

#[test]
fn concave_and_high_overdraw_paths_keep_the_ordinary_mesh() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(_) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => return,
        Err(error) => panic!("Required WGPU renderer unavailable: {error}"),
    };
    let mut canvas = Canvas::default();
    // A thin quadrilateral is now eligible for a bounded oriented cover.
    // Use a thin triangle to exercise the still-active overdraw fallback.
    for points in [
        &[(2., 2.), (48., 22.), (49., 24.)][..],
        &[(2., 22.), (27., 22.), (4., 30.), (2., 43.)][..],
    ] {
        let mut polygon = PathBuilder::default();
        polygon.move_to(Offset::new(points[0].0, points[0].1));
        for (x, y) in points.iter().copied().skip(1) {
            polygon.line_to(Offset::new(x, y));
        }
        polygon.close();
        canvas.fill_path(
            std::sync::Arc::new(polygon.build()),
            Color::WHITE,
            FillRule::NonZero,
        );
    }
    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(52., 48.));
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let picture = tree.create_picture(canvas.finish(), bounds);
    tree.set_root(root);
    tree.set_children(root, vec![picture]);
    let scene = tree
        .record_offset_layer_for_image(root, bounds, 1.)
        .unwrap();
    let frame = renderer.capture_layer_image(&scene).unwrap();
    assert_eq!((frame.width, frame.height), (52, 48));
    let counters = renderer.counters();
    assert_eq!(counters.path_draw_calls, 2);
    assert_eq!(counters.path_fill_tessellations, 2);
    assert_eq!(counters.path_pipeline_creations, 1);
}

#[test]
fn diagonal_edge_keeps_the_finer_horizontal_scanline_step() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(_) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => return,
        Err(error) => panic!("Required WGPU renderer unavailable: {error}"),
    };
    let phases_x = [
        0., 0.0078125, 0.015625, 0.0234375, 0.03125, 0.046875, 0.0625, 0.09375, 0.125, 0.1875,
        0.25, 0.375, 0.5, 0.625, 0.75, 0.8125, 0.875, 0.9, 0.90625, 0.921875, 0.9375, 0.96875,
        0.984375,
    ];
    let phases_y = [0., 0.125, 0.375, 0.9];
    let mut canvas = Canvas::default();
    for (column, phase_y) in phases_y.into_iter().enumerate() {
        for (i, phase_x) in phases_x.into_iter().enumerate() {
            let y = 14. * i as f32 + phase_y as f32;
            let x = 24. * column as f32 + phase_x as f32;
            let mut polygon = PathBuilder::default();
            polygon
                .move_to(Offset::new(x + 4., y + 10.))
                .line_to(Offset::new(x + 12., y + 2.))
                .line_to(Offset::new(x + 20., y + 10.))
                .close();
            canvas.fill_path(
                std::sync::Arc::new(polygon.build()),
                Color::WHITE,
                FillRule::NonZero,
            );
        }
    }
    let width = 24 * phases_y.len();
    let bounds = Rect::from_origin_size(
        Offset::ZERO,
        Size::new(width as f32, 14. * phases_x.len() as f32),
    );
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let picture = tree.create_picture(canvas.finish(), bounds);
    tree.set_root(root);
    tree.set_children(root, vec![picture]);
    let scene = tree
        .record_offset_layer_for_image(root, bounds, 1.)
        .unwrap();
    let image = renderer.capture_layer_image(&scene).unwrap();
    // The pinned Canvas probe verifies this area model independently for
    // all 92 subpixel translations of the same integer-spaced triangle.
    let xs = [6, 7, 8, 9, 14, 15, 16, 17, 18];
    for (column, phase_y) in phases_y.into_iter().enumerate() {
        let dy = (4_f64 * phase_y).round() / 4.;
        for (i, phase_x) in phases_x.into_iter().enumerate() {
            let dx = (16_f64 * phase_x).round() / 16.;
            let pinned = xs.map(|x| {
                let x = x as f64;
                let t = (x - 7. - dx).min(16. + dx - x) - dy;
                let area = if t < 0. {
                    0.5 * (1. + t.max(-1.)).powi(2)
                } else {
                    1. - 0.5 * (1. - t.min(1.)).powi(2)
                };
                (area * 255.).round() as u8
            });
            let actual = xs.map(|x| image.rgba8[((14 * i + 6) * width + 24 * column + x) * 4 + 3]);
            assert_eq!(actual, pinned, "subpixel phase ({phase_x}, {phase_y})");
        }
    }
}

#[test]
fn compound_diagonal_strokes_keep_their_scan_phase_and_crossing_union() {
    use incular_rendering::Stroke;
    use std::sync::Arc;
    const PINNED: &[u8; 5 * 160 * 144] = include_bytes!(
        "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/flutter_compound_diagonals_160x144.alpha8"
    );
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(_) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => return,
        Err(error) => panic!("Required WGPU renderer unavailable: {error}"),
    };
    let color = Color::from_argb32(0xff455a64);
    let a = (Offset::new(16.25, 16.25), Offset::new(112.25, 88.25));
    for (index, (name, segments)) in [
        (
            "separated",
            [
                (Offset::new(10.5, 12.5), Offset::new(74.5, 60.5)),
                (Offset::new(76.25, 125.25), Offset::new(140.25, 77.25)),
            ],
        ),
        (
            "parallel",
            [a, (Offset::new(16.25, 40.25), Offset::new(112.25, 112.25))],
        ),
        (
            "parallel-reversed",
            [
                (Offset::new(16.5, 88.5), Offset::new(112.5, 16.5)),
                (Offset::new(112.5, 42.5), Offset::new(16.5, 114.5)),
            ],
        ),
        (
            "near-parallel",
            [a, (Offset::new(16.25, 17.25), Offset::new(112.25, 89.25))],
        ),
        (
            "crossing",
            [a, (Offset::new(16.25, 88.25), Offset::new(112.25, 16.25))],
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let mut canvas = Canvas::default();
        let mut path = PathBuilder::default();
        for (a, b) in segments {
            path.move_to(a).line_to(b);
        }
        canvas.stroke_path(
            Arc::new(path.build()),
            color,
            Stroke {
                width: 2.,
                ..Stroke::default()
            },
        );
        let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(160., 144.));
        let mut tree = LayerTree::new();
        let root = tree.create_transform(Transform::IDENTITY);
        let picture = tree.create_picture(canvas.finish(), bounds);
        tree.set_root(root);
        tree.set_children(root, vec![picture]);
        let scene = tree
            .record_offset_layer_for_image(root, bounds, 1.)
            .unwrap();
        let strokes = renderer.counters().path_stroke_tessellations;
        let draws = renderer.counters().path_draw_calls;
        let image = renderer.capture_layer_image(&scene).unwrap();
        assert_eq!((image.width, image.height), (160, 144));
        let mask = &PINNED[index * 160 * 144..(index + 1) * 160 * 144];
        if matches!(name, "separated" | "parallel" | "parallel-reversed") {
            let mismatches = image
                .rgba8
                .as_chunks::<4>()
                .0
                .iter()
                .zip(mask)
                .enumerate()
                .filter_map(|(i, (pixel, &alpha))| {
                    (pixel[3] != alpha).then_some((i % 160, i / 160, pixel[3], alpha))
                })
                .collect::<Vec<_>>();
            assert!(
                mismatches.is_empty(),
                "{name}: {} mismatches, {:?}",
                mismatches.len(),
                &mismatches[..mismatches.len().min(24)]
            );
            assert_eq!(renderer.counters().path_stroke_tessellations, strokes);
            assert_eq!(renderer.counters().path_draw_calls - draws, 1);
        } else {
            // Close parallel strokes and crossings keep the nonzero
            // union mesh rather than overpainting the shared fringe.
            assert_eq!(
                renderer.counters().path_stroke_tessellations - strokes,
                1,
                "{name}"
            );
            let center = 64 + 52 * 160;
            assert_eq!(image.rgba8[4 * center + 3], mask[center], "{name}");
            assert_eq!(image.rgba8[3], 0);
        }
    }
}
