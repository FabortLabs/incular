//! Rounded rectangles upload a compact instance: the colour as four bytes,
//! a two-lane translation and no unused second colour, and solid fills leave
//! out the gradient lanes too. The colour is read back as `byte / 255`,
//! exactly the value the renderer derived before, so fills, borders,
//! gradients and rounded clips keep their pixels.
#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_platform::PhysicalSize;
use incular_rendering::{
    Border, Brush, ClipCoverage, CornerRadii, DisplayList, GradientStops, LinearGradient,
    PaintCommand, RRect, RadialGradient, SweepGradient,
};
use incular_wgpu::{FrameOutcome, WgpuRenderer};

const SIDE: u32 = 256;
const CELL: f32 = 32.;

fn renderer(name: &str) -> Option<WgpuRenderer> {
    match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(mut renderer) => {
            renderer.resize(PhysicalSize::new(SIDE, SIDE));
            Some(renderer)
        }
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for {name}: {error}");
            None
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    }
}

fn render(gpu: &mut WgpuRenderer, list: &DisplayList, scale: f64) -> Vec<u8> {
    gpu.request_capture();
    assert!(matches!(
        gpu.render(list, scale).unwrap(),
        FrameOutcome::Presented(_)
    ));
    gpu.take_capture()
        .expect("requested capture")
        .unwrap()
        .rgba8
}

fn radii(top_left: f32, top_right: f32, bottom_right: f32, bottom_left: f32) -> CornerRadii {
    CornerRadii {
        top_left,
        top_right,
        bottom_right,
        bottom_left,
    }
}

/// Cell `index` of an 8-column grid, inset and nudged off the pixel grid.
fn cell(index: usize) -> Rect {
    let (column, row) = ((index % 8) as f32, (index / 8) as f32);
    Rect::from_origin_size(
        Offset::new(column * CELL + 3.3, row * CELL + 2.6),
        Size::new(CELL - 6.5, CELL - 5.2),
    )
}

/// Every way the renderer draws a rounded rectangle: solid and translucent
/// fills with uniform, mixed and zero radii (the square-rect shader), thin
/// and thick borders, each gradient kind, rounded clips, and all of them
/// again under a rotation.
fn scene() -> DisplayList {
    let stops = || {
        GradientStops::even(&[
            Color::rgba(250, 40, 90, 255),
            Color::rgba(20, 180, 240, 200),
            Color::rgba(240, 220, 30, 255),
        ])
    };
    let mut list = DisplayList::new();
    list.push(PaintCommand::Rect {
        rect: Rect::from_origin_size(Offset::ZERO, Size::new(SIDE as f32, SIDE as f32)),
        color: Color::rgba(245, 243, 238, 255),
    });
    let mut index = 0;
    let mut next = || {
        index += 1;
        cell(index - 1)
    };
    for pass in 0..2 {
        if pass == 1 {
            list.push(PaintCommand::PushTransform {
                transform: Transform::translation(Offset::new(0., 128.)),
            });
            list.push(PaintCommand::PushTransform {
                transform: Transform::rotation(0.07),
            });
        }
        for (shape, color) in [
            (radii(6., 6., 6., 6.), Color::rgba(30, 90, 200, 255)),
            (radii(2., 9., 0., 12.5), Color::rgba(200, 60, 40, 255)),
            (radii(0., 0., 0., 0.), Color::rgba(40, 160, 80, 255)),
            (radii(13., 13., 13., 13.), Color::rgba(90, 30, 120, 137)),
            (radii(0., 0., 0., 0.), Color::rgba(255, 128, 1, 77)),
            (radii(4.5, 0., 4.5, 0.), Color::rgba(3, 7, 11, 255)),
        ] {
            let rect = next();
            list.push(PaintCommand::RRect {
                rrect: RRect::new(rect, shape),
                brush: Brush::Solid(color),
            });
        }
        for (width, shape) in [
            (1.5, radii(6., 6., 6., 6.)),
            (3.25, radii(10., 2., 10., 2.)),
            (2., radii(0., 0., 0., 0.)),
            (0.6, radii(5., 5., 5., 5.)),
        ] {
            let rect = next();
            list.push(PaintCommand::Border {
                rrect: RRect::new(rect, shape),
                border: Border::new(width, Color::rgba(60, 60, 200, 230)),
            });
        }
        for brush in [
            Brush::LinearGradient(LinearGradient::new(
                Offset::ZERO,
                Offset::new(CELL, CELL),
                stops(),
            )),
            Brush::RadialGradient(RadialGradient::new(Offset::new(12., 12.), 14., stops())),
            Brush::SweepGradient(SweepGradient::new(Offset::new(13., 11.), 0.4, stops())),
        ] {
            let rect = next();
            list.push(PaintCommand::PushTransform {
                transform: Transform::translation(rect.origin),
            });
            list.push(PaintCommand::RRect {
                rrect: RRect::new(
                    Rect::from_origin_size(Offset::ZERO, rect.size),
                    radii(7., 3., 7., 3.),
                ),
                brush,
            });
            list.push(PaintCommand::PopTransform);
        }
        for coverage in [ClipCoverage::AntiAlias, ClipCoverage::HardEdge] {
            let rect = next();
            list.push(PaintCommand::PushClipRRect {
                rrect: RRect::new(rect, radii(9., 9., 4., 4.)),
                coverage,
                isolation: None,
            });
            list.push(PaintCommand::Rect {
                rect: Rect::from_origin_size(
                    Offset::new(rect.origin.x - 4., rect.origin.y - 4.),
                    Size::new(rect.size.width + 8., rect.size.height + 8.),
                ),
                color: Color::rgba(180, 30, 150, 255),
            });
            list.push(PaintCommand::PopClip);
        }
        if pass == 1 {
            list.push(PaintCommand::PopTransform);
            list.push(PaintCommand::PopTransform);
        }
    }
    list
}

