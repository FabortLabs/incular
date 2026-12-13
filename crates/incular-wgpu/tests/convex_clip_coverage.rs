#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{ClipCoverage, DisplayList, FillRule, LayerTree, PaintCommand, Path};
use incular_wgpu::{CapturedFrame, WgpuRenderer};
use std::sync::Arc;

fn polygon(vertices: &[(f32, f32)]) -> Arc<Path> {
    let mut path = Path::builder();
    let mut vertices = vertices.iter().copied();
    let (x, y) = vertices.next().unwrap();
    path.move_to(Offset::new(x, y));
    for (x, y) in vertices {
        path.line_to(Offset::new(x, y));
    }
    path.close();
    Arc::new(path.build())
}

fn capture(
    renderer: &mut WgpuRenderer,
    path: Arc<Path>,
    coverage: ClipCoverage,
    colors: &[Color],
) -> CapturedFrame {
    capture_with_rule(renderer, path, FillRule::NonZero, coverage, colors)
}

fn capture_with_rule(
    renderer: &mut WgpuRenderer,
    path: Arc<Path>,
    rule: FillRule,
    coverage: ClipCoverage,
    colors: &[Color],
) -> CapturedFrame {
    capture_under_scissor(renderer, path, rule, coverage, colors, None)
}

fn capture_under_scissor(
    renderer: &mut WgpuRenderer,
    path: Arc<Path>,
    rule: FillRule,
    coverage: ClipCoverage,
    colors: &[Color],
    hard: Option<Rect>,
) -> CapturedFrame {
    capture_clip_frame(
        renderer,
        path,
        rule,
        coverage,
        colors,
        hard,
        Size::new(18., 18.),
    )
}

fn capture_clip_frame(
    renderer: &mut WgpuRenderer,
    path: Arc<Path>,
    rule: FillRule,
    coverage: ClipCoverage,
    colors: &[Color],
    hard: Option<Rect>,
    size: Size,
) -> CapturedFrame {
    let mut tree = LayerTree::new();
    let area = Rect::from_origin_size(Offset::ZERO, size);
    let root = tree.create_transform(Transform::IDENTITY);
    let clip = tree.create_clip_path_with_coverage(path, rule, coverage);
    let mut list = DisplayList::new();
    for &color in colors {
        list.push(PaintCommand::Rect { rect: area, color });
    }
    let paint = tree.create_picture(list, area);
    tree.set_children(clip, vec![paint]);
    if let Some(hard) = hard {
        let ancestor = tree.create_clip_rect_with_coverage(hard, ClipCoverage::HardEdge);
        tree.set_children(ancestor, vec![clip]);
        tree.set_children(root, vec![ancestor]);
    } else {
        tree.set_children(root, vec![clip]);
    }
    tree.set_root(root);
    renderer
        .capture_layer_image(&tree.record_offset_layer_for_image(root, area, 1.).unwrap())
        .unwrap()
}

fn at(image: &CapturedFrame, x: u32, y: u32) -> [u8; 4] {
    let start = (4 * (y * image.width + x)) as usize;
    image.rgba8[start..start + 4].try_into().unwrap()
}

fn alpha(image: &CapturedFrame, x: u32, y: u32) -> u8 {
    at(image, x, y)[3]
}

fn headless() -> Option<WgpuRenderer> {
    Some(match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for analytic clip coverage: {error}");
            return None;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    })
}

#[test]
fn a_diagonal_convex_path_covers_exactly_half_a_pixel_in_either_winding() {
    let Some(mut renderer) = headless() else {
        return;
    };
    for points in [
        [(0., 0.), (16., 0.), (0., 16.)],
        [(0., 0.), (0., 16.), (16., 0.)],
    ] {
        let path = polygon(&points);
        let aa = capture(
            &mut renderer,
            path.clone(),
            ClipCoverage::AntiAlias,
            &[Color::WHITE],
        );
        let hard = capture(&mut renderer, path, ClipCoverage::HardEdge, &[Color::WHITE]);
        assert_eq!(alpha(&aa, 6, 8), 255);
        assert!(matches!(alpha(&aa, 7, 8), 127 | 128));
        assert_eq!(alpha(&aa, 8, 8), 0);
        assert!(matches!(alpha(&hard, 7, 8), 0 | 255));
    }

    let twice = polygon(&[
        (0., 0.),
        (16., 0.),
        (0., 16.),
        (0., 0.),
        (16., 0.),
        (0., 16.),
    ]);
    let aa = capture(
        &mut renderer,
        twice.clone(),
        ClipCoverage::AntiAlias,
        &[Color::WHITE],
    );
    let stencil = capture(
        &mut renderer,
        twice,
        ClipCoverage::HardEdge,
        &[Color::WHITE],
    );
    assert_eq!(
        aa.rgba8, stencil.rgba8,
        "a repeated circuit is not an analytic contour"
    );
}

