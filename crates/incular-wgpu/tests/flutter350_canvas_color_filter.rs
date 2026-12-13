#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{
    BlendMode, Canvas, ColorFilter, FillRule, LayerTree, Paint, Path, PointMode, RRect,
};
use incular_wgpu::{CapturedFrame, WgpuRenderer};
use std::sync::Arc;

fn capture(
    renderer: &mut WgpuRenderer,
    kind: usize,
    color: Color,
    filter: ColorFilter,
) -> CapturedFrame {
    let paint = Paint::new()
        .brush(color)
        .stroke_width(6.)
        .color_filter(Some(filter));
    let rect = Rect::from_origin_size(Offset::new(10.5, 10.), Size::new(20., 20.));
    let mut canvas = Canvas::default();
    match kind {
        0 => {
            let mut path = Path::builder();
            path.add_rect(rect);
            canvas.draw_path(Arc::new(path.build()), &paint, FillRule::NonZero);
        }
        1 => canvas.draw_rect(rect, &paint),
        2 => canvas.draw_rrect(RRect::uniform(rect, 5.), &paint),
        3 => canvas.draw_oval(rect, &paint),
        4 => canvas.draw_line(Offset::new(10., 15.), Offset::new(30., 15.), &paint),
        5 => canvas.draw_points(PointMode::Points, &[Offset::new(15., 15.)], &paint),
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

fn rgba(frame: &CapturedFrame, x: u32, y: u32) -> [u8; 4] {
    let at = ((y * frame.width + x) * 4) as usize;
    frame.rgba8[at..at + 4].try_into().unwrap()
}

#[test]
fn solid_paint_filters_precede_coverage_on_actual_wgpu_draws() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No WGPU renderer for solid paint filter readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let swap = ColorFilter::matrix([
        0., 0., 1., 0., 0., 0., 1., 0., 0., 0., 1., 0., 0., 0., 0., 0., 0., 0., 1., 0.,
    ]);
    let opaque = ColorFilter::matrix([
        1., 0., 0., 0., 0., 0., 1., 0., 0., 0., 0., 0., 1., 0., 0., 0., 0., 0., 0., 1.,
    ]);
    for kind in 0..6 {
        let frame = capture(&mut renderer, kind, Color::rgba(48, 96, 144, 255), swap);
        assert_eq!(rgba(&frame, 15, 15), [144, 96, 48, 255], "{kind}");
        assert_eq!(rgba(&frame, 0, 0), [0; 4], "{kind}");
    }
    let made_opaque = capture(&mut renderer, 1, Color::rgba(255, 0, 0, 0), opaque);
    assert_eq!(rgba(&made_opaque, 15, 15), [0, 0, 0, 255]);
    assert_eq!(rgba(&made_opaque, 10, 15), [0, 0, 0, 128]);
    assert_eq!(rgba(&made_opaque, 9, 15), [0; 4]);
    let semi = capture(
        &mut renderer,
        0,
        Color::rgba(48, 96, 144, 128),
        ColorFilter::blend(Color::rgba(32, 224, 64, 255), BlendMode::SrcIn),
    );
    assert_eq!(rgba(&semi, 15, 15), [32, 223, 64, 128]);
    let gamma = capture(
        &mut renderer,
        0,
        Color::rgba(128, 128, 128, 255),
        ColorFilter::srgb_to_linear_gamma(),
    );
    assert_eq!(rgba(&gamma, 15, 15), [55, 55, 55, 255]);
}