/// `count` rounded rectangles in one batch, none overlapping, filled with
/// `brush(index)`.
fn rounded_rects(count: usize, brush: impl Fn(usize) -> Brush) -> DisplayList {
    let mut list = DisplayList::new();
    for index in 0..count {
        let (column, row) = ((index % 16) as f32, (index / 16) as f32);
        list.push(PaintCommand::RRect {
            rrect: RRect::new(
                Rect::from_origin_size(
                    Offset::new(column * 16. + 1., row * 16. + 1.),
                    Size::new(13., 13.),
                ),
                CornerRadii::uniform(4.),
            ),
            brush: brush(index),
        });
    }
    list
}

/// Buffer bytes one frame of `list` uploads on a fresh renderer.
fn upload_bytes(list: &DisplayList) -> Option<u64> {
    let mut gpu = renderer("rounded rect uploads")?;
    let before = gpu.counters().buffer_upload_bytes;
    render(&mut gpu, list, 1.);
    Some(gpu.counters().buffer_upload_bytes - before)
}

/// Bytes each extra rounded rectangle filled by `brush` adds to the upload.
fn bytes_per_rrect(brush: impl Fn(usize) -> Brush + Copy) -> Option<u64> {
    let fewer = upload_bytes(&rounded_rects(64, brush))?;
    let more = upload_bytes(&rounded_rects(128, brush))?;
    assert_eq!((more - fewer) % 64, 0, "{fewer} and {more} bytes");
    Some((more - fewer) / 64)
}

#[test]
fn a_solid_rounded_rect_uploads_no_gradient_lanes() {
    let solid = |index: usize| Brush::Solid(Color::rgba(20, 40, (index % 256) as u8, 255));
    if let Some(bytes) = bytes_per_rrect(solid) {
        assert_eq!(bytes, 80, "bytes per solid rounded rect instance");
    }
}

#[test]
fn a_gradient_rounded_rect_uploads_its_compact_instance() {
    let gradient = |_| {
        Brush::LinearGradient(LinearGradient::new(
            Offset::ZERO,
            Offset::new(16., 16.),
            GradientStops::even(&[
                Color::rgba(250, 40, 90, 255),
                Color::rgba(20, 180, 240, 255),
            ]),
        ))
    };
    if let Some(bytes) = bytes_per_rrect(gradient) {
        assert_eq!(bytes, 116, "bytes per gradient rounded rect instance");
    }
}

#[test]
fn rounded_rect_fills_keep_their_exact_colors() {
    let Some(mut gpu) = renderer("rounded rect colors") else {
        return;
    };
    let pixels = render(&mut gpu, &scene(), 1.);
    for (index, [red, green, blue]) in [
        (0, [30, 90, 200]),
        (1, [200, 60, 40]),
        (2, [40, 160, 80]),
        (5, [3, 7, 11]),
    ] {
        let rect = cell(index);
        let (x, y) = (
            rect.origin.x + rect.size.width / 2.,
            rect.origin.y + rect.size.height / 2.,
        );
        let at = (y as usize * SIDE as usize + x as usize) * 4;
        assert_eq!(
            pixels[at..at + 4],
            [red, green, blue, 255],
            "center of cell {index}"
        );
    }
}