#[test]
fn a_simple_concave_polygon_keeps_fractional_coverage_and_its_notch() {
    let Some(mut renderer) = headless() else {
        return;
    };
    let mut points = [(2., 2.), (14., 2.), (14., 14.), (8., 8.), (2., 14.)];
    let colors = [Color::rgba(255, 0, 0, 255), Color::WHITE];
    for _ in 0..2 {
        let path = polygon(&points);
        for coverage in [
            ClipCoverage::HardEdge,
            ClipCoverage::AntiAlias,
            ClipCoverage::AntiAliasWithSaveLayer,
        ] {
            let image = capture(&mut renderer, path.clone(), coverage, &colors);
            assert_eq!(at(&image, 7, 7), [255; 4]);
            assert_eq!(at(&image, 8, 12), [0; 4]);
            assert_eq!(at(&image, 1, 2), [0; 4]);
            let edge = at(&image, 5, 10);
            match coverage {
                ClipCoverage::HardEdge => {
                    assert!(matches!(edge, [0, 0, 0, 0] | [255, 255, 255, 255]))
                }
                ClipCoverage::AntiAlias => assert_eq!(edge, [255, 175, 175, 202]),
                ClipCoverage::AntiAliasWithSaveLayer => assert_eq!(edge, [255, 255, 255, 139]),
            }
        }
        points.reverse();
    }
}

#[test]
fn a_crossing_contour_retains_the_winding_stencil() {
    let Some(mut renderer) = headless() else {
        return;
    };
    let path = polygon(&[(2., 2.), (14., 14.), (2., 14.), (14., 2.)]);
    let hard = capture(
        &mut renderer,
        path.clone(),
        ClipCoverage::HardEdge,
        &[Color::WHITE],
    );
    let aa = capture(
        &mut renderer,
        path,
        ClipCoverage::AntiAlias,
        &[Color::WHITE],
    );
    assert_eq!(aa.rgba8, hard.rgba8);
    assert!(
        hard.rgba8
            .as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| pixel[3] == 255)
    );
}

#[test]
fn save_layer_applies_a_convex_path_mask_once_to_the_composed_subtree() {
    let Some(mut renderer) = headless() else {
        return;
    };
    let triangle = polygon(&[(0., 0.), (16., 0.), (0., 16.)]);
    let colors = [Color::rgba(255, 0, 0, 255), Color::WHITE];
    let repeated = capture(
        &mut renderer,
        triangle.clone(),
        ClipCoverage::AntiAlias,
        &colors,
    );
    let isolated = capture(
        &mut renderer,
        triangle,
        ClipCoverage::AntiAliasWithSaveLayer,
        &colors,
    );

    // Two ordinary glancing draws let the red backing show through;
    // isolation composites the white over red before applying half coverage.
    let [red, green, blue, alpha] = at(&repeated, 7, 8);
    assert!(red > green && green == blue && (190..=192).contains(&alpha));
    let [red, green, blue, alpha] = at(&isolated, 7, 8);
    assert!(red == green && green == blue && (127..=128).contains(&alpha));
    assert_eq!(at(&isolated, 6, 8), [255; 4]);
    assert_eq!(at(&isolated, 8, 8), [0; 4]);
}

