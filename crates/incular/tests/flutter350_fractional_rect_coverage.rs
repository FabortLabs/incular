#![cfg(all(feature = "vulkan", target_os = "linux"))]

use incular_config::Constraints;
use incular_core::{Color, Offset, Rect, Size, time::Instant};
use incular_rendering::{Canvas, DisplayList};
use incular_wgpu::WgpuRenderer;
use incular_widgets::{CustomPaint, CustomPainter, RepaintBoundary, Widget, internal::WidgetTree};

#[derive(Clone, Copy, Debug, PartialEq)]
struct Rects;

impl CustomPainter for Rects {
    fn paint(&self, _: Size) -> DisplayList {
        let mut canvas = Canvas::default();
        let rect = |left, top, right, bottom| {
            Rect::from_origin_size(
                Offset::new(left, top),
                Size::new(right - left, bottom - top),
            )
        };
        let red = Color::from_argb32(0xffff0000);
        let half_red = Color::from_argb32(0x80ff0000);
        for (i, fraction) in [
            1. / 16.,
            1. / 8.,
            1. / 4.,
            1. / 2.,
            3. / 4.,
            7. / 8.,
            15. / 16.,
            0.1,
            1. / 3.,
            0.9,
        ]
        .into_iter()
        .enumerate()
        {
            let y = 2. + 5. * i as f32;
            let top = y + 1. - fraction;
            canvas.rect(rect(2., top, 6., y + 3.), red);
            canvas.rect(rect(10., top, 14., y + 3.), half_red);
        }
        canvas.rect(rect(2., 54., 6., 56.75), red);
        canvas.rect(rect(2., 56.75, 6., 59.), red);
        canvas.finish()
    }

    fn should_repaint(&self, _: &Self) -> bool {
        false
    }
}

#[test]
fn fractional_rectangle_edges_and_their_shared_seam() {
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = io.block_on(WgpuRenderer::new_headless()).unwrap();
    let canvas = Widget::from(CustomPaint::from_painter_filling(Rects));
    let mut tree = WidgetTree::new();
    let root = tree.mount(RepaintBoundary::new(canvas).into()).unwrap();
    tree.layout(Constraints::tight(Size::new(20., 64.)))
        .unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    let _ = tree.paint();
    let scene = tree.record_repaint_boundary_for_image(root, 1.).unwrap();
    let frame = renderer.capture_layer_image(&scene).unwrap();
    assert_eq!((frame.width, frame.height), (20, 64));
    let alpha = |x: usize, y: usize| frame.rgba8[(y * 20 + x) * 4 + 3];
    let sample = |x| std::array::from_fn(|i| alpha(x, 2 + 5 * i));
    assert_eq!(sample(3), [16, 32, 64, 128, 192, 224, 240, 26, 85, 230]);
    assert_eq!(sample(11), [8, 16, 32, 64, 96, 112, 120, 13, 43, 115]);
    assert_eq!(alpha(3, 56), 208);
}