#[test]
fn sparse_recolors_write_one_aligned_span_and_keep_the_other_pixels() {
    let Some(mut gpu) = renderer("sparse recolors") else {
        return;
    };
    let Some(mut reference) = renderer("full uploads") else {
        return;
    };
    // 80-byte solid instances, one packed RGBA word at byte 60. Start
    // with a fresh buffer, then alternate staged patches and full writes.
    let mut check = |count, changes: &[usize], bytes| {
        let list = rounded_rects(count, |index| {
            let red = if changes.contains(&index) { 200 } else { 40 };
            Brush::Solid(Color::rgba(red, 20, 120, 255))
        });
        let before = gpu.counters();
        let pixels = render(&mut gpu, &list, 1.);
        let after = gpu.counters();
        assert_eq!(
            after.buffer_upload_bytes - before.buffer_upload_bytes,
            bytes,
            "count {count}, changes {changes:?}"
        );
        assert_eq!(
            after.buffer_uploads - before.buffer_uploads,
            u64::from(bytes != 0)
        );
        // Force changes at both ends of the control stream before each
        // capture so no inner patch can affect the reference pixels.
        let control = rounded_rects(count, |_| Brush::Solid(Color::rgba(0, 0, 0, 255)));
        render(&mut reference, &control, 1.);
        let expected = render(&mut reference, &list, 1.);
        assert!(pixels == expected, "count {count}, changes {changes:?}");
    };
    check(128, &[], 128 * 80);
    check(128, &[64], 4);
    check(128, &[64], 0);
    check(128, &[5, 64, 125], 120 * 80 + 4);
    check(64, &[5], 0); // Unchanged shorter prefix keeps the known tail.
    check(128, &[5, 64, 125], 0);
    check(64, &[], 4); // A short patch leaves colors 64 and 125 in the tail.
    check(128, &[], 61 * 80 + 4); // Restore just the span between them.
    check(256, &[], 256 * 80); // Growth replaces the GPU buffer.
    check(256, &[255], 4);
    check(256, &[0, 255], 4);
}

fn gradient_tiles() -> DisplayList {
    use incular_rendering::{FillRule, Path, Stroke};
    use std::sync::Arc;

    let colors = [
        Color::rgba(240, 30, 55, 255),
        Color::rgba(15, 190, 215, 160),
    ];
    let smooth = GradientStops::even(&colors);
    let steps = GradientStops::from_colors(
        &[colors[0], colors[1], colors[0], colors[1]],
        Some(&[0., 0.5, 0.5, 1.]),
    )
    .unwrap();
    let center = Offset::new(7., 7.);
    let mut focal = RadialGradient::new(center, 7., smooth.clone());
    focal.focal = Some(Offset::new(4., 5.));
    let brushes = [
        Brush::LinearGradient(LinearGradient::new(
            Offset::ZERO,
            Offset::new(14., 0.),
            steps,
        )),
        Brush::RadialGradient(focal),
        Brush::SweepGradient(SweepGradient::new(center, 0., smooth.clone()).with_end_angle(5.)),
        Brush::LinearGradient(LinearGradient::new(
            Offset::ZERO,
            Offset::new(10., 14.),
            smooth,
        )),
    ];
    let mut shape = Path::builder();
    shape
        .move_to(Offset::new(1., 1.))
        .line_to(Offset::new(13., 1.))
        .line_to(Offset::new(7., 6.))
        .line_to(Offset::new(13., 13.))
        .line_to(Offset::new(1., 13.))
        .close();
    let path = Arc::new(shape.build());
    let mut picture = DisplayList::new();
    for i in 0..64 {
        let x = (i % 8) as f32 * 16.;
        let y = (i / 8) as f32 * 16.;
        picture.push(PaintCommand::PushTransform {
            transform: Transform::translation(Offset::new(x, y)),
        });
        if i >= 32 {
            picture.push(PaintCommand::PushTransform {
                transform: Transform::rotation(0.125),
            });
        }
        let brush = brushes[i % 4].clone();
        picture.push(match (i / 4) % 4 {
            n @ 0..=1 => PaintCommand::RRect {
                rrect: RRect::new(
                    Rect::from_origin_size(Offset::ZERO, Size::new(14., 14.)),
                    if n == 0 {
                        radii(0., 0., 0., 0.)
                    } else {
                        radii(3., 2., 1., 4.)
                    },
                ),
                brush,
            },
            2 => PaintCommand::FillPath {
                path: path.clone(),
                brush,
                fill_rule: FillRule::NonZero,
            },
            _ => PaintCommand::StrokePath {
                path: path.clone(),
                brush,
                stroke: Stroke {
                    width: 1.5,
                    ..Stroke::default()
                },
            },
        });
        if i >= 32 {
            picture.push(PaintCommand::PopTransform);
        }
        picture.push(PaintCommand::PopTransform);
    }
    picture
}

