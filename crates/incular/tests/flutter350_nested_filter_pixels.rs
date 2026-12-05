#![cfg(all(feature = "vulkan", target_os = "linux"))]

use incular_config::{Clip, Constraints};
use incular_core::{Color, Size, time::Instant};
use incular_rendering::{ColorFilter, ImageFilter};
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    ColorFiltered, ImageFiltered, Positioned, RepaintBoundary, Stack, Widget, internal::WidgetTree,
};

#[test]
fn an_enclosing_color_filter_does_not_crop_the_blurred_child() {
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = match io.block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for nested filter readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let swap_red_blue = ColorFilter::matrix([
        0., 0., 1., 0., 0., 0., 1., 0., 0., 0., 1., 0., 0., 0., 0., 0., 0., 0., 1., 0.,
    ]);
    let size = Size::new(96., 96.);
    let scene = |explicit| {
        let source = Widget::box_(Size::new(32., 32.), Color::from_argb32(0xffff0000));
        let blur = if explicit {
            ImageFiltered::new(ImageFilter::blur(4., 4.), source).unwrap()
        } else {
            ImageFiltered::blur(4., source)
        };
        let body = ColorFiltered::new(swap_red_blue, blur);
        RepaintBoundary::new(
            Stack::new([
                Widget::box_(size, Color::BLACK),
                Positioned::new(body)
                    .left(32.)
                    .top(32.)
                    .width(32.)
                    .height(32.)
                    .into(),
            ])
            .clip_behavior(Clip::None),
        )
        .into()
    };
    let mut tree = WidgetTree::new();
    let id = tree.mount(scene(false)).unwrap();
    tree.layout(Constraints::tight(size)).unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    let _ = tree.paint();
    let snapshot = tree.record_repaint_boundary_for_image(id, 1.).unwrap();
    let pixels = renderer.capture_layer_image(&snapshot).unwrap();
    assert_eq!((pixels.width, pixels.height), (96, 96));
    let pixel = |x: usize| {
        let start = (48 * 96 + x) * 4;
        <[u8; 4]>::try_from(&pixels.rgba8[start..start + 4]).unwrap()
    };
    assert_eq!(pixel(48), [0, 0, 255, 255]);
    let halo = pixel(66);
    eprintln!("Blue halo at (66, 48): {halo:?}");
    assert!(
        halo[0] == 0 && halo[1] == 0 && halo[2].abs_diff(72) <= 6 && halo[3] == 255,
        "{halo:?}"
    );
    assert_eq!(pixel(82), [0, 0, 0, 255]);

    tree.update(id, scene(true)).unwrap();
    tree.layout(Constraints::tight(size)).unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    let _ = tree.paint();
    let snapshot = tree.record_repaint_boundary_for_image(id, 1.).unwrap();
    let equivalent = renderer.capture_layer_image(&snapshot).unwrap();
    assert_eq!(equivalent.rgba8, pixels.rgba8);
}
