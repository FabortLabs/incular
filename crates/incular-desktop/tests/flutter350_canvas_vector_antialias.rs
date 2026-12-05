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

#[test]
fn canvas_vector_antialias_is_retained_per_draw() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for Canvas vector readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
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
        for (i, actual) in hard.chunks_exact(4).enumerate() {
            let x = i % 16;
            let y = i / 16;
            let at = Offset::new(x as f32 + 0.5, y as f32 + 0.5);
            let inside = match shape {
                Shape::Line => (2..10).contains(&x) && (4..6).contains(&y),
                Shape::HoledPath => outer.contains(at) && !hole.contains(at),
                Shape::Rectangle => outer.contains(at),
            };
            assert_eq!(
                actual,
                if inside { [19, 157, 225, 255] } else { [0; 4] },
                "shape={shape:?}, blend={blend:?}, ({x}, {y})"
            );
        }
        tree.update(node, scene(Some(true))).unwrap();
        assert_eq!(capture(&mut tree), ordinary, "restoring AA");
    }
}