#[test]
fn animated_culling_keeps_the_whole_motion_and_allows_curve_overshoot() {
    use incular_core::time::{Duration, Instant};
    use incular_rendering::{LayerTree, SlotCurve, SlotTiming};
    let Some(mut gpu) = renderer("animated culling") else {
        return;
    };
    let mut picture = DisplayList::new();
    for y in [-100., 10., 275., 320.] {
        picture.push(PaintCommand::RRect {
            rrect: RRect::uniform(
                Rect::from_origin_size(Offset::new(4., y), Size::new(10., 10.)),
                2.,
            ),
            brush: Brush::Solid(Color::WHITE),
        });
    }
    let expected = render(&mut gpu, &picture, 1.);
    for (curve, skipped) in [
        (SlotCurve::Linear, 2),
        (
            SlotCurve::Cubic {
                x1: 0.2,
                y1: 0.,
                x2: 0.8,
                y2: 1.,
            },
            2,
        ),
        (
            SlotCurve::Cubic {
                x1: 0.2,
                y1: 3.,
                x2: 0.8,
                y2: 3.,
            },
            0,
        ),
    ] {
        let mut tree = LayerTree::new();
        let bounds = Rect::from_origin_size(Offset::new(0., -100.), Size::new(20., 430.));
        let content = tree.create_picture(picture.clone(), bounds);
        let moving = tree.create_transform(Transform::IDENTITY);
        tree.set_children(moving, vec![content]);
        tree.set_root(moving);
        let timing = SlotTiming {
            start: Instant::now() + Duration::from_secs(60),
            duration: Duration::from_secs(1),
            curve,
        };
        assert!(tree.animate_transform(
            moving,
            Transform::translation(Offset::new(0., -32.)),
            timing
        ));
        let scene = tree.flatten();
        assert!(render(&mut gpu, &scene, 1.) == expected);
        for _ in 0..2 {
            let before = gpu.counters().slot_instances_skipped;
            assert!(render(&mut gpu, &scene, 1.) == expected);
            // The row at y=275 only reaches the viewport near the end.
            assert_eq!(gpu.counters().slot_instances_skipped - before, skipped);
        }
        // Retargeting brings the last row into view too.
        assert!(tree.animate_transform(
            moving,
            Transform::translation(Offset::new(0., -128.)),
            timing
        ));
        let before = gpu.counters().slot_instances_skipped;
        assert!(render(&mut gpu, &tree.flatten(), 1.) == expected);
        assert_eq!(
            gpu.counters().slot_instances_skipped - before,
            skipped.min(1)
        );
    }
}

#[test]
fn moving_gradients_only_upload_the_slot_and_match_fresh_lowering() {
    use incular_rendering::LayerTree;
    let Some(mut gpu) = renderer("moving gradients") else {
        return;
    };
    let Some(mut reference) = renderer("fresh gradients") else {
        return;
    };
    let picture = gradient_tiles();
    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(130., 130.));
    let clip = Rect::from_origin_size(Offset::new(4., 4.), Size::new(120., 120.));
    let mut tree = LayerTree::new();
    let tiles = tree.create_picture(picture.clone(), bounds);
    let moving = tree.create_transform(Transform::IDENTITY);
    tree.set_children(moving, vec![tiles]);
    let fixed = tree.create_clip_rect(clip);
    tree.set_children(fixed, vec![moving]);
    tree.set_root(fixed);
    let position = |i: usize| Transform::translation(Offset::new(i as f32 * 0.5, i as f32 * 0.25));
    for i in 0..3 {
        tree.update_transform(moving, position(i));
        render(&mut gpu, &tree.flatten(), 1.5);
    }
    let before = gpu.counters();
    for i in (3..11).chain((2..10).rev()) {
        let transform = position(i);
        tree.update_transform(moving, transform);
        let actual = render(&mut gpu, &tree.flatten(), 1.5);
        let mut fresh = DisplayList::new();
        fresh.push(PaintCommand::PushClip { rect: clip });
        fresh.push(PaintCommand::PushTransform { transform });
        fresh.extend_from(&picture);
        fresh.push(PaintCommand::PopTransform);
        fresh.push(PaintCommand::PopClip);
        let expected = render(&mut reference, &fresh, 1.5);
        assert!(expected.as_chunks::<4>().0.iter().any(|p| p[3] != 0));
        assert!(actual == expected, "gradient placement {i}");
    }
    let after = gpu.counters();
    eprintln!(
        "16 updates: {} table frames, {} instance bytes, {} slot bytes",
        after.slot_table_frames - before.slot_table_frames,
        after.buffer_upload_bytes - before.buffer_upload_bytes,
        after.slot_table_upload_bytes - before.slot_table_upload_bytes
    );
    assert_eq!(after.slot_table_frames - before.slot_table_frames, 16);
    assert_eq!(after.buffer_upload_bytes, before.buffer_upload_bytes);
    assert_eq!(
        after.gradient_resource_uploads,
        before.gradient_resource_uploads
    );
    assert_eq!(after.path_gpu_uploads, before.path_gpu_uploads);
    assert_eq!(
        after.slot_table_upload_bytes - before.slot_table_upload_bytes,
        16 * 64
    );

    // A pressure trim evicts both the gradients and meshes; the next frame
    // must lower them again, not replay stale handles or a solid fallback.
    let expected = render(&mut gpu, &tree.flatten(), 1.5);
    assert!(gpu.shared_context().trim_memory_pressure([&mut gpu]));
    let trimmed = gpu.counters();
    assert!(render(&mut gpu, &tree.flatten(), 1.5) == expected);
    assert_eq!(gpu.counters().slot_table_frames, trimmed.slot_table_frames);
    assert!(gpu.counters().gradient_resource_uploads > trimmed.gradient_resource_uploads);

    // A clip inside the translated picture is not the stationary scissor
    // above. Its device bounds must follow the picture on every update.
    let mut clipped = DisplayList::new();
    clipped.push(PaintCommand::PushClip {
        rect: Rect::from_origin_size(Offset::new(20., 20.), Size::new(68., 60.)),
    });
    clipped.extend_from(&picture);
    clipped.push(PaintCommand::PopClip);
    tree.update_picture(tiles, clipped.clone(), bounds);
    let held = gpu.counters().slot_table_frames;
    for i in 3..7 {
        let transform = position(i);
        tree.update_transform(moving, transform);
        let mut fresh = DisplayList::new();
        fresh.push(PaintCommand::PushTransform { transform });
        fresh.extend_from(&clipped);
        fresh.push(PaintCommand::PopTransform);
        assert!(render(&mut gpu, &tree.flatten(), 1.5) == render(&mut reference, &fresh, 1.5));
        assert_eq!(gpu.counters().slot_table_frames, held);
    }
}

