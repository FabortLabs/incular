#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{
    Brush, Canvas, CornerRadii, FillRule, GradientStops, LayerTree, LinearGradient, Paint, Path,
    RRect, RadialGradient, SweepGradient,
};
use incular_wgpu::{CapturedFrame, WgpuRenderer};
use std::sync::Arc;

fn read(renderer: &mut WgpuRenderer, shape: usize, brush: Brush, offset: Offset) -> CapturedFrame {
    let mut canvas = Canvas::default();
    let paint = Paint::new().brush(brush);
    let rect = Rect::from_origin_size(Offset::new(10., 10.), Size::new(21., 20.));
    canvas.save_transform(Transform::translation(offset));
    match shape {
        0 => {
            let mut path = Path::builder();
            path.rounded_rect(rect, CornerRadii::uniform(4.));
            canvas.draw_path(Arc::new(path.build()), &paint, FillRule::NonZero);
        }
        1 => canvas.draw_rect(rect, &paint),
        _ => canvas.draw_rrect(RRect::uniform(rect, 4.), &paint),
    }
    canvas.restore();
    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(44., 40.));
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

fn alpha_sample(frame: &CapturedFrame, x: u32, y: u32) -> [u8; 4] {
    let at = ((y * frame.width + x) * 4) as usize;
    frame.rgba8[at..at + 4].try_into().unwrap()
}

#[test]
fn analytic_canvas_shapes_use_canvas_space_shader_coordinates() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No WGPU renderer for Canvas gradient origin readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let stops = GradientStops::even(&[Color::BLACK, Color::WHITE]);
    let linear = Brush::from(LinearGradient::new(
        Offset::new(10., 0.),
        Offset::new(31., 0.),
        stops.clone(),
    ));
    let mut radial = RadialGradient::new(Offset::new(20.5, 20.), 12., stops.clone());
    radial.focal = Some(Offset::new(14., 17.));
    let sweep = Brush::from(SweepGradient::new(Offset::new(20.5, 20.), 0., stops));
    for offset in [Offset::ZERO, Offset::new(3., 2.)] {
        for brush in [linear.clone(), Brush::from(radial.clone()), sweep.clone()] {
            let path = read(&mut renderer, 0, brush.clone(), offset);
            let rect = read(&mut renderer, 1, brush.clone(), offset);
            let round = read(&mut renderer, 2, brush.clone(), offset);
            for (x, y) in [
                (11, 18),
                (15, 18),
                (20, 18),
                (25, 18),
                (29, 18),
                (18, 25),
                (20, 27),
            ] {
                let (x, y) = (x + offset.x as u32, y + offset.y as u32);
                let expected = alpha_sample(&path, x, y);
                for variant in [&rect, &round] {
                    let actual = alpha_sample(variant, x, y);
                    for (a, b) in actual.into_iter().zip(expected) {
                        assert!(
                            a.abs_diff(b) <= 1,
                            "{brush:?}: {x},{y} {actual:?} vs {expected:?}"
                        );
                    }
                }
            }
        }
    }
    let rect = read(&mut renderer, 1, linear, Offset::ZERO);
    for x in [10_u8, 15, 20, 25, 30] {
        let exact = 255. * (f32::from(x) + 0.5 - 10.) / 21.;
        let [r, g, b, a] = alpha_sample(&rect, x.into(), 15);
        // Halfway between two bytes, a driver may store either.
        assert!((f32::from(r) - exact).abs() <= 0.6, "{x}: {r} vs {exact}");
        assert_eq!([g, b, a], [r, r, 255]);
    }
}
