//! Compare the same contour through the real square-fill and convex-path shaders.
#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use std::{path::PathBuf, sync::Arc};

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{Canvas, FillRule, LayerTree, Paint, Path};
use incular_wgpu::{CapturedFrame, WgpuRenderer};

fn headless() -> Option<WgpuRenderer> {
    Some(match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for rotated coverage readback: {error}");
            return None;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    })
}

fn capture(renderer: &mut WgpuRenderer, canvas: Canvas) -> CapturedFrame {
    let frame = Rect::from_origin_size(Offset::ZERO, Size::new(192., 192.));
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let picture = tree.create_picture(canvas.finish(), frame);
    tree.set_children(root, vec![picture]);
    tree.set_root(root);
    let scene = tree.record_offset_layer_for_image(root, frame, 1.).unwrap();
    renderer.capture_layer_image(&scene).unwrap()
}

#[test]
fn rotated_rectangles_and_identical_convex_paths_match_pinned_pixels() {
    let output = std::env::var_os("INCULAR_AFFINE_SCAN_CAPTURE").map(PathBuf::from);
    let Some(mut renderer) = headless() else {
        return;
    };
    let rect = Rect::from_origin_size(Offset::new(-50., -50.), Size::new(100., 100.));
    let paint = Paint::new().brush(Color::rgba(255, 0, 0, 255));
    let mut path = Path::builder();
    path.move_to(Offset::new(-50., -50.))
        .line_to(Offset::new(50., -50.))
        .line_to(Offset::new(50., 50.))
        .line_to(Offset::new(-50., 50.))
        .close();
    let path = Arc::new(path.build());

    macro_rules! fixture {
        ($name:literal) => {
            include_bytes!(concat!(
                "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/rotated-fill/",
                $name,
                ".png",
            ))
        };
    }
    let cases: [(&str, f32, f32, f32, &[u8]); 4] = [
        ("original", 1., 0., 0., fixture!("original")),
        ("quarter", 1., 0.25, 0.5, fixture!("quarter")),
        ("reverse", -1., 0.5, 0.25, fixture!("reverse")),
        ("shallow", 0.3, 0.75, 0.25, fixture!("shallow")),
    ];
    for (name, angle, dx, dy, png) in cases {
        let reference = incular_image::ImageHandle::embedded(png).unwrap();
        let decoded = reference.decoded();
        let expected = decoded.pixels();
        for explicit_path in [false, true] {
            let mut canvas = Canvas::default();
            canvas.save_transform(
                Transform::translation(Offset::new(96. + dx, 96. + dy))
                    .then(Transform::rotation(angle)),
            );
            if explicit_path {
                canvas.draw_path(path.clone(), &paint, FillRule::NonZero);
            } else {
                canvas.draw_rect(rect, &paint);
            }
            canvas.restore();
            let shot = capture(&mut renderer, canvas);
            assert_eq!((shot.width, shot.height), (192, 192));
            assert_eq!(shot.rgba8[3], 0);
            assert_eq!(shot.rgba8[4 * (96 * 192 + 96) + 3], 255);
            let kind = if explicit_path { "path" } else { "rect" };
            if let Some(output) = &output {
                std::fs::write(output.join(format!("wgpu.{name}.{kind}.rgba")), &shot.rgba8)
                    .unwrap();
            }
            assert_eq!(shot.rgba8.len(), expected.len());
            if let Some((i, (actual, expected))) = shot
                .rgba8
                .as_chunks::<4>()
                .0
                .iter()
                .zip(expected.as_chunks::<4>().0.iter())
                .enumerate()
                .find(|(_, (actual, expected))| actual != expected)
            {
                panic!(
                    "{name} {kind} at ({}, {}): {actual:?} != {expected:?}",
                    i % 192,
                    i / 192
                );
            }
        }
    }
}