fn affine_fixture() -> DisplayList {
    use incular_rendering::{FillRule, FilterQuality, Path};
    use incular_text::{TextAlign, TextEngine, TextStyle};
    use std::sync::Arc;
    let mut list = DisplayList::new();
    list.push(PaintCommand::Rect {
        rect: cell(0),
        color: Color::rgba(230, 65, 0, 171),
    });
    let rrect = RRect::new(cell(1), radii(1., 2., 4., 5.));
    list.push(PaintCommand::RRect {
        rrect,
        brush: Brush::Solid(Color::WHITE),
    });
    list.push(PaintCommand::Border {
        rrect,
        border: Border {
            width: 2.,
            color: Color::rgba(50, 120, 230, 200),
        },
    });
    list.push(PaintCommand::Image {
        image: incular_image::ImageHandle::from_rgba8(
            2,
            1,
            Arc::<[u8]>::from([255, 0, 0, 255, 10, 20, 255, 170]),
        )
        .unwrap(),
        source: Rect::from_origin_size(Offset::ZERO, Size::new(2., 1.)),
        destination: cell(8),
        sampling: FilterQuality::Low.sampling(),
        is_anti_alias: true,
        opacity: 0.85,
    });
    let mut path = Path::builder();
    path.move_to(Offset::new(32., 32.))
        .line_to(Offset::new(60., 35.))
        .line_to(Offset::new(40., 60.))
        .close();
    list.push(PaintCommand::FillPath {
        path: Arc::new(path.build()),
        brush: Brush::Solid(Color::rgba(100, 25, 230, 190)),
        fill_rule: FillRule::NonZero,
    });
    let layout = TextEngine::new().layout(
        "TEST",
        &TextStyle {
            size: 11.,
            ..Default::default()
        },
        None,
        TextAlign::Start,
    );
    list.push(PaintCommand::GlyphRun {
        run: layout.lines[0].runs[0].clone(),
        color: Color::rgba(50, 220, 80, 255),
    });
    list
}