#[test]
fn an_open_path_hit_test_matches_its_fill_without_closing_its_stroke() {
    let Some(mut renderer) = headless() else {
        return;
    };
    let mut path = Path::builder();
    path.move_to(Offset::new(2., 2.))
        .line_to(Offset::new(15., 2.))
        .line_to(Offset::new(15., 15.));
    let open = Arc::new(path.build());
    let closed = polygon(&[(2., 2.), (15., 2.), (15., 15.)]);
    let fill = |renderer: &mut WgpuRenderer, path: Arc<Path>| {
        capture(renderer, path, ClipCoverage::AntiAlias, &[Color::WHITE])
    };
    let open_fill = fill(&mut renderer, open.clone());
    let closed_fill = fill(&mut renderer, closed.clone());
    assert_eq!(open_fill.rgba8, closed_fill.rgba8);
    for (x, y, inside) in [(11, 5, true), (5, 11, false), (16, 5, false)] {
        assert_eq!(alpha(&open_fill, x, y), if inside { 255 } else { 0 });
        assert_eq!(
            open.contains_filled(Offset::new(x as f32 + 0.5, y as f32 + 0.5)),
            inside
        );
    }
    let stroke = |renderer: &mut WgpuRenderer, path: Arc<Path>| {
        let mut tree = LayerTree::new();
        let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(18., 18.));
        let mut list = DisplayList::new();
        list.push(PaintCommand::StrokePath {
            path,
            brush: incular_rendering::Brush::Solid(Color::WHITE),
            stroke: incular_rendering::Stroke {
                width: 2.,
                ..Default::default()
            },
        });
        let picture = tree.create_picture(list, bounds);
        let root = tree.create_transform(Transform::IDENTITY);
        tree.set_children(root, vec![picture]);
        tree.set_root(root);
        let scene = tree
            .record_offset_layer_for_image(root, bounds, 1.)
            .unwrap();
        renderer.capture_layer_image(&scene).unwrap()
    };
    let open_stroke = stroke(&mut renderer, open);
    let closed_stroke = stroke(&mut renderer, closed);
    assert_eq!(alpha(&open_stroke, 8, 8), 0);
    assert_eq!(alpha(&closed_stroke, 8, 8), 255);
    assert_eq!(alpha(&open_stroke, 10, 2), 255);
}

#[test]
fn a_rotated_concave_compound_clip_matches_square_area_under_both_fill_rules() {
    fn clipped_area(points: &[(f64, f64)], x: u32, y: u32) -> f64 {
        let mut polygon = points.to_vec();
        for (axis, edge, sign) in [
            (0, f64::from(x), 1.),
            (0, f64::from(x + 1), -1.),
            (1, f64::from(y), 1.),
            (1, f64::from(y + 1), -1.),
        ] {
            let Some(mut prev) = polygon.last().copied() else {
                return 0.;
            };
            let dist = |p: (f64, f64)| ((if axis == 0 { p.0 } else { p.1 }) - edge) * sign;
            for next in std::mem::take(&mut polygon) {
                let (a, b) = (dist(prev), dist(next));
                if (a < 0.) != (b < 0.) {
                    let t = a / (a - b);
                    polygon.push((
                        prev.0 + t * (next.0 - prev.0),
                        prev.1 + t * (next.1 - prev.1),
                    ));
                }
                if b >= 0. {
                    polygon.push(next);
                }
                prev = next;
            }
        }
        polygon
            .iter()
            .copied()
            .zip(polygon.iter().copied().cycle().skip(1))
            .map(|(a, b)| a.0 * b.1 - a.1 * b.0)
            .sum::<f64>()
            .abs()
            * 0.5
    }
    let Some(mut renderer) = headless() else {
        return;
    };
    let (sin, cos) = 0.37_f64.sin_cos();
    let place = |x: f64, y: f64| {
        // Round once to the same coordinates as the public path builder.
        (
            (8.125 + x * cos - y * sin) as f32,
            (8.375 + x * sin + y * cos) as f32,
        )
    };
    let points = [(-6., -6.), (6., -6.), (6., 6.), (0., 0.), (-6., 6.)].map(|(x, y)| place(x, y));
    let world = points.map(|(x, y)| (f64::from(x), f64::from(y)));
    let outer = [world[0], world[1], world[2], world[4]];
    let notch = [world[2], world[3], world[4]];
    // Keep the geometric comparison independent of fixed raster
    // rounding: the extra disjoint triangle touches the padded target guard,
    // so the compound clip uses the geometric fallback.
    let extra = [(0.125_f32, 0.125_f32), (1.75, 0.125), (0.125, 1.75)];
    let extra_area = extra.map(|(x, y)| (f64::from(x), f64::from(y)));
    let mut builder = Path::builder();
    for part in [&points[..], &extra[..]] {
        builder.move_to(Offset::new(part[0].0, part[0].1));
        for &(x, y) in &part[1..] {
            builder.line_to(Offset::new(x, y));
        }
        builder.close();
    }
    let path = Arc::new(builder.build());
    for rule in [FillRule::NonZero, FillRule::EvenOdd] {
        let image = capture_with_rule(
            &mut renderer,
            path.clone(),
            rule,
            ClipCoverage::AntiAlias,
            &[Color::WHITE],
        );
        let mut partial = 0;
        for y in 0..18 {
            for x in 0..18 {
                let area = clipped_area(&outer, x, y) - clipped_area(&notch, x, y)
                    + clipped_area(&extra_area, x, y);
                let expected = (area * 255.).round() as u8;
                assert_eq!(alpha(&image, x, y), expected, "{rule:?} at ({x}, {y})");
                partial += usize::from((1..255).contains(&expected));
            }
        }
        assert!(partial > 20);
    }
}

