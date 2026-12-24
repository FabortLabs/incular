//! Read back a true projected retained source, not an affine surrogate.

#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use std::sync::Arc;

use incular_core::{Color, Matrix4, Offset, Point64, Rect, Size, Transform};
use incular_rendering::{DisplayList, LayerTree, PaintCommand};
use incular_wgpu::{CapturedFrame, WgpuRenderer};

fn pixel(frame: &CapturedFrame, x: u32, y: u32) -> [u8; 4] {
    let offset = (4 * (y * frame.width + x)) as usize;
    frame.rgba8[offset..offset + 4].try_into().unwrap()
}

#[test]
fn homogeneous_composite_samples_perspectively_and_respects_ancestor_clip() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for projective readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let projection = Matrix4::from_columns([
        1., 0., 0., 0., 0., 1., 0., 0.025, 0., 0., 1., 0., 0., 0., 0., 1.,
    ]);
    let rect = |x, y, w, h| Rect::from_origin_size(Offset::new(x, y), Size::new(w, h));
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let clip = tree.create_clip_rect(rect(3., 0., 32., 30.));
    let source = Offset::new(10.25, 8.5);
    let to_local = Matrix4::translation(-f64::from(source.x), -f64::from(source.y), 0.);
    let projection_from_source = projection.multiply(to_local);
    let projected_list = |matrix, generation| {
        let mut list = DisplayList::new();
        list.push(PaintCommand::PushProjectiveTransform {
            layer: root,
            matrix: Arc::new(matrix),
            generation,
            bounds: rect(source.x, source.y, 40., 40.),
            projected_bounds: rect(0., 0., 40., 20.),
            draw_affine_direct: false,
        });
        list.push(PaintCommand::Rect {
            rect: rect(source.x, source.y, 20., 40.),
            color: Color::rgba(255, 0, 0, 255),
        });
        list.push(PaintCommand::Rect {
            rect: rect(source.x + 20., source.y, 20., 40.),
            color: Color::rgba(0, 0, 255, 255),
        });
        list.push(PaintCommand::PopEffect);
        list
    };
    let list = projected_list(projection_from_source, 1);
    let picture = tree.create_picture(list, rect(0., 0., 40., 20.));
    tree.set_children(root, vec![clip]);
    tree.set_children(clip, vec![picture]);
    tree.set_root(root);

    let scene = tree
        .record_offset_layer_for_image(root, rect(0., 0., 48., 32.), 1.)
        .unwrap();
    let image = renderer.capture_layer_image(&scene).unwrap();
    let mut compared = 0;
    for y in 0..32 {
        for x in 0..48 {
            let actual = pixel(&image, x, y);
            if !(3..35).contains(&x) || y >= 30 {
                assert_eq!(actual, [0; 4], "ancestor clip at ({x}, {y})");
                continue;
            }
            let local = projection
                .unproject_xy_plane(Point64::new(f64::from(x) + 0.5, f64::from(y) + 0.5))
                .unwrap();
            // Sampling and edge coverage can blend adjacent colors within
            // two source pixels of a boundary. Compare the exact interiors.
            if [
                local.x,
                local.x - 20.,
                local.x - 40.,
                local.y,
                local.y - 40.,
            ]
            .into_iter()
            .any(|distance| distance.abs() <= 2.)
            {
                continue;
            }
            let expected = if !(0. ..40.).contains(&local.x) || !(0. ..40.).contains(&local.y) {
                [0, 0, 0, 0]
            } else if local.x < 20. {
                [255, 0, 0, 255]
            } else {
                [0, 0, 255, 255]
            };
            assert_eq!(actual, expected, "pixel ({x}, {y}), local {local:?}");
            compared += 1;
        }
    }
    assert!(compared > 700);
    assert_eq!(pixel(&image, 10, 16), [255, 0, 0, 255]);
    assert_eq!(pixel(&image, 16, 16), [0, 0, 255, 255]);
    assert_eq!(pixel(&image, 30, 16), [0, 0, 0, 0]);

    // Dividing by negative W would produce the same mathematical points
    // with this flipped matrix, but the whole source is behind the camera.
    let behind = Matrix4::from_columns(projection_from_source.columns().map(|value| -value));
    tree.update_picture(picture, projected_list(behind, 2), rect(0., 0., 40., 20.));
    let scene = tree
        .record_offset_layer_for_image(root, rect(0., 0., 48., 32.), 1.)
        .unwrap();
    let before = renderer.counters().effect_source_rerenders;
    let hidden = renderer.capture_layer_image(&scene).unwrap();
    assert!(hidden.rgba8.iter().all(|&channel| channel == 0));
    assert_eq!(renderer.counters().effect_source_rerenders, before);
}