#[test]
fn affine_tables_match_fresh_pixels_without_touching_geometry() {
    use incular_rendering::LayerTree;
    let Some(mut gpu) = renderer("affine") else {
        return;
    };
    let Some(mut reference) = renderer("fresh affine") else {
        return;
    };
    let clip = Rect::from_origin_size(Offset::new(5., 4.), Size::new(159., 161.));
    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(135., 135.));
    for (picture, matrices) in [(affine_fixture(), 1), (gradient_tiles(), 64)] {
        let mut tree = LayerTree::new();
        let tiles = tree.create_picture(picture.clone(), bounds);
        let moving = tree.create_transform(Transform::IDENTITY);
        tree.set_children(moving, vec![tiles]);
        let outer = tree.create_clip_rect(clip);
        tree.set_children(outer, vec![moving]);
        tree.set_root(outer);
        let cold = tree.flatten();
        render(&mut gpu, &cold, 1.5);
        let seed = Transform::from_coefficients([1.125, 0., 0., 0.75, 400., 10.]);
        tree.update_transform(moving, seed);
        let promoted = tree.flatten();
        assert_ne!(promoted.revision(), cold.revision());
        assert!(tree.flattened_pictures().is_empty());
        render(&mut gpu, &promoted, 1.5);
        let before = gpu.counters();
        for transform in [
            Transform::scale(0.875),
            Transform::translation(Offset::new(35., 8.)).then(Transform::rotation(0.27)),
            Transform::from_coefficients([1., 0.125, 0.25, 0.75, 3., 4.]),
            Transform::from_coefficients([-0.875, 0., 0., 1., 125., 9.]),
            Transform::from_coefficients([0., 1., -1., 0., 132., 0.]),
        ] {
            tree.update_transform(moving, transform);
            let scene = tree.flatten();
            assert_eq!(scene.revision(), promoted.revision());
            let actual = render(&mut gpu, &scene, 1.5);
            let mut fresh = DisplayList::new();
            fresh.push(PaintCommand::PushClip { rect: clip });
            fresh.push(PaintCommand::PushTransform { transform });
            fresh.extend_from(&picture);
            fresh.push(PaintCommand::PopTransform);
            fresh.push(PaintCommand::PopClip);
            let expected = render(&mut reference, &fresh, 1.5);
            assert!(expected.iter().any(|&c| c != 0));
            let diff = actual.iter().zip(&expected).filter(|(a, b)| a != b).count();
            assert_eq!(diff, 0, "{matrices} matrices, {transform:?}");
        }
        let after = gpu.counters();
        assert_eq!(after.slot_table_frames - before.slot_table_frames, 5);
        assert_eq!(after.buffer_upload_bytes, before.buffer_upload_bytes);
        assert_eq!(after.texture_upload_bytes, before.texture_upload_bytes);
        assert_eq!(after.path_gpu_uploads, before.path_gpu_uploads);
        assert_eq!(
            after.slot_table_upload_bytes - before.slot_table_upload_bytes,
            5 * 64 * matrices
        );
    }
}

#[test]
fn affine_tables_sparse_siblings_cross_and_invalidate_the_backdrop() {
    use incular_rendering::{BlendMode, GaussianBlur, LayerTree};
    let Some(mut gpu) = renderer("sparse affine slots") else {
        return;
    };
    let Some(mut reference) = renderer("fresh sparse slots") else {
        return;
    };
    for backdrop in [false, true] {
        let build = |matrices: [Transform; 3]| {
            let mut tree = LayerTree::new();
            let slots = std::array::from_fn::<_, 3, _>(|i| {
                let mut picture = DisplayList::new();
                let rect = cell(0);
                picture.push(PaintCommand::RRect {
                    rrect: RRect::new(rect, radii(3., 3., 3., 3.)),
                    brush: Brush::Solid(
                        [
                            Color::rgba(255, 30, 5, 204),
                            Color::rgba(0, 220, 10, 242),
                            Color::rgba(0, 55, 220, 184),
                        ][i],
                    ),
                });
                let tile = tree.create_picture(picture, rect);
                let layer = tree.create_transform(matrices[i]);
                tree.set_children(layer, vec![tile]);
                layer
            });
            let mut layers = slots.to_vec();
            let blur =
                tree.create_backdrop_filter(GaussianBlur::new(1., 2.), BlendMode::SrcOver, true);
            let clipped = tree.create_clip_rect(Rect::from_origin_size(
                Offset::new(10., 12.),
                Size::new(42., 45.),
            ));
            tree.set_children(clipped, vec![blur]);
            if backdrop {
                layers.push(clipped);
            }
            let root = tree.create_transform(Transform::IDENTITY);
            tree.set_children(root, layers);
            tree.set_root(root);
            (tree, slots)
        };
        let (mut tree, slots) = build([Transform::IDENTITY; 3]);
        let _ = render(&mut gpu, &tree.flatten(), 1.);
        let mut matrices = [
            Transform::scale(0.75),
            Transform::scale(1.5),
            Transform::scale(2.),
        ];
        for (slot, matrix) in slots.into_iter().zip(matrices) {
            tree.update_transform(slot, matrix);
        }
        let _ = render(&mut gpu, &tree.flatten(), 1.);
        for x in [70., 28., 12., 80.] {
            let before = gpu.counters();
            matrices[0] = Transform::from_coefficients([1., 0.25, 0., 1., x, 5.]);
            matrices[2] = Transform::from_coefficients([-1., 0., 0.5, 1., 100. - x, 18.]);
            for i in [0, 2] {
                tree.update_transform(slots[i], matrices[i]);
            }
            let actual = render(&mut gpu, &tree.flatten(), 1.);
            let expected = render(&mut reference, &build(matrices).0.flatten(), 1.);
            assert!(actual == expected, "sibling overlap at {x}");
            let after = gpu.counters();
            if !backdrop {
                assert_eq!(after.slot_table_frames - before.slot_table_frames, 1);
                assert_eq!(after.buffer_upload_bytes, before.buffer_upload_bytes);
                assert_eq!(
                    after.slot_table_upload_bytes - before.slot_table_upload_bytes,
                    128
                );
            }
        }
    }
}