#[test]
fn fractional_path_holes_respect_fill_rule_orientation_and_contour_order() {
    let Some(mut renderer) = headless() else {
        return;
    };
    let exterior = [(2., 2.), (14., 2.), (14., 14.), (2., 14.)];
    let interior = [(5.25, 5.25), (10.75, 5.25), (10.75, 10.75), (5.25, 10.75)];
    for rule in [FillRule::NonZero, FillRule::EvenOdd] {
        for reverse in [false, true] {
            let mut inside = interior;
            if reverse {
                inside.reverse();
            }
            for first_is_inner in [false, true] {
                let contours = if first_is_inner {
                    [inside, exterior]
                } else {
                    [exterior, inside]
                };
                let mut builder = Path::builder();
                for [first, rest @ ..] in contours {
                    builder.move_to(Offset::new(first.0, first.1));
                    for (x, y) in rest {
                        builder.line_to(Offset::new(x, y));
                    }
                    builder.close();
                }
                let path = Arc::new(builder.build());
                let aa = capture_with_rule(
                    &mut renderer,
                    path.clone(),
                    rule,
                    ClipCoverage::AntiAlias,
                    &[Color::WHITE],
                );
                let saved = capture_with_rule(
                    &mut renderer,
                    path,
                    rule,
                    ClipCoverage::AntiAliasWithSaveLayer,
                    &[Color::WHITE],
                );
                assert_eq!(aa.rgba8, saved.rgba8);
                let hole = reverse || rule == FillRule::EvenOdd;
                assert_eq!(alpha(&aa, 3, 3), 255);
                assert_eq!(alpha(&aa, 15, 15), 0);
                assert_eq!(alpha(&aa, 8, 8), if hole { 0 } else { 255 });
                assert_eq!(alpha(&aa, 5, 8), if hole { 63 } else { 255 });
            }
        }
    }
}

#[test]
fn cropped_overlapping_rotated_contours_still_use_the_existing_fill_rule_stencil() {
    let Some(mut renderer) = headless() else {
        return;
    };
    let mut builder = Path::builder();
    let (sin, cos) = 0.37_f32.sin_cos();
    for (x, y) in [(2.25, 2.25), (6.25, 6.25)] {
        for (i, (px, py)) in [(x, y), (x + 8., y), (x + 8., y + 8.), (x, y + 8.)]
            .into_iter()
            .enumerate()
        {
            let (dx, dy) = (px - 8., py - 8.);
            let point = Offset::new(8. + dx * cos - dy * sin, 8. + dx * sin + dy * cos);
            if i == 0 {
                builder.move_to(point);
            } else {
                builder.line_to(point);
            }
        }
        builder.close();
    }
    let path = Arc::new(builder.build());
    let scissor = Some(Rect::from_origin_size(Offset::ZERO, Size::new(12., 18.)));
    for (rule, middle) in [(FillRule::NonZero, 255), (FillRule::EvenOdd, 0)] {
        let hard = capture_under_scissor(
            &mut renderer,
            path.clone(),
            rule,
            ClipCoverage::HardEdge,
            &[Color::WHITE],
            scissor,
        );
        let aa = capture_under_scissor(
            &mut renderer,
            path.clone(),
            rule,
            ClipCoverage::AntiAlias,
            &[Color::WHITE],
            scissor,
        );
        assert_eq!(aa.rgba8, hard.rgba8);
        assert_eq!(alpha(&aa, 7, 7), middle);
        assert_eq!(alpha(&aa, 4, 4), 255);
    }
}

