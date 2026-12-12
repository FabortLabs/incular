#![cfg(all(feature = "vulkan", target_os = "linux"))]

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Size, time::Instant};
use incular_rendering::{ImageFilter, TileMode};
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    Center, Directionality, ImageFiltered, Positioned, RepaintBoundary, SizedBox, Stack, Widget,
    internal::WidgetTree,
};

#[test]
fn a_one_axis_blur_preserves_every_texel_along_the_inactive_axis() {
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = io.block_on(WgpuRenderer::new_headless()).unwrap();
    for mode in [TileMode::Clamp, TileMode::Decal] {
        for vertical in [true, false] {
            for sigma in [0., 1., 16.] {
                let before = renderer.counters().blur_downsample_passes;
                let (w, h) = if vertical { (32., 112.) } else { (112., 32.) };
                let children = (0..32).map(|i| {
                    let (left, top, width, height) = if vertical {
                        (i as f32, 0., 1., h)
                    } else {
                        (0., i as f32, w, 1.)
                    };
                    let color =
                        Color::from_argb32(if i % 2 == 0 { 0xffff0000 } else { 0xff0000ff });
                    Positioned::new(Widget::box_(Size::new(width, height), color))
                        .left(left)
                        .top(top)
                        .width(width)
                        .height(height)
                });
                let stripes = SizedBox::new()
                    .width(w)
                    .height(h)
                    .child(Stack::new(children));
                let (sigma_x, sigma_y) = if vertical { (0., sigma) } else { (sigma, 0.) };
                let filter = ImageFilter::blur_with_tile_mode(sigma_x, sigma_y, mode);
                let filtered = ImageFiltered::new(filter, stripes).unwrap();
                let root = Directionality::new(TextDirection::Ltr, Center::new(filtered));
                let mut tree = WidgetTree::new();
                let boundary = tree.mount(RepaintBoundary::new(root).into()).unwrap();
                tree.layout(Constraints::tight(Size::new(128., 128.)))
                    .unwrap();
                tree.update_compositor(Instant::now()).unwrap();
                let _ = tree.paint();
                let scene = tree
                    .record_repaint_boundary_for_image(boundary, 1.)
                    .unwrap();
                let pixels = renderer.capture_layer_image(&scene).unwrap();
                assert_eq!((pixels.width, pixels.height), (128, 128));
                assert_eq!(
                    renderer.counters().blur_downsample_passes - before,
                    u64::from(sigma == 16.)
                );
                for outside in [47, 80] {
                    let (x, y) = if vertical {
                        (outside, 64)
                    } else {
                        (64, outside)
                    };
                    let offset = (y * 128 + x) * 4;
                    assert_eq!(&pixels.rgba8[offset..offset + 4], &[0; 4]);
                }
                for index in 0..32 {
                    let (x, y) = if vertical {
                        (48 + index, 64)
                    } else {
                        (64, 48 + index)
                    };
                    let offset = (y * 128 + x) * 4;
                    let expected = if index % 2 == 0 {
                        [255, 0, 0, 255]
                    } else {
                        [0, 0, 255, 255]
                    };
                    assert_eq!(
                        &pixels.rgba8[offset..offset + 4],
                        &expected,
                        "sigma={sigma} vertical={vertical} stripe={index}"
                    );
                }
            }
        }
    }
}