#[test]
fn affine_tables_rebake_device_scans_internal_clips_and_shadows() {
    use incular_rendering::{DropShadowEffect, FillRule, LayerTree, Path};
    use std::sync::Arc;
    let Some(mut gpu) = renderer("device effects") else {
        return;
    };
    let Some(mut reference) = renderer("fresh effects") else {
        return;
    };
    let mut path = Path::builder();
    path.move_to(Offset::new(8., 8.))
        .line_to(Offset::new(40., 11.))
        .line_to(Offset::new(20., 48.))
        .close();
    let mut picture = DisplayList::new();
    picture.push(PaintCommand::FillPath {
        path: Arc::new(path.build()),
        brush: Brush::Solid(Color::WHITE),
        fill_rule: FillRule::NonZero,
    });
    for kind in 0..3 {
        let build = |matrix| {
            let mut tree = LayerTree::new();
            let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(50., 50.));
            let tile = tree.create_picture(picture.clone(), bounds);
            let child = match kind {
                1 => tree.create_clip_rect(cell(0)),
                2 => tree.create_drop_shadow(DropShadowEffect {
                    sigma_y: 3.,
                    ..DropShadowEffect::new(Offset::new(8., 4.), 1., Color::rgba(30, 200, 40, 220))
                }),
                _ => tile,
            };
            if child != tile {
                tree.set_children(child, vec![tile]);
            }
            let moving = tree.create_transform(matrix);
            tree.set_children(moving, vec![child]);
            tree.set_root(moving);
            (tree, moving)
        };
        let (mut tree, moving) = build(Transform::IDENTITY);
        let _ = render(&mut gpu, &tree.flatten(), 1.);
        for matrix in [
            Transform::scale(1.25),
            Transform::from_coefficients([1., 0.125, -0.5, 1.5, 30., 4.]),
            Transform::scale(0.875),
        ] {
            let before = gpu.counters();
            tree.update_transform(moving, matrix);
            let actual = render(&mut gpu, &tree.flatten(), 1.);
            let expected = render(&mut reference, &build(matrix).0.flatten(), 1.);
            assert!(expected.iter().any(|&c| c != 0));
            assert!(actual == expected, "device effect {kind}, {matrix:?}");
            assert_eq!(gpu.counters().slot_table_frames, before.slot_table_frames);
        }
    }
}

#[test]
fn affine_tables_capacity_never_wraps_indices() {
    use incular_rendering::LayerTree;
    let Some(mut gpu) = renderer("matrix capacity") else {
        return;
    };
    let Some(mut reference) = renderer("capacity cold") else {
        return;
    };
    let mut picture = DisplayList::new();
    let rect = Rect::from_origin_size(Offset::ZERO, Size::new(4., 4.));
    for i in 0..257 {
        picture.push(PaintCommand::PushTransform {
            transform: Transform::translation(Offset::new(
                (i % 16) as f32 * 8.,
                (i / 16) as f32 * 8.,
            )),
        });
        picture.push(PaintCommand::Rect {
            rect,
            color: Color::WHITE,
        });
        picture.push(PaintCommand::PopTransform);
    }
    let mut tree = LayerTree::new();
    let content = tree.create_picture(
        picture.clone(),
        Rect::from_origin_size(Offset::ZERO, Size::new(128., 136.)),
    );
    let moving = tree.create_transform(Transform::IDENTITY);
    tree.set_children(moving, vec![content]);
    tree.set_root(moving);
    tree.update_transform(moving, Transform::scale(1.5));
    let _ = render(&mut gpu, &tree.flatten(), 1.);
    let before = gpu.counters();
    let transform = Transform::from_coefficients([1., 0.25, 0., 1., 40., 8.]);
    tree.update_transform(moving, transform);
    let actual = render(&mut gpu, &tree.flatten(), 1.);
    let mut fresh = DisplayList::new();
    fresh.push(PaintCommand::PushTransform { transform });
    fresh.extend_from(&picture);
    fresh.push(PaintCommand::PopTransform);
    assert!(actual == render(&mut reference, &fresh, 1.));
    assert_eq!(
        gpu.counters().slot_table_frames,
        before.slot_table_frames + 1
    );
    assert_eq!(
        gpu.counters().slot_table_upload_bytes - before.slot_table_upload_bytes,
        257 * 64
    );
    assert_eq!(
        gpu.counters().buffer_upload_bytes,
        before.buffer_upload_bytes
    );
    assert!(gpu.shared_context().trim_memory_pressure([&mut gpu]));
    // A pressure trim releases the overflow page and invalidates the
    // aliases, not the persistent first page's uniform mirror.
    assert!(actual == render(&mut gpu, &tree.flatten(), 1.));
    tree.update_transform(moving, Transform::scale(1.25));
    let before = gpu.counters();
    let _ = render(&mut gpu, &tree.flatten(), 1.);
    assert_eq!(
        gpu.counters().slot_table_frames,
        before.slot_table_frames + 1
    );
    assert_eq!(
        gpu.counters().slot_table_upload_bytes - before.slot_table_upload_bytes,
        257 * 64
    );
}