#[test]
fn disjoint_contours_contribute_only_their_combined_fraction_of_a_pixel() {
    let Some(mut renderer) = headless() else {
        return;
    };
    let mut builder = Path::builder();
    for (x, width) in [(2., 4.25), (6.75, 5.25)] {
        builder.add_rect(Rect::from_origin_size(
            Offset::new(x, 2.),
            Size::new(width, 8.),
        ));
    }
    let path = Arc::new(builder.build());
    for rule in [FillRule::NonZero, FillRule::EvenOdd] {
        let image = capture_with_rule(
            &mut renderer,
            path.clone(),
            rule,
            ClipCoverage::AntiAlias,
            &[Color::WHITE],
        );
        assert_eq!(alpha(&image, 5, 6), 255);
        assert_eq!(alpha(&image, 6, 6), 126);
        assert_eq!(alpha(&image, 7, 6), 255);
        assert_eq!(alpha(&image, 6, 11), 0);
    }
}

#[test]
fn overlapping_device_rectangles_antialias_the_union_or_symmetric_difference() {
    let Some(mut renderer) = headless() else {
        return;
    };
    for reverse in [false, true] {
        let mut builder = Path::builder();
        builder.add_rect(Rect::from_origin_size(
            Offset::new(2.25, 2.25),
            Size::new(8., 8.),
        ));
        let mut inside = [(6.25, 6.25), (14.25, 6.25), (14.25, 14.25), (6.25, 14.25)];
        if reverse {
            inside.reverse();
        }
        let [first, rest @ ..] = inside;
        builder.move_to(Offset::new(first.0, first.1));
        for (x, y) in rest {
            builder.line_to(Offset::new(x, y));
        }
        builder.close();
        let path = Arc::new(builder.build());
        for rule in [FillRule::NonZero, FillRule::EvenOdd] {
            for coverage in [
                ClipCoverage::AntiAlias,
                ClipCoverage::AntiAliasWithSaveLayer,
            ] {
                let image =
                    capture_with_rule(&mut renderer, path.clone(), rule, coverage, &[Color::WHITE]);
                let xor = rule == FillRule::EvenOdd || reverse;
                assert_eq!(alpha(&image, 7, 7), if xor { 0 } else { 255 });
                assert_eq!(alpha(&image, 6, 7), if xor { 63 } else { 255 });
                assert_eq!(alpha(&image, 2, 4), 191);
                assert_eq!(alpha(&image, 15, 15), 0);
            }
        }
    }
}