#[test]
fn captured_retained_projective_layer_conjugates_its_ancestor_and_crop() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for retained projective layer: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let rect = |x, y, w, h| Rect::from_origin_size(Offset::new(x, y), Size::new(w, h));
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let parent = tree
        .create_transform(Transform::translation(Offset::new(12., 8.)).then(Transform::scale(2.)));
    let matrix = |perspective| {
        Matrix4::from_columns([
            1.,
            0.,
            0.,
            0.,
            0.,
            1.,
            0.,
            perspective,
            0.,
            0.,
            1.,
            0.,
            0.,
            0.,
            0.,
            1.,
        ])
    };
    let effect = tree.create_projective_transform(matrix(0.025));
    let mut list = DisplayList::new();
    list.push(PaintCommand::Rect {
        rect: rect(0., 0., 20., 40.),
        color: Color::rgba(255, 0, 0, 255),
    });
    list.push(PaintCommand::Rect {
        rect: rect(20., 0., 20., 40.),
        color: Color::rgba(0, 0, 255, 255),
    });
    let picture = tree.create_picture(list, rect(0., 0., 40., 40.));
    tree.set_children(root, vec![parent]);
    tree.set_children(parent, vec![effect]);
    tree.set_children(effect, vec![picture]);
    tree.set_root(root);
    let raster = |tree: &mut LayerTree, renderer: &mut WgpuRenderer| {
        let scene = tree
            .record_offset_layer_for_image(root, rect(8., 5., 100., 90.), 1.)
            .unwrap();
        renderer.capture_layer_image(&scene).unwrap()
    };

    let first = raster(&mut tree, &mut renderer);
    assert_eq!(pixel(&first, 3, 3), [0; 4]);
    assert_eq!(pixel(&first, 20, 30), [255, 0, 0, 255]);
    assert_eq!(pixel(&first, 34, 30), [0, 0, 255, 255]);
    assert_eq!(pixel(&first, 60, 30), [0; 4]);

    assert!(tree.update_projective_transform(effect, matrix(0.05)));
    let second = raster(&mut tree, &mut renderer);
    assert_eq!(pixel(&second, 20, 30), [0; 4]);
    assert_eq!(pixel(&second, 7, 15), [255, 0, 0, 255]);
    assert_eq!(pixel(&first, 20, 30), [255, 0, 0, 255]);
}

#[test]
fn an_effectful_affine_piece_preserves_its_nested_isolation() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for nested projective effects: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let rect = |width, height| Rect::from_origin_size(Offset::ZERO, Size::new(width, height));
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let isolated = tree.create_opacity(0.5);
    let mut list = DisplayList::new();
    list.push(PaintCommand::PushProjectiveTransform {
        layer: root,
        matrix: Arc::new(Matrix4::scale(2., 2., 1.)),
        generation: 1,
        bounds: rect(12., 12.),
        projected_bounds: rect(24., 24.),
        draw_affine_direct: true,
    });
    list.push(PaintCommand::PushOpacity {
        layer: isolated,
        alpha: 0.5,
        generation: 1,
        bounds: rect(12., 12.),
    });
    list.push(PaintCommand::Rect {
        rect: rect(12., 12.),
        color: Color::rgba(255, 0, 0, 255),
    });
    list.push(PaintCommand::PopOpacity);
    list.push(PaintCommand::PopEffect);
    let picture = tree.create_picture(list, rect(24., 24.));
    tree.set_children(root, vec![picture]);
    tree.set_root(root);
    let scene = tree
        .record_offset_layer_for_image(root, rect(30., 30.), 1.)
        .unwrap();
    let before = renderer.counters().projective_affine_direct_passes;
    let raster = renderer.capture_layer_image(&scene).unwrap();
    assert_eq!(renderer.counters().projective_affine_direct_passes, before);
    assert_eq!(pixel(&raster, 16, 16), [255, 0, 0, 128]);
    assert_eq!(pixel(&raster, 26, 16), [0; 4]);
}