#[test]
fn affine_tables_nested_child_moves_with_a_large_static_scene() {
    use incular_rendering::LayerTree;
    let Some(mut gpu) = renderer("nested affine") else {
        return;
    };
    let Some(mut reference) = renderer("nested cold") else {
        return;
    };
    let mut background = DisplayList::new();
    for i in 0..1024 {
        let position = Offset::new((i % 32) as f32 * 8., (i / 32) as f32 * 8.);
        background.push(PaintCommand::Rect {
            rect: Rect::from_origin_size(position, Size::new(4., 4.)),
            color: Color::rgba(220, 50, 60, 192),
        });
    }
    let fixture = affine_fixture();
    let mut tree = LayerTree::new();
    let backdrop = tree.create_picture(
        background.clone(),
        Rect::from_origin_size(Offset::ZERO, Size::new(256., 256.)),
    );
    let tile = tree.create_picture(
        fixture.clone(),
        Rect::from_origin_size(Offset::ZERO, Size::new(70., 70.)),
    );
    let outer = tree.create_transform(Transform::IDENTITY);
    let inner = tree.create_transform(Transform::IDENTITY);
    tree.set_children(inner, vec![tile]);
    tree.set_children(outer, vec![inner]);
    let root = tree.create_transform(Transform::IDENTITY);
    tree.set_children(root, vec![backdrop, outer]);
    tree.set_root(root);
    let _ = render(&mut gpu, &tree.flatten(), 1.);
    tree.update_transform(outer, Transform::scale(1.25));
    tree.update_transform(inner, Transform::scale(0.5));
    let _ = render(&mut gpu, &tree.flatten(), 1.);
    for (parent, child) in [
        (
            Transform::scale(1.25),
            Transform::from_coefficients([0.5, 0., 0.25, 1., 8., 10.]),
        ),
        (
            Transform::from_coefficients([0., -1., 1., 0., 8., 150.]),
            Transform::scale(0.875),
        ),
        (
            Transform::from_coefficients([1., 0.25, 0., 1., 10., 4.]),
            Transform::from_coefficients([-1., 0., 0., 1., 128., 0.]),
        ),
    ] {
        tree.update_transform(outer, parent);
        tree.update_transform(inner, child);
        let before = gpu.counters();
        let actual = render(&mut gpu, &tree.flatten(), 1.);
        let mut fresh = background.clone();
        fresh.push(PaintCommand::PushTransform {
            transform: parent.then(child),
        });
        fresh.extend_from(&fixture);
        fresh.push(PaintCommand::PopTransform);
        assert!(actual == render(&mut reference, &fresh, 1.));
        let after = gpu.counters();
        assert_eq!(after.slot_table_frames - before.slot_table_frames, 1);
        assert_eq!(
            after.slot_table_upload_bytes - before.slot_table_upload_bytes,
            64
        );
        assert_eq!(after.buffer_upload_bytes, before.buffer_upload_bytes);
    }
    // Clock held before start: a changing parent still composes with the
    // current child position, not the animation target.
    let start = incular_core::time::Instant::now() + std::time::Duration::from_secs(60);
    let child = Transform::from_coefficients([-1., 0., 0., 1., 128., 0.]);
    assert!(tree.animate_transform(
        inner,
        Transform::translation(Offset::new(10., 12.)).then(child),
        incular_rendering::SlotTiming::linear(start, std::time::Duration::from_secs(1))
    ));
    let before = gpu.counters();
    let parent = Transform::from_coefficients([0.75, 0., 0.25, 0.75, 15., 25.]);
    tree.update_transform(outer, parent);
    let actual = render(&mut gpu, &tree.flatten(), 1.);
    let mut fresh = background.clone();
    fresh.push(PaintCommand::PushTransform {
        transform: parent.then(child),
    });
    fresh.extend_from(&fixture);
    fresh.push(PaintCommand::PopTransform);
    assert!(actual == render(&mut reference, &fresh, 1.));
    assert_eq!(
        gpu.counters().slot_table_frames,
        before.slot_table_frames + 1
    );
    assert_eq!(
        gpu.counters().buffer_upload_bytes,
        before.buffer_upload_bytes
    );
}
