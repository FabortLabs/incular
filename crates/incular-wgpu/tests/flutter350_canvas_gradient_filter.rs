#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{
    Brush, Canvas, ColorFilter, FillRule, GradientStops, LayerTree, LinearGradient, Paint, Path,
    RRect,
};
use incular_wgpu::{CapturedFrame, WgpuRenderer};
use std::sync::Arc;

fn read(
    renderer: &mut WgpuRenderer,
    kind: usize,
    brush: Brush,
    filter: Option<ColorFilter>,
) -> CapturedFrame {
    let mut canvas = Canvas::default();
    let rect = Rect::from_origin_size(Offset::new(10., 10.), Size::new(21., 20.));
    let paint = Paint::new()
        .brush(brush)
        .stroke_width(8.)
        .color_filter(filter);
    match kind {
        0 => canvas.draw_rect(rect, &paint),
        1 => {
            let mut path = Path::builder();
            path.add_rect(rect);
            canvas.draw_path(Arc::new(path.build()), &paint, FillRule::NonZero);
        }
        2 => canvas.draw_rrect(RRect::uniform(rect, 4.), &paint),
        3 => canvas.draw_line(Offset::new(10., 15.), Offset::new(31., 15.), &paint),
        4 => {
            let mut path = Path::builder();
            path.move_to(Offset::new(8., 8.))
                .line_to(Offset::new(24., 8.))
                .line_to(Offset::new(8., 24.))
                .close();
            canvas.draw_path(Arc::new(path.build()), &paint, FillRule::NonZero);
        }
        _ => unreachable!(),
    }
    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(40., 40.));
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let picture = tree.create_picture(canvas.finish(), bounds);
    tree.set_children(root, vec![picture]);
    tree.set_root(root);
    let scene = tree
        .record_offset_layer_for_image(root, bounds, 1.)
        .unwrap();
    renderer.capture_layer_image(&scene).unwrap()
}

fn sample(frame: &CapturedFrame, x: u32, y: u32) -> [u8; 4] {
    let start = ((y * frame.width + x) * 4) as usize;
    frame.rgba8[start..start + 4].try_into().unwrap()
}

fn headless() -> Option<WgpuRenderer> {
    Some(match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No WGPU renderer for shader source filtering: {error}");
            return None;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    })
}

#[test]
fn gradient_filter_uses_the_interpolated_sample_and_not_the_stops() {
    let Some(mut renderer) = headless() else {
        return;
    };
    let stops = GradientStops::even(&[Color::BLACK, Color::WHITE]);
    let gradient = Brush::LinearGradient(LinearGradient::new(
        Offset::new(10., 0.),
        Offset::new(31., 0.),
        stops,
    ));
    let clamp = ColorFilter::matrix([
        2.,
        0.,
        0.,
        0.,
        -128. / 255.,
        0.,
        2.,
        0.,
        0.,
        -128. / 255.,
        0.,
        0.,
        2.,
        0.,
        -128. / 255.,
        0.,
        0.,
        0.,
        1.,
        0.,
    ]);
    for (filter, expected) in [
        (None, [0, 6, 67, 128, 188, 249, 0]),
        (
            Some(ColorFilter::srgb_to_linear_gamma()),
            [0, 1, 14, 55, 128, 241, 0],
        ),
        (Some(clamp), [0, 0, 5, 127, 248, 255, 0]),
    ] {
        for kind in 0..4 {
            let frame = read(&mut renderer, kind, gradient.clone(), filter);
            for (x, wanted) in [5, 10, 15, 20, 25, 30, 33].into_iter().zip(expected) {
                let actual = sample(&frame, x, 15);
                assert_eq!(
                    actual[3],
                    if (10..31).contains(&x) { 255 } else { 0 },
                    "shape {kind}, filter {filter:?}, x={x}"
                );
                for &channel in &actual[..3] {
                    assert!(
                        channel.abs_diff(wanted) <= 1,
                        "shape {kind}, filter {filter:?}, x={x}: {actual:?} vs {wanted}"
                    );
                }
            }
        }
    }
}

#[test]
fn a_shader_filter_that_adds_alpha_does_not_paint_its_bounding_box() {
    let Some(mut renderer) = headless() else {
        return;
    };
    let stops = GradientStops::even(&[Color::rgba(255, 0, 0, 0), Color::rgba(0, 0, 255, 0)]);
    let gradient = Brush::LinearGradient(LinearGradient::new(
        Offset::new(8., 0.),
        Offset::new(24., 0.),
        stops,
    ));
    let opaque = ColorFilter::matrix([
        1., 0., 0., 0., 0., 0., 1., 0., 0., 0., 0., 0., 1., 0., 0., 0., 0., 0., 0., 1.,
    ]);
    let frame = read(&mut renderer, 4, gradient, Some(opaque));
    assert_eq!(sample(&frame, 11, 11), [0, 0, 0, 255]);
    assert_eq!(sample(&frame, 22, 22), [0; 4]);
    assert_eq!(sample(&frame, 2, 2), [0; 4]);
    assert!(sample(&frame, 15, 16)[3].abs_diff(128) <= 2);
}