#[test]
fn a_single_perspective_stroke_reports_its_destination_edge_coverage() {
    use incular_rendering::{Brush, Path, Stroke};

    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for perspective stroke readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let rect = |w, h| Rect::from_origin_size(Offset::ZERO, Size::new(w, h));
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let perspective = 0.018;
    let dx = 6.;
    let dy = 9.25;
    let matrix = Matrix4::from_columns([
        1.,
        0.,
        0.,
        0.,
        dx * perspective,
        1. + dy * perspective,
        0.,
        perspective,
        0.,
        0.,
        1.,
        0.,
        dx,
        dy,
        0.,
        1.,
    ]);
    let mut path = Path::builder();
    path.move_to(Offset::new(0., 20.))
        .line_to(Offset::new(60., 20.));
    let path = Arc::new(path.build());
    let scene_bounds = rect(64., 48.);
    let projection = tree.create_projective_transform(matrix);
    let commands = |fallback: bool, width: f32| {
        let mut list = DisplayList::new();
        if fallback {
            // Transparent paint makes this a compound group without
            // changing the pixels of the legacy offscreen source.
            list.push(PaintCommand::Rect {
                rect: rect(1., 1.),
                color: Color::TRANSPARENT,
            });
        }
        list.push(PaintCommand::StrokePath {
            path: path.clone(),
            brush: Brush::Solid(Color::BLACK),
            stroke: Stroke {
                width,
                ..Stroke::default()
            },
        });
        list
    };
    let source_bounds = rect(60., 40.);
    let picture = tree.create_picture(commands(true, 2.), source_bounds);
    tree.set_children(root, vec![projection]);
    tree.set_children(projection, vec![picture]);
    tree.set_root(root);
    let capture = |tree: &mut LayerTree, renderer: &mut WgpuRenderer, bounds| {
        let image = tree
            .record_offset_layer_for_image(root, bounds, 1.)
            .unwrap();
        renderer.capture_layer_image(&image).unwrap()
    };
    let before = renderer.counters().projective_stroke_direct_passes;
    let offscreen = capture(&mut tree, &mut renderer, scene_bounds);
    assert_eq!(renderer.counters().projective_stroke_direct_passes, before);
    tree.update_picture(picture, commands(false, 2.), source_bounds);
    let direct = capture(&mut tree, &mut renderer, scene_bounds);
    assert_eq!(
        renderer.counters().projective_stroke_direct_passes,
        before + 1
    );

    let origin = Offset::new(12., 15.);
    let crop = capture(
        &mut tree,
        &mut renderer,
        Rect::from_origin_size(origin, Size::new(36., 24.)),
    );
    let rows =
        |frame| [21, 22, 23, 24, 25, 26].map(|y| [20, 30, 40].map(|x| pixel(frame, x, y)[3]));
    let direct_samples = rows(&direct);
    assert!(
        direct_samples
            .iter()
            .all(|row| row.iter().all(|value| *value == row[0]))
    );
    for y in 21..=26 {
        for x in [20, 30, 40] {
            assert_eq!(pixel(&crop, x - 12, y - 15), pixel(&direct, x, y));
        }
    }
    // Values from projected_stroke_coverage_test.dart on pinned Flutter.
    let reference = [0, 0, 128, 128, 0, 0].map(|alpha| [alpha; 3]);
    assert_eq!(
        direct_samples, reference,
        "the projected horizontal fringe must snap"
    );
    let alpha_error = |actual: [[u8; 3]; 6]| -> u32 {
        actual
            .into_iter()
            .flatten()
            .zip(reference.into_iter().flatten())
            .map(|(actual, pinned)| u32::from(actual.abs_diff(pinned)))
            .sum()
    };
    let offscreen_samples = rows(&offscreen);
    eprintln!("projected stroke alpha: direct {direct_samples:?}, offscreen {offscreen_samples:?}");
    assert!(alpha_error(direct_samples) < alpha_error(offscreen_samples));

    // A stroke that projects below one device pixel keeps the previous
    // coverage path rather than inverting the projected inner AA fringe.
    let count = renderer.counters().projective_stroke_direct_passes;
    tree.update_picture(picture, commands(false, 0.75), source_bounds);
    let thin = capture(&mut tree, &mut renderer, scene_bounds);
    assert_eq!(renderer.counters().projective_stroke_direct_passes, count);
    assert!(rows(&thin).iter().flatten().any(|alpha| *alpha > 0));
}

