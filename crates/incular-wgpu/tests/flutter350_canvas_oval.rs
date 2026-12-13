#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{Canvas, LayerTree, Paint, PaintStyle};
use incular_wgpu::{CapturedFrame, WgpuRenderer};

fn capture(
    renderer: &mut WgpuRenderer,
    width: f32,
    height: f32,
    style: PaintStyle,
    circle: Option<f32>,
) -> CapturedFrame {
    let mut canvas = Canvas::default();
    let paint = Paint::new()
        .brush(Color::WHITE)
        .style(style)
        .stroke_width(4.);
    if let Some(radius) = circle {
        canvas.draw_circle(Offset::new(26., 22.), radius, &paint);
    } else {
        let (x, y) = (26. - width * 0.5, 22. - height * 0.5);
        canvas.draw_oval(
            Rect {
                origin: Offset::new(x, y),
                size: Size { width, height },
            },
            &paint,
        );
    }
    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(54., 46.));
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

fn alpha(frame: &CapturedFrame, (x, y): (u32, u32)) -> u8 {
    frame.rgba8[((y * frame.width + x) * 4 + 3) as usize]
}

#[test]
fn oval_and_circle_paint_handle_reflections_and_collapsed_axes() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No WGPU renderer for oval readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let fill = PaintStyle::Fill;
    let stroke = PaintStyle::Stroke;
    for style in [fill, stroke] {
        let oval = capture(&mut renderer, 34., 24., style, None);
        let reflected = capture(&mut renderer, -34., 24., style, None);
        assert_eq!(oval.rgba8, reflected.rgba8);
        let circle = capture(&mut renderer, 0., 0., style, Some(12.));
        let same = capture(&mut renderer, 24., 24., style, None);
        assert_eq!(circle.rgba8, same.rgba8);
        for (frame, inside, outside) in if style == fill {
            [
                (
                    oval,
                    &[(26, 22), (12, 22), (26, 13)][..],
                    &[(8, 22), (10, 13), (26, 9)][..],
                ),
                (
                    circle,
                    &[(26, 22), (16, 22), (26, 13)][..],
                    &[(12, 22), (42, 22), (26, 9)][..],
                ),
            ]
        } else {
            [
                (
                    oval,
                    &[(8, 22), (10, 22), (26, 9)][..],
                    &[(26, 22), (16, 22), (26, 13)][..],
                ),
                (
                    circle,
                    &[(12, 22), (26, 9), (26, 11)][..],
                    &[(26, 22), (42, 22), (26, 13)][..],
                ),
            ]
        } {
            for &p in inside {
                assert!(
                    alpha(&frame, p) >= 180,
                    "{style:?} {p:?}: {}",
                    alpha(&frame, p)
                );
            }
            for &p in outside {
                assert!(
                    alpha(&frame, p) <= 20,
                    "{style:?} {p:?}: {}",
                    alpha(&frame, p)
                );
            }
        }
        for (width, height, radius) in [(0., 0., None), (0., 0., Some(0.)), (0., 0., Some(-12.))] {
            let blank = capture(&mut renderer, width, height, style, radius);
            assert!(blank.rgba8.as_chunks::<4>().0.iter().all(|p| p[3] == 0));
        }
    }
    for (w, h) in [(34., 0.), (0., 24.)] {
        let flat = capture(&mut renderer, w, h, fill, None);
        assert!(flat.rgba8.as_chunks::<4>().0.iter().all(|p| p[3] == 0));
        let line = capture(&mut renderer, w, h, stroke, None);
        assert_eq!(alpha(&line, (26, 22)), 255);
        assert_eq!(
            line.rgba8
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|p| p[3] != 0)
                .count(),
            ((w + h) * 4.) as usize
        );
    }
}
