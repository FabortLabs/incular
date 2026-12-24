#![cfg(all(feature = "vulkan", target_os = "linux"))]

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::Canvas;
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    BorderSide, CustomPaint, LinearBorder, LinearBorderEdge, RepaintBoundary, ShapeBorder,
    StarBorder, internal::WidgetTree,
};

#[test]
fn signed_edges_survive_actual_wgpu_paint_in_tight_boxes() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = match runtime.block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for signed border readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let red = Color::rgba(255, 0, 0, 255);
    let edge = Some(LinearBorderEdge::default());
    let line = LinearBorder {
        side: BorderSide::solid(red, 8.),
        start: edge,
        top: edge,
        bottom: edge,
        ..LinearBorder::NONE
    };
    let star = StarBorder::new()
        .points(4.)
        .squash(1.)
        .side(BorderSide::solid(red, 20.));
    /// Pixels by column and row, and whether the border covers each.
    type Samples<'a> = &'a [(usize, usize, bool)];
    let fixture: [(&dyn ShapeBorder, Size, TextDirection, Samples<'_>); 3] = [
        (
            &line,
            Size::new(30., 10.),
            TextDirection::Ltr,
            &[
                (4, 4, false),
                (28, 20, true),
                (49, 20, false),
                (38, 26, true),
                (38, 32, true),
                (38, 36, false),
            ],
        ),
        (
            &line,
            Size::new(30., 10.),
            TextDirection::Rtl,
            &[
                (4, 4, false),
                (28, 20, false),
                (49, 20, true),
                (38, 26, true),
                (38, 32, true),
                (38, 36, false),
            ],
        ),
        (
            &star,
            Size::new(10., 10.),
            TextDirection::Ltr,
            &[
                (4, 4, false),
                (29, 17, true),
                (29, 29, true),
                (29, 41, true),
                (51, 51, false),
            ],
        ),
    ];
    let capture = Size::new(64., 64.);
    for (shape, box_size, direction, pixels) in fixture {
        let mut canvas = Canvas::default();
        canvas.save_transform(Transform::translation(Offset::new(24., 24.)));
        shape.paint_with_direction(
            &mut canvas,
            Rect::from_origin_size(Offset::ZERO, box_size),
            Some(direction),
        );
        canvas.restore();
        let mut tree = WidgetTree::new();
        let root = tree
            .mount(RepaintBoundary::new(CustomPaint::new(capture, canvas.finish())).into())
            .unwrap();
        tree.layout(Constraints::tight(capture)).unwrap();
        let _ = tree.paint();
        let layer = tree.record_repaint_boundary_for_image(root, 1.).unwrap();
        let frame = renderer.capture_layer_image(&layer).unwrap();
        assert_eq!((frame.width, frame.height), (64, 64));
        for &(x, y, visible) in pixels {
            let i = (y * 64 + x) * 4;
            let wanted = if visible { [255, 0, 0, 255] } else { [0; 4] };
            assert_eq!(
                &frame.rgba8[i..i + 4],
                &wanted,
                "{box_size:?} {direction:?} at ({x},{y})"
            );
        }
    }
}