#[test]
fn compound_stroke_readback_preserves_contours_under_perspective() {
    use incular_rendering::{Brush, Path, Stroke};

    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for compound stroke readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let perspective = 0.018;
    let matrix = Matrix4::translation(6., 9.25, 0.).multiply(Matrix4::from_columns([
        1.,
        0.,
        0.,
        0.,
        0.,
        1.,
        0.,
        perspective,
        0.,
        0.,
        1.,
        0.,
        0.,
        0.,
        0.,
        1.,
    ]));
    let [tl, tr, br, bl] =
        [(10., 9.), (52., 9.), (52., 33.), (10., 33.)].map(|(x, y)| Offset::new(x, y));
    let mut path = Path::builder();
    path.move_to(tl).line_to(tr).line_to(br).line_to(bl).close();
    path.move_to(tr).line_to(bl);
    path.move_to(tl).line_to(br);
    let mut list = DisplayList::new();
    list.push(PaintCommand::StrokePath {
        path: Arc::new(path.build()),
        brush: Brush::Solid(Color::BLACK),
        stroke: Stroke {
            width: 2.,
            ..Stroke::default()
        },
    });

    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(64., 48.));
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let projection = tree.create_projective_transform(matrix);
    let picture = tree.create_picture(list, bounds);
    tree.set_root(root);

    for projected in [false, true] {
        if projected {
            tree.set_children(root, vec![projection]);
            tree.set_children(projection, vec![picture]);
        } else {
            tree.set_children(root, vec![picture]);
        }
        let image = tree
            .record_offset_layer_for_image(root, bounds, 1.)
            .unwrap();
        let frame = renderer.capture_layer_image(&image).unwrap();
        let (clear, solid) = if projected {
            (&[(48, 23), (31, 20), (44, 27)][..], &[(16, 17)][..])
        } else {
            (
                &[(14, 20), (48, 20), (31, 10)][..],
                &[(16, 12), (16, 29), (52, 33)][..],
            )
        };
        for &(x, y) in clear {
            assert_eq!(pixel(&frame, x, y)[3], 0, "pixel ({x}, {y})");
        }
        for &(x, y) in solid {
            // Sampling the projected group may lose one step.
            assert!(pixel(&frame, x, y)[3] >= 254, "pixel ({x}, {y})");
        }
        if let Some(output) = std::env::var_os("INCULAR_PROJECTED_COMPOUND_DIR") {
            let state = if projected { "projected" } else { "flat" };
            std::fs::write(
                std::path::PathBuf::from(output).join(format!("incular_{state}.rgba")),
                &frame.rgba8,
            )
            .unwrap();
        }
    }
}