#[test]
fn device_rectangle_pairs_match_the_pinned_axis_phase_rasters() {
    let Some(mut renderer) = headless() else {
        return;
    };
    let pinned = include_bytes!(
        "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/rect-pair-clip/phases.alpha"
    );
    let rectangles = [
        [2.25, 2.25, 10.25, 10.25, 6.25, 6.25, 14.25, 14.25],
        [
            1.1328125,
            2.183_593_8,
            10.28125,
            11.9375,
            6.3984375,
            6.7421875,
            14.488_281,
            15.667_969,
        ],
        [
            2.0390625, 2.123, 10.855_469, 11.881, 3.0625, 6.125, 14.25, 14.375,
        ],
        [
            5.9453125,
            1.5,
            13.03125,
            10.5,
            2.75,
            2.9375,
            6.332_031_3,
            11.25,
        ],
        [1.125, 2.125, 9.5, 8.5625, 6., 8.375, 14.0625, 15.875],
        [4.125, 4.125, 14.5, 12.75, 4.1875, 3.875, 15.25, 11.875],
        [0.125, 0.125, 9.5, 9.875, 5.625, 3.875, 14.125, 13.125],
        [-1.125, -0.125, 9.309, 10.68, 6.337, 6.229, 19.125, 14.128],
        [2.125, 4.125, 12., 10.0625, 7.75, 10.03125, 13.625, 17.375],
        [2.125, 5.25, 12.37, 5.375, 7.75, 5.3125, 13.625, 17.375],
        [1.1875, 2.125, 15.3, 15.875, 4.35, 5.1875, 10.02, 11.67],
        [4.35, 5.1875, 10.02, 11.67, 1.1875, 2.125, 15.3, 15.875],
        [2.25, 2.25, 6.25, 10.25, 6.75, 3.05, 12.125, 11.875],
        [2.25, 2.25, 6.25, 10.25, 6.25, 3.05, 12.125, 11.875],
        [2.25, 2.25, 8.25, 4.03125, 3.25, 4.09375, 10.375, 12.125],
        [2.25, 2.25, 12.25, 10.25, 2.25, 3.05, 8.125, 9.875],
        [2.001, 2.001, 6.499, 15.875, 6.5, 3.001, 11.051, 10.7],
        [2.25, 4.25, 6.25, 6.25, 6.375, 6.375, 12.125, 11.875],
    ];
    let pixels = 18 * 18;
    assert_eq!(pinned.len(), rectangles.len() * 2 * pixels);
    for (i, coordinates) in rectangles.into_iter().enumerate() {
        let mut builder = Path::builder();
        for sides in coordinates.as_chunks::<4>().0 {
            builder.add_rect(Rect::from_origin_size(
                Offset::new(sides[0], sides[1]),
                Size::new(sides[2] - sides[0], sides[3] - sides[1]),
            ));
        }
        let path = Arc::new(builder.build());
        for (offset, rule) in [FillRule::NonZero, FillRule::EvenOdd]
            .into_iter()
            .enumerate()
        {
            let index = i * 2 + offset;
            let expected = &pinned[index * pixels..(index + 1) * pixels];
            for coverage in [
                ClipCoverage::AntiAlias,
                ClipCoverage::AntiAliasWithSaveLayer,
            ] {
                let image =
                    capture_with_rule(&mut renderer, path.clone(), rule, coverage, &[Color::WHITE]);
                for (pixel, (&wanted, actual)) in expected
                    .iter()
                    .zip(image.rgba8.as_chunks::<4>().0.iter())
                    .enumerate()
                {
                    assert_eq!(
                        actual[3],
                        wanted,
                        "phase {i} {rule:?} {coverage:?} at ({},{})",
                        pixel % 18,
                        pixel / 18
                    );
                }
            }
        }
    }
}

#[test]
fn simple_concave_clip_rows_match_pinned_flutter() {
    let Some(mut renderer) = headless() else {
        return;
    };
    let pinned = include_bytes!(
        "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/concave-clip/phases.alpha"
    );
    let points: [&[(f32, f32)]; 5] = [
        &[(2., 2.), (14., 2.), (14., 14.), (8., 8.), (2., 14.)],
        &[(2., 2.), (14., 2.), (14., 14.), (9., 8.), (2., 14.)],
        &[
            (2.125, 2.25),
            (14.375, 2.75),
            (13.5, 14.25),
            (7.625, 8.125),
            (1.625, 13.875),
        ],
        &[
            (2., 2.),
            (14., 2.),
            (14., 6.),
            (6., 6.),
            (6., 14.),
            (2., 14.),
        ],
        &[
            (6.082_298_3, 2.021_497_5),
            (15.778_502, 5.782_298),
            (12.017_702, 15.478_502),
            (9.05, 8.75),
            (2.321_497_4, 11.717_702),
        ],
    ];
    for (case, points) in points.into_iter().enumerate() {
        let shape = polygon(points);
        for coverage in [
            ClipCoverage::AntiAlias,
            ClipCoverage::AntiAliasWithSaveLayer,
        ] {
            let frame = capture(&mut renderer, shape.clone(), coverage, &[Color::WHITE]);
            for (i, rgba) in frame.rgba8.as_chunks::<4>().0.iter().enumerate() {
                assert_eq!(
                    rgba[3],
                    pinned[case * 324 + i],
                    "case {case} {coverage:?} at ({}, {})",
                    i % 18,
                    i / 18
                );
            }
        }
    }
}

