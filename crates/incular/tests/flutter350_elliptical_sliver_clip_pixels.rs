//! Elliptical retained sliver clipping on the actual wgpu target.
#![cfg(all(target_os = "linux", feature = "vulkan"))]

use incular_config::{Clip, Constraints, TextDirection};
use incular_core::{Color, Size, time::Instant};
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    BorderRadius, CustomScrollView, Directionality, Radius, RepaintBoundary, Sliver, SliverClipRRect,
    SliverToBoxAdapter, Widget, internal::WidgetTree,
};

#[test]
fn changing_between_elliptical_and_circular_sliver_clips_repaints_the_corner() {
    let executor = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut gpu = match executor.block_on(WgpuRenderer::new_headless()) {
        Ok(gpu) => gpu,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for sliver clip readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let size = Size::new(300., 100.);
    let make = |radius| {
        let child = SliverToBoxAdapter::new(Widget::box_(size, Color::rgba(0, 0, 255, 255)));
        let sliver = SliverClipRRect::new(child).border_radius(BorderRadius {
            top_left: radius,
            ..BorderRadius::ZERO
        });
        Widget::from(RepaintBoundary::new(Directionality::new(
            TextDirection::Ltr,
            CustomScrollView::new([Box::new(sliver) as Box<dyn Sliver>])
                .clip_behavior(Clip::None),
        )))
    };
    let elliptical = Radius::elliptical(80., 20.);
    let mut tree = WidgetTree::new();
    let root = tree.mount(make(elliptical)).unwrap();
    let mut first = None;
    for (index, (radius, inside_corner)) in [
        (elliptical, [0, 0, 255, 255]),
        (Radius::circular(80.), [0; 4]),
        (elliptical, [0, 0, 255, 255]),
    ]
    .into_iter()
    .enumerate()
    {
        if index != 0 {
            tree.update(root, make(radius)).unwrap();
        }
        tree.layout(Constraints::tight(size)).unwrap();
        tree.update_compositor(Instant::now()).unwrap();
        let _ = tree.paint();
        let scene = tree.record_repaint_boundary_for_image(root, 1.).unwrap();
        let image = gpu.capture_layer_image(&scene).unwrap();
        assert_eq!((image.width, image.height), (300, 100));
        let pixel = |x: usize, y: usize| {
            let index = 4 * (y * 300 + x);
            &image.rgba8[index..index + 4]
        };
        assert_eq!(pixel(15, 10), inside_corner);
        assert_eq!(pixel(5, 3), [0; 4]);
        assert_eq!(pixel(150, 50), [0, 0, 255, 255]);
        tree.verify_invariants().unwrap();
        if index == 0 {
            first = Some(image.rgba8);
        } else if index == 2 {
            assert_eq!(&image.rgba8, first.as_ref().unwrap());
        }
    }
}