#[test]
fn diagonal_butt_stroke_and_geometric_outline_readback() {
    use incular_rendering::{Brush, Path, Stroke};

    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for diagonal stroke readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let matrix = Matrix4::translation(6., 9.25, 0.).multiply(Matrix4::from_columns([
        1., 0., 0., 0., 0., 1., 0., 0.018, 0., 0., 1., 0., 0., 0., 0., 1.,
    ]));
    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(64., 48.));
    for (scale, projected, reflected) in [
        (1., false, false),
        (1., true, false),
        (2., false, false),
        (2., true, false),
        (1., false, true),
        (1., true, true),
        (2., false, true),
        (2., true, true),
    ] {
        let (top, bottom) = if reflected { (33., 9.) } else { (9., 33.) };
        let start = Point64::new(10., top);
        let end = Point64::new(52., bottom);
        let length = (42_f64).hypot(24.);
        let normal = ((top - bottom) / length, 42. / length);
        let corner = |point: Point64, side: f64| {
            Point64::new(point.x + side * normal.0, point.y + side * normal.1)
        };
        let corners = [
            corner(start, 1.),
            corner(end, 1.),
            corner(end, -1.),
            corner(start, -1.),
        ];
        let mut first = None;
        for (stroke, reversed) in [(false, false), (true, false), (true, true)] {
            let mut path = Path::builder();
            let brush = Brush::Solid(Color::BLACK);
            let command = if stroke {
                let [start, end] = if reversed { [end, start] } else { [start, end] };
                path.move_to(Offset::new(start.x as f32, start.y as f32))
                    .line_to(Offset::new(end.x as f32, end.y as f32));
                PaintCommand::StrokePath {
                    path: Arc::new(path.build()),
                    brush,
                    stroke: Stroke {
                        width: 2.,
                        ..Stroke::default()
                    },
                }
            } else {
                let corners = corners.map(|corner| {
                    let corner = if projected {
                        matrix.transform_point(corner)
                    } else {
                        corner
                    };
                    Offset::new(corner.x as f32, corner.y as f32)
                });
                path.move_to(corners[0])
                    .line_to(corners[1])
                    .line_to(corners[2])
                    .line_to(corners[3])
                    .close();
                PaintCommand::FillPath {
                    path: Arc::new(path.build()),
                    brush,
                    fill_rule: incular_rendering::FillRule::NonZero,
                }
            };
            let mut list = DisplayList::new();
            list.push(command);
            let mut tree = LayerTree::new();
            let root = tree.create_transform(Transform::IDENTITY);
            let picture = tree.create_picture(list, bounds);
            if projected && stroke {
                let projection = tree.create_projective_transform(matrix);
                tree.set_children(root, vec![projection]);
                tree.set_children(projection, vec![picture]);
            } else {
                tree.set_children(root, vec![picture]);
            }
            tree.set_root(root);
            let image = tree
                .record_offset_layer_for_image(root, bounds, scale)
                .unwrap();
            let direct = renderer.counters().projective_stroke_direct_passes;
            let frame = renderer.capture_layer_image(&image).unwrap();
            assert_eq!(
                renderer.counters().projective_stroke_direct_passes,
                direct + u64::from(projected && stroke)
            );
            assert_eq!(pixel(&frame, 0, 0)[3], 0);
            assert!(
                frame
                    .rgba8
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|rgba| rgba[3] == 255)
            );

            // Exact phase samples from pinned diagonal_stroke_outline_test.dart.
            let expected = match (scale as u32, projected, reflected) {
                (1, false, false) => [
                    (10, 8, 126),
                    (11, 8, 47),
                    (9, 9, 65),
                    (10, 10, 82),
                    (13, 10, 242),
                    (52, 33, 0),
                ],
                (1, true, false) => [
                    (14, 16, 24),
                    (15, 16, 137),
                    (16, 17, 238),
                    (18, 17, 6),
                    (14, 18, 12),
                    (23, 23, 0),
                ],
                (2, false, false) => [
                    (20, 16, 41),
                    (20, 17, 184),
                    (20, 20, 155),
                    (21, 21, 47),
                    (22, 17, 221),
                    (22, 16, 0),
                ],
                (2, true, false) => [
                    (30, 32, 22),
                    (29, 36, 12),
                    (32, 34, 242),
                    (75, 57, 106),
                    (76, 57, 4),
                    (46, 46, 0),
                ],
                (1, false, true) => [
                    (50, 8, 47),
                    (41, 13, 22),
                    (43, 15, 7),
                    (26, 22, 118),
                    (22, 27, 7),
                    (11, 33, 47),
                ],
                (1, true, true) => [
                    (49, 16, 66),
                    (41, 19, 136),
                    (42, 20, 103),
                    (25, 24, 22),
                    (25, 26, 7),
                    (12, 30, 26),
                ],
                (2, false, true) => [
                    (102, 16, 119),
                    (95, 25, 47),
                    (84, 31, 118),
                    (60, 44, 253),
                    (43, 55, 7),
                    (21, 67, 119),
                ],
                (2, true, true) => [
                    (101, 32, 22),
                    (86, 38, 247),
                    (80, 41, 254),
                    (61, 48, 102),
                    (42, 54, 181),
                    (26, 60, 12),
                ],
                _ => unreachable!(),
            };
            for (x, y, alpha) in expected {
                assert_eq!(pixel(&frame, x, y)[3], alpha, "pixel ({x}, {y})");
            }

            if scale == 2. && projected && reflected {
                assert_eq!(pixel(&frame, 25, 60)[3], 91, "rounded quad tip");
            }

            if !reversed && let Some(output) = std::env::var_os("INCULAR_DIAGONAL_STROKE_DIR") {
                let placement = if projected { "projected" } else { "flat" };
                let suffix = if scale == 1. { "" } else { "_2x" };
                let direction = if reflected { "_reflected" } else { "" };
                let geometry = if stroke { "stroke" } else { "outline" };
                std::fs::write(
                    std::path::PathBuf::from(output).join(format!(
                        "incular_{placement}_{geometry}{suffix}{direction}.rgba"
                    )),
                    &frame.rgba8,
                )
                .unwrap();
            }
            if let Some(first) = &first {
                assert!(
                    frame.rgba8 == *first,
                    "stroke disagrees with the filled outline"
                );
            } else {
                first = Some(frame.rgba8);
            }
        }
    }
}