#[test]
fn a_scissor_that_trims_concave_endpoints_keeps_the_geometric_fallback() {
    let Some(mut renderer) = headless() else {
        return;
    };
    let shape = polygon(&[(2., 2.), (14., 2.), (14., 14.), (8., 8.), (2., 14.)]);
    for coverage in [
        ClipCoverage::AntiAlias,
        ClipCoverage::AntiAliasWithSaveLayer,
    ] {
        for (width, expected_alpha) in [(16., 139), (10., 128)] {
            let clip = Rect::from_origin_size(Offset::ZERO, Size::new(width, 18.));
            let result = capture_under_scissor(
                &mut renderer,
                shape.clone(),
                FillRule::NonZero,
                coverage,
                &[Color::WHITE],
                Some(clip),
            );
            assert_eq!(alpha(&result, 5, 10), expected_alpha);
            assert_eq!(alpha(&result, width as u32, 9), 0);
        }
    }
}

#[test]
fn compound_polygon_rows_match_pinned_flutter_with_both_fill_rules() {
    let pinned = include_bytes!(
        "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/compound-clip/phases.alpha"
    );
    let cases: [(Contour, Contour); 3] = [
        (
            &[(2.25, 2.1), (14.1, 1.75), (15.2, 14.2), (2.8, 14.75)],
            &[(6.35, 5.4), (11.3, 6.05), (8.85, 11.1)],
        ),
        (
            &[(2.125, 2.25), (6.375, 2.875), (6.125, 9.25), (1.75, 8.625)],
            &[(9.375, 6.25), (15.125, 7.125), (11.875, 14.375)],
        ),
        (
            &[(4.85, 2.1), (14.25, 3.5), (12.35, 14.2), (2.8, 13.75)],
            &[(6.5, 5.25), (11.625, 6.5), (10.5, 10.75), (6., 10.)],
        ),
    ];
    check_compound_phase_masks(cases, pinned);
}

#[test]
fn overlapping_polygon_rows_match_pinned_flutter_with_both_fill_rules() {
    let pinned = include_bytes!(
        "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/compound-clip/overlap.alpha"
    );
    let cases: [(Contour, Contour); 4] = [
        (
            &[(2.25, 2.1), (14.1, 3.75), (13.2, 14.2), (2.8, 13.75)],
            &[(8.35, 1.4), (15.3, 9.05), (5.85, 10.1)],
        ),
        (
            &[
                (2.125, 2.25),
                (11.375, 3.875),
                (9.125, 12.25),
                (1.75, 8.625),
            ],
            &[
                (6.375, 6.25),
                (15.125, 7.125),
                (14.125, 14.375),
                (5.375, 13.25),
            ],
        ),
        (
            &[(2., 2.), (14., 2.), (14., 14.), (9., 8.), (2., 14.)],
            &[(8., 7.25), (13., 10.125), (8.625, 15.25)],
        ),
        (
            &[
                (1.109375, 5.890625),
                (6.96875, 1.484375),
                (10.734375, 8.546875),
                (8.515625, 7.953125),
                (6.25, 12.609375),
            ],
            &[(6.78125, 8.421875), (14.203125, 6.), (14., 13.)],
        ),
    ];
    check_compound_phase_masks(cases, pinned);
}

type Contour = &'static [(f32, f32)];

