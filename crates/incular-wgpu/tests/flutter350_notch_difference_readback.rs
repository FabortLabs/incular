//! Read back the curved cutout through the normal retained WGPU path renderer.
#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{Canvas, CornerRadii, FillRule, LayerTree, Path, PathOperation, Stroke};
use incular_wgpu::WgpuRenderer;
use std::sync::Arc;

fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_origin_size(Offset::new(x, y), Size::new(w, h))
}

#[test]
fn a_curved_difference_has_a_real_notch_and_hole_without_internal_strokes() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for notch readback: {error}");
            return;
        }
        Err(error) => panic!("Required WGPU renderer unavailable: {error}"),
    };
    let mut host = Path::builder();
    host.rounded_rect(rect(10., 10., 100., 60.), CornerRadii::uniform(4.));
    let mut guest = Path::builder();
    guest
        .rounded_rect(rect(34., -10., 32., 32.), CornerRadii::uniform(16.))
        .rounded_rect(rect(70., 34., 24., 24.), CornerRadii::uniform(12.));
    let shape =
        Arc::new(Path::combine(PathOperation::Difference, &host.build(), &guest.build()).unwrap());
    let bounds = rect(0., 0., 120., 80.);
    let read = |renderer: &mut WgpuRenderer, commands| {
        let mut scene = LayerTree::new();
        let root = scene.create_transform(Transform::IDENTITY);
        scene.set_root(root);
        let picture = scene.create_picture(commands, bounds);
        scene.set_children(root, vec![picture]);
        let capture = scene
            .record_offset_layer_for_image(root, bounds, 1.)
            .unwrap();
        renderer.capture_layer_image(&capture).unwrap()
    };
    let mut fill = Canvas::default();
    fill.fill_path(shape.clone(), Color::WHITE, FillRule::NonZero);
    let pixels = read(&mut renderer, fill.finish());
    let alpha = |x: usize, y: usize| pixels.rgba8[(y * 120 + x) * 4 + 3];
    assert_eq!([alpha(50, 5), alpha(50, 12), alpha(82, 46)], [0; 3]);
    assert_eq!([alpha(50, 25), alpha(30, 12), alpha(65, 46)], [255; 3]);

    let mut outline = Canvas::default();
    outline.stroke_path(
        shape,
        Color::WHITE,
        Stroke {
            width: 2.,
            ..Stroke::default()
        },
    );
    let pixels = read(&mut renderer, outline.finish());
    let alpha = |x: usize, y: usize| pixels.rgba8[(y * 120 + x) * 4 + 3];
    assert!(alpha(50, 22) > 100, "the real cutout boundary is stroked");
    for y in 29..58 {
        for x in 22..63 {
            assert_eq!(alpha(x, y), 0, "no synthetic edge at {x}, {y}");
        }
    }
}

#[test]
fn disjoint_cut_normalizes_subject_before_wgpu_strokes_its_outline() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for path readback: {error}");
            return;
        }
        Err(error) => panic!("Required WGPU renderer unavailable: {error}"),
    };
    let mut subject = Path::builder();
    for (left, right) in [(4., 32.), (20., 48.)] {
        subject
            .move_to(Offset::new(left, 4.))
            .line_to(Offset::new(right, 4.))
            .line_to(Offset::new(right, 28.))
            .line_to(Offset::new(left, 28.))
            .close();
    }
    let mut clip = Path::builder();
    clip.move_to(Offset::new(52., 4.))
        .line_to(Offset::new(60., 4.))
        .line_to(Offset::new(60., 28.))
        .line_to(Offset::new(52., 28.))
        .close();
    let combined = Arc::new(
        Path::combine(PathOperation::Difference, &subject.build(), &clip.build()).unwrap(),
    );
    let bounds = rect(0., 0., 64., 32.);
    let mut canvas = Canvas::default();
    canvas.stroke_path(
        combined,
        Color::WHITE,
        Stroke {
            width: 2.,
            ..Stroke::default()
        },
    );

    let mut scene = LayerTree::new();
    let root = scene.create_transform(Transform::IDENTITY);
    scene.set_root(root);
    let picture = scene.create_picture(canvas.finish(), bounds);
    scene.set_children(root, vec![picture]);
    let capture = scene
        .record_offset_layer_for_image(root, bounds, 1.)
        .unwrap();
    let pixels = renderer.capture_layer_image(&capture).unwrap();
    let alpha = |x: usize, y: usize| pixels.rgba8[(y * 64 + x) * 4 + 3];
    assert_eq!(alpha(4, 16), 255);
    assert_eq!([alpha(20, 16), alpha(32, 16), alpha(52, 16)], [0; 3]);
}
