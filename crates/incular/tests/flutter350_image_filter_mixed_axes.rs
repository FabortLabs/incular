#![cfg(all(feature = "vulkan", any(target_os = "linux", target_os = "windows")))]

//! Compare a live mounted filter on actual wgpu against the pinned Flutter
//! image_filter_mixed_axes_test.dart stripe profile.
use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Size, time::Instant};
use incular_rendering::ImageFilter;
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    Directionality, ImageFiltered, Positioned, RepaintBoundary, Stack, Widget, internal::WidgetTree,
};

#[test]
fn downsampling_one_blur_axis_keeps_the_other_axes_full_resolution_kernel() {
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = io.block_on(WgpuRenderer::new_headless()).unwrap();
    let mut expected = [0_u8; 64];
    expected[20..44].copy_from_slice(&[
        1, 4, 10, 20, 35, 57, 83, 112, 142, 168, 188, 199, 199, 188, 168, 142, 112, 83, 57, 35, 20,
        10, 4, 1,
    ]);

    for narrow_x in [true, false] {
        for broad_sigma in [0., 16.] {
            let (width, height, left, top, stripe_w, stripe_h, sigma_x, sigma_y) = if narrow_x {
                (64, 176, 28., 0., 8., 176., 3., broad_sigma)
            } else {
                (176, 64, 0., 28., 176., 8., broad_sigma, 3.)
            };
            let raw = Positioned::new(Widget::box_(Size::new(stripe_w, stripe_h), Color::WHITE))
                .left(left)
                .top(top)
                .width(stripe_w)
                .height(stripe_h);
            let child = ImageFiltered::new(
                ImageFilter::blur(sigma_x, sigma_y),
                Directionality::new(TextDirection::Ltr, Stack::new([raw])),
            )
            .unwrap();
            let mut tree = WidgetTree::new();
            let boundary = tree.mount(RepaintBoundary::new(child).into()).unwrap();
            tree.layout(Constraints::tight(Size::new(width as f32, height as f32)))
                .unwrap();
            tree.update_compositor(Instant::now()).unwrap();
            let _ = tree.paint();
            let capture = tree
                .record_repaint_boundary_for_image(boundary, 1.)
                .unwrap();
            let downsample_before = renderer.counters().blur_downsample_passes;
            let frame = renderer.capture_layer_image(&capture).unwrap();
            assert_eq!(
                renderer.counters().blur_downsample_passes - downsample_before,
                u64::from(broad_sigma != 0.),
                "the large axis still uses the normal downsampled path",
            );
            assert_eq!((frame.width, frame.height), (width, height));
            let alpha = std::array::from_fn::<u8, 64, _>(|i| {
                let (x, y) = if narrow_x { (i, 88) } else { (88, i) };
                frame.rgba8[(y * width as usize + x) * 4 + 3]
            });
            // Mesa's software renderer rounds a few of them the other way.
            assert!(
                alpha.iter().zip(expected).all(|(a, b)| a.abs_diff(b) <= 1),
                "narrow_x={narrow_x}, broad={broad_sigma}: {alpha:?} vs {expected:?}"
            );
        }
    }
}