fn check_compound_phase_masks<const N: usize>(cases: [(Contour, Contour); N], pinned: &[u8]) {
    assert_eq!(pinned.len(), N * 4 * 324);
    let Some(mut renderer) = headless() else {
        return;
    };
    for (case, (first, second)) in cases.into_iter().enumerate() {
        for (mode, rule) in [FillRule::NonZero, FillRule::EvenOdd]
            .into_iter()
            .enumerate()
        {
            for (winding, reverse) in [false, true].into_iter().enumerate() {
                let mut other = second.to_vec();
                if reverse {
                    other.reverse();
                }
                let mut builder = Path::builder();
                for contour in [first, &other] {
                    let [(x, y), rest @ ..] = contour else {
                        unreachable!()
                    };
                    builder.move_to(Offset::new(*x, *y));
                    for &(x, y) in rest {
                        builder.line_to(Offset::new(x, y));
                    }
                    builder.close();
                }
                let shape = Arc::new(builder.build());
                let start = (case * 4 + mode * 2 + winding) * 324;
                for coverage in [
                    ClipCoverage::AntiAlias,
                    ClipCoverage::AntiAliasWithSaveLayer,
                ] {
                    let frame = capture_with_rule(
                        &mut renderer,
                        shape.clone(),
                        rule,
                        coverage,
                        &[Color::WHITE],
                    );
                    for (i, rgba) in frame.rgba8.as_chunks::<4>().0.iter().enumerate() {
                        assert_eq!(
                            rgba[3],
                            pinned[start + i],
                            "case {case} {rule:?} reversed={reverse} {coverage:?} at ({}, {})",
                            i % 18,
                            i / 18
                        );
                    }
                }
            }
        }
    }
}

fn compound_path(parts: &[&[(f32, f32)]]) -> Arc<Path> {
    let mut builder = Path::builder();
    for part in parts {
        let [(x, y), tail @ ..] = part else {
            unreachable!("a polygon is nonempty")
        };
        builder.move_to(Offset::new(*x, *y));
        for &(x, y) in tail {
            builder.line_to(Offset::new(x, y));
        }
        builder.close();
    }
    Arc::new(builder.build())
}

#[test]
fn two_contours_that_touch_only_after_snapping_keep_geometric_coverage() {
    let Some(mut renderer) = headless() else {
        return;
    };
    let upper_y = 5.01_f32;
    let lower_y = 5.09_f32;
    let path = compound_path(&[
        &[(2., upper_y), (6., 2.), (10., upper_y)],
        &[(6., lower_y), (9., 9.), (3., 9.)],
    ]);
    // In each center pixel of row five, coverage is the upper rectangle
    // strip plus one half of the lower triangle's tip. Quarter-row
    // snapping would join the shapes on y=5 and change that coverage.
    let lower_y = f64::from(lower_y);
    let area = f64::from(upper_y) - 5. + 3. * (6. - lower_y).powi(2) / (2. * (9. - lower_y));
    let wanted = (area * 255.).round() as u8;
    for coverage in [
        ClipCoverage::AntiAlias,
        ClipCoverage::AntiAliasWithSaveLayer,
    ] {
        let frame = capture(&mut renderer, path.clone(), coverage, &[Color::WHITE]);
        assert_eq!(alpha(&frame, 5, 5), wanted);
        assert_eq!(alpha(&frame, 6, 5), wanted);
    }
}

#[test]
fn crossing_polygon_scan_work_stays_bounded_at_64_device_rows() {
    let Some(mut renderer) = headless() else {
        return;
    };
    for (bottom, uses_scan) in [(64.75, true), (65.25, false)] {
        let path = compound_path(&[
            &[(3., 1.25), (24., 14.25), (8., 64.75)],
            &[(23., 6.25), (26., bottom), (4., 51.25)],
        ]);
        let mut capture = |mode| {
            capture_clip_frame(
                &mut renderer,
                path.clone(),
                FillRule::EvenOdd,
                mode,
                &[Color::WHITE],
                None,
                Size::new(32., 72.),
            )
        };
        let hard = capture(ClipCoverage::HardEdge);
        assert!(hard.rgba8.as_chunks::<4>().0.iter().any(|p| p[3] == 255));
        for coverage in [
            ClipCoverage::AntiAlias,
            ClipCoverage::AntiAliasWithSaveLayer,
        ] {
            let frame = capture(coverage);
            let has_partial = frame
                .rgba8
                .as_chunks::<4>()
                .0
                .iter()
                .any(|p| (1..255).contains(&p[3]));
            assert_eq!(has_partial, uses_scan, "{bottom} {coverage:?}");
            if !uses_scan {
                assert_eq!(frame.rgba8, hard.rgba8);
            }
        }
    }
}