#[test]
fn adjacent_rotated_canvas_fills_share_one_draw_and_keep_painter_order() {
    let Some(mut renderer) = headless() else {
        return;
    };
    let mut canvas = Canvas::default();
    canvas.save_transform(
        Transform::translation(Offset::new(96., 96.)).then(Transform::rotation(1.)),
    );
    for (half, color) in [
        (50., Color::rgba(255, 0, 0, 255)),
        (40., Color::rgba(0, 0, 255, 255)),
        (30., Color::rgba(0, 255, 0, 255)),
    ] {
        canvas.draw_rect(
            Rect::from_origin_size(Offset::new(-half, -half), Size::new(2. * half, 2. * half)),
            &Paint::new().brush(color),
        );
    }
    canvas.restore();
    let before = renderer.counters().path_draw_calls;
    let shot = capture(&mut renderer, canvas);
    assert_eq!(renderer.counters().path_draw_calls - before, 1);
    let pixel = |x: usize, y: usize| {
        let i = (y * 192 + x) * 4;
        &shot.rgba8[i..i + 4]
    };
    assert_eq!(pixel(96, 96), [0, 255, 0, 255]);
    assert_eq!(pixel(115, 126), [0, 0, 255, 255]);
    assert_eq!(pixel(121, 135), [255, 0, 0, 255]);
}

#[test]
fn a_rotated_hard_clip_masks_both_canvas_fill_routes_identically() {
    let Some(mut renderer) = headless() else {
        return;
    };
    let shape = Rect::from_origin_size(Offset::new(-50., -50.), Size::new(100., 100.));
    let clip = Rect::from_origin_size(Offset::new(-15., -60.), Size::new(55., 120.));
    let placement = Transform::translation(Offset::new(96., 96.)).then(Transform::rotation(1.));
    let render = |renderer: &mut WgpuRenderer, explicit_path: bool| {
        let paint = Paint::new().brush(Color::rgba(255, 0, 0, 255));
        let mut canvas = Canvas::default();
        canvas.save_transform(placement);
        canvas.save_clip(clip);
        if explicit_path {
            let mut path = Path::builder();
            path.add_rect(shape);
            canvas.draw_path(Arc::new(path.build()), &paint, FillRule::NonZero);
        } else {
            canvas.draw_rect(shape, &paint);
        }
        canvas.restore();
        canvas.restore();
        capture(renderer, canvas)
    };
    let rect = render(&mut renderer, false);
    let path = render(&mut renderer, true);
    assert_eq!(rect.rgba8, path.rgba8);

    // The independent pinned frame has no clip. A stencil must either
    // preserve its exact coverage or reject the pixel, never multiply it
    // by another antialiasing ramp. Avoid ties in the hard stencil.
    let reference = incular_image::ImageHandle::embedded(include_bytes!(
        "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/rotated-fill/original.png"
    ))
    .unwrap();
    let reference = reference.decoded();
    let mut kept_nonempty = 0;
    let mut removed_nonempty = 0;
    let mut kept_fractional = 0;
    let inverse = placement.inverse().unwrap();
    for (i, (actual, original)) in rect
        .rgba8
        .as_chunks::<4>()
        .0
        .iter()
        .zip(reference.pixels().as_chunks::<4>().0.iter())
        .enumerate()
    {
        let (x, y) = (i % 192, i / 192);
        let pos = inverse.transform_point(Offset::new(x as f32 + 0.5, y as f32 + 0.5));
        if [pos.x + 15., 40. - pos.x, pos.y + 60., 60. - pos.y]
            .into_iter()
            .any(|distance| distance.abs() < 0.02)
        {
            continue;
        }
        let admitted = clip.contains(pos);
        let expected = if admitted { original } else { &[0; 4] };
        assert_eq!(actual, expected, "stencil at ({x}, {y}), local {pos:?}");
        match (admitted, original[3]) {
            (true, 255) => kept_nonempty += 1,
            (true, 1..=254) => kept_fractional += 1,
            (false, 1..=255) => removed_nonempty += 1,
            _ => {}
        }
    }
    assert!(kept_nonempty > 5000 && removed_nonempty > 4000 && kept_fractional > 100);
}
