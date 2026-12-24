#![cfg(target_os = "linux")]

use std::sync::Arc;

use incular_config::Constraints;
use incular_core::{Color, Offset, Rect, Size};
use incular_rendering::{BlendMode, Canvas, FillRule, Paint, Path};
use incular_wgpu::WgpuRenderer;
use incular_widgets::{CustomPaint, RepaintBoundary, internal::WidgetTree};

const SIZE: Size = Size {
    width: 16.,
    height: 16.,
};
const INK: Color = Color::rgba(19, 157, 225, 255);

fn renderer() -> Option<WgpuRenderer> {
    match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => Some(renderer),
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for Canvas vector readback: {error}");
            None
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    }
}

#[test]
fn canvas_vector_antialias_is_retained_per_draw() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let outer = Rect::from_origin_size(Offset::new(1.25, 2.25), Size::new(8., 8.));
    let hole = Rect::from_origin_size(Offset::new(3.25, 4.25), Size::new(4., 4.));
    let mut path = Path::builder();
    path.add_rect(outer).add_rect(hole);
    let path = Arc::new(path.build());
    #[derive(Clone, Copy, Debug)]
    enum Shape {
        HoledPath,
        Line,
        Rectangle,
    }
    for (shape, blend) in [Shape::HoledPath, Shape::Line, Shape::Rectangle]
        .into_iter()
        .flat_map(|shape| [BlendMode::SrcOver, BlendMode::Src].map(|blend| (shape, blend)))
    {
        let scene = |antialias| {
            let mut canvas = Canvas::default();
            let paint = Paint::new().color(INK).blend_mode(blend).stroke_width(2.);
            let paint = match antialias {
                None => paint,
                Some(enabled) => paint.anti_alias(enabled),
            };
            match shape {
                Shape::Line => {
                    canvas.draw_line(Offset::new(2.25, 5.25), Offset::new(10.25, 5.25), &paint)
                }
                Shape::HoledPath => canvas.draw_path(path.clone(), &paint, FillRule::EvenOdd),
                Shape::Rectangle => canvas.draw_rect(outer, &paint),
            }
            RepaintBoundary::new(CustomPaint::new(SIZE, canvas.finish())).into()
        };
        let mut tree = WidgetTree::new();
        let node = tree.mount(scene(None)).unwrap();
        let mut capture = |tree: &mut WidgetTree| {
            tree.layout(Constraints::tight(SIZE)).unwrap();
            let _ = tree.paint();
            let layer = tree.record_repaint_boundary_for_image(node, 1.).unwrap();
            let image = renderer.capture_layer_image(&layer).unwrap();
            assert_eq!((image.width, image.height), (16, 16));
            image.rgba8
        };
        let ordinary = capture(&mut tree);
        let fringe = if matches!(shape, Shape::Line) {
            (2, 4)
        } else {
            (1, 2)
        };
        let alpha = ordinary[(fringe.1 * 16 + fringe.0) * 4 + 3];
        assert!(alpha > 0 && alpha < 255, "default AA: {alpha}");
        tree.update(node, scene(Some(false))).unwrap();
        let hard = capture(&mut tree);
        for (i, actual) in hard.as_chunks::<4>().0.iter().enumerate() {
            let x = i % 16;
            let y = i / 16;
            let at = Offset::new(x as f32 + 0.5, y as f32 + 0.5);
            let inside = match shape {
                Shape::Line => (2..10).contains(&x) && (4..6).contains(&y),
                Shape::HoledPath => outer.contains(at) && !hole.contains(at),
                Shape::Rectangle => outer.contains(at),
            };
            assert_eq!(
                *actual,
                if inside { [19, 157, 225, 255] } else { [0; 4] },
                "shape={shape:?}, blend={blend:?}, ({x}, {y})"
            );
        }
        tree.update(node, scene(Some(true))).unwrap();
        assert_eq!(capture(&mut tree), ordinary, "restoring AA");
    }
}

#[test]
fn hard_vector_device_ties_take_the_higher_coordinate() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let mut mismatches = Vec::new();
    for scale in [1., 2.] {
        let size = Size::new(16. / scale, 16. / scale);
        for phase in [0.25, 0.5, 0.75] {
            let rect = |x, y, extent| {
                Rect::from_origin_size(
                    Offset::new((x + phase) / scale, (y + phase) / scale),
                    Size::new(extent / scale, extent / scale),
                )
            };
            let outer = rect(2., 3., 8.);
            let hole = rect(4., 5., 4.);
            for shape in ["rect", "path", "line"] {
                let mut canvas = Canvas::default();
                let paint = Paint::new().color(INK).anti_alias(false);
                match shape {
                    "rect" => canvas.draw_rect(outer, &paint),
                    "path" => {
                        let mut path = Path::builder();
                        path.add_rect(outer).add_rect(hole);
                        canvas.draw_path(Arc::new(path.build()), &paint, FillRule::EvenOdd);
                    }
                    "line" => {
                        let y = (6. + phase) / scale;
                        canvas.draw_line(
                            Offset::new(outer.origin.x, y),
                            Offset::new(outer.origin.x + outer.size.width, y),
                            &paint.stroke_width(2. / scale),
                        );
                    }
                    _ => unreachable!(),
                }
                let mut tree = WidgetTree::new();
                let node = tree
                    .mount(RepaintBoundary::new(CustomPaint::new(size, canvas.finish())).into())
                    .unwrap();
                tree.layout(Constraints::tight(size)).unwrap();
                let _ = tree.paint();
                let layer = tree
                    .record_repaint_boundary_for_image(node, f64::from(scale))
                    .unwrap();
                let image = renderer.capture_layer_image(&layer).unwrap();
                assert_eq!((image.width, image.height), (16, 16));
                let shift = usize::from(phase >= 0.5);
                let expected = |x, y| {
                    let inside = (2 + shift..10 + shift).contains(&x)
                        && if shape == "line" {
                            (5 + shift..7 + shift).contains(&y)
                        } else {
                            (3 + shift..11 + shift).contains(&y)
                                && (shape != "path"
                                    || !(4 + shift..8 + shift).contains(&x)
                                    || !(5 + shift..9 + shift).contains(&y))
                        };
                    if inside { [19, 157, 225, 255] } else { [0; 4] }
                };
                if let Some((i, pixel)) = image
                    .rgba8
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .enumerate()
                    .find(|(i, pixel)| **pixel != expected(i % 16, i / 16))
                {
                    let (x, y) = (i % 16, i / 16);
                    mismatches.push((scale, phase, shape, x, y, pixel[3], expected(x, y)[3]));
                }
            }
        }
    }
    assert!(
        mismatches.is_empty(),
        "(scale, phase, shape, x, y, actual, expected): {mismatches:?}"
    );
}
