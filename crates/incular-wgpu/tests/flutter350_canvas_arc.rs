#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{Canvas, LayerTree, Paint, PaintStyle};
use incular_wgpu::{CapturedFrame, WgpuRenderer};
use std::f32::consts::{FRAC_PI_2, TAU};

fn capture(
    renderer: &mut WgpuRenderer,
    style: PaintStyle,
    angle: f32,
    sweep: f32,
    center: bool,
    width: f32,
) -> CapturedFrame {
    let mut canvas = Canvas::default();
    canvas.draw_arc(
        Rect::from_origin_size(Offset::new(12., 16.), Size::new(40., 24.)),
        angle,
        sweep,
        center,
        &Paint::new()
            .brush(Color::WHITE)
            .style(style)
            .stroke_width(width),
    );
    let mut tree = LayerTree::new();
    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(64., 56.));
    let root = tree.create_transform(Transform::IDENTITY);
    let picture = tree.create_picture(canvas.finish(), bounds);
    tree.set_children(root, vec![picture]);
    tree.set_root(root);
    let scene = tree
        .record_offset_layer_for_image(root, bounds, 1.)
        .unwrap();
    renderer.capture_layer_image(&scene).unwrap()
}

fn alpha(frame: &CapturedFrame, (x, y): (u32, u32)) -> u8 {
    frame.rgba8[((y * frame.width + x) * 4 + 3) as usize]
}

#[test]
fn pinned_canvas_arc_samples_match_on_the_wgpu_renderer() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for Canvas arc coverage: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let fill = PaintStyle::Fill;
    let stroke = PaintStyle::Stroke;
    let cases = [
        (
            fill,
            0.,
            FRAC_PI_2,
            false,
            2.,
            &[(49, 31), (45, 34)][..],
            &[(42, 28), (32, 34), (39, 32), (44, 20)][..],
        ),
        (
            fill,
            0.,
            FRAC_PI_2,
            true,
            2.,
            &[(49, 31), (45, 34), (39, 32), (40, 30)],
            &[(44, 20), (28, 27)],
        ),
        (
            stroke,
            0.,
            FRAC_PI_2,
            false,
            2.,
            &[(51, 29)],
            &[(42, 28), (32, 34), (40, 30), (47, 28)],
        ),
        (
            stroke,
            0.,
            FRAC_PI_2,
            true,
            2.,
            &[(42, 28), (32, 34), (47, 28), (51, 29)],
            &[(45, 34), (40, 30), (44, 20)],
        ),
        (
            stroke,
            0.,
            TAU,
            false,
            2.,
            &[(12, 28), (32, 16), (32, 39), (51, 28)],
            &[(32, 28), (42, 28), (32, 34)],
        ),
        (
            stroke,
            0.,
            TAU,
            true,
            2.,
            &[(42, 28), (12, 28), (32, 16), (32, 39), (51, 28)],
            &[(32, 34), (39, 32)],
        ),
        (fill, 0., 0., true, 2., &[], &[(32, 28), (42, 28), (51, 28)]),
        (
            stroke,
            0.,
            0.,
            true,
            2.,
            &[],
            &[(32, 28), (42, 28), (51, 28)],
        ),
        (
            stroke,
            0.,
            FRAC_PI_2,
            false,
            45.,
            &[(42, 30), (49, 31), (45, 34), (39, 32)],
            &[(44, 20), (28, 27)],
        ),
    ];
    for (index, (style, angle, sweep, center, width, inside, outside)) in
        cases.into_iter().enumerate()
    {
        let frame = capture(&mut renderer, style, angle, sweep, center, width);
        for &point in inside {
            assert!(
                alpha(&frame, point) >= 180,
                "case {index}, {point:?}: {}",
                alpha(&frame, point)
            );
        }
        for &point in outside {
            assert!(
                alpha(&frame, point) <= 20,
                "case {index}, {point:?}: {}",
                alpha(&frame, point)
            );
        }
        if sweep == 0. {
            assert!(frame.rgba8.as_chunks::<4>().0.iter().all(|px| px[3] == 0));
        }
    }
}