#[test]
fn a_projected_offscreen_edge_is_independent_of_transparent_source_padding() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for projected edge readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let rect = |x, y, w, h| Rect::from_origin_size(Offset::new(x, y), Size::new(w, h));
    let surface = rect(0., 0., 40., 32.);
    let content = rect(0., 0., 20., 20.);
    let padded = rect(-2., -2., 24., 24.);
    let projection = Matrix4::translation(5.25, 7.25, 0.).multiply(Matrix4::from_columns([
        1., 0., 0., 0., 0., 1., 0., 0.018, 0., 0., 1., 0., 0., 0., 0., 1.,
    ]));
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let commands = |bounds, generation| {
        let mut list = DisplayList::new();
        list.push(PaintCommand::PushProjectiveTransform {
            layer: root,
            matrix: Arc::new(projection),
            generation,
            bounds,
            projected_bounds: surface,
            draw_affine_direct: false,
        });
        list.push(PaintCommand::Rect {
            rect: content,
            color: Color::rgba(255, 0, 0, 255),
        });
        list.push(PaintCommand::PopEffect);
        list
    };
    let capture = |tree: &mut LayerTree, renderer: &mut WgpuRenderer| {
        let scene = tree
            .record_offset_layer_for_image(root, surface, 1.)
            .unwrap();
        renderer.capture_layer_image(&scene).unwrap()
    };
    let picture = tree.create_picture(commands(content, 1), surface);
    tree.set_children(root, vec![picture]);
    tree.set_root(root);
    let tight = capture(&mut tree, &mut renderer);
    tree.update_picture(picture, commands(padded, 2), surface);
    let padded = capture(&mut tree, &mut renderer);

    for y in 0..32 {
        for x in 0..40 {
            let actual = pixel(&tight, x, y);
            let reference = pixel(&padded, x, y);
            // Slightly different texture interpolation coordinates can
            // round an otherwise identical 8-bit result by one unit.
            assert!(
                actual
                    .into_iter()
                    .zip(reference)
                    .all(|(a, b)| a.abs_diff(b) <= 1),
                "transparent source padding changed ({x}, {y}): {actual:?} vs {reference:?}"
            );
        }
    }
}
