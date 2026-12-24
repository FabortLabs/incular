#![cfg(all(feature = "vulkan", any(target_os = "linux", target_os = "windows")))]

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Offset, Size, time::Instant};
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    Banner, BannerLocation, BlurStyle, BoxShadow, Directionality, RepaintBoundary, Widget,
    internal::WidgetTree,
};

const SIDE: usize = 128;
const SIZE: Size = Size {
    width: SIDE as f32,
    height: SIDE as f32,
};
const WHITE: [u8; 4] = [255; 4];

fn scene(blur_style: BlurStyle, blur_radius: f32, offset: Offset, spread_radius: f32) -> Widget {
    RepaintBoundary::new(Directionality::new(
        TextDirection::Ltr,
        Banner::new("", BannerLocation::TopEnd)
            .color(Color::TRANSPARENT)
            .shadow(BoxShadow {
                color: Color::rgba(0, 128, 0, 113),
                blur_style,
                blur_radius,
                offset,
                spread_radius,
            })
            .child(Widget::box_(SIZE, Color::WHITE)),
    ))
    .into()
}

#[test]
fn wgpu_renders_each_diagonal_shadow_mask_on_the_correct_side_of_the_rectangle() {
    let executor = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = match executor.block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for banner shadow readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(scene(BlurStyle::Normal, 8., Offset::ZERO, 0.))
        .unwrap();
    let mut capture = |tree: &mut WidgetTree, style, radius, offset, spread| {
        tree.update(root, scene(style, radius, offset, spread))
            .unwrap();
        tree.layout(Constraints::tight(SIZE)).unwrap();
        tree.update_compositor(Instant::now()).unwrap();
        let _ = tree.paint();
        let image = tree.record_repaint_boundary_for_image(root, 1.).unwrap();
        renderer.capture_layer_image(&image).unwrap()
    };
    let normal = capture(&mut tree, BlurStyle::Normal, 8., Offset::ZERO, 0.);
    let same = capture(&mut tree, BlurStyle::Normal, 8., Offset::new(13., -7.), 22.);
    assert_eq!(
        normal.rgba8, same.rgba8,
        "Banner ignores cast offset and spread"
    );
    let solid = capture(&mut tree, BlurStyle::Solid, 8., Offset::ZERO, 0.);
    let outer = capture(&mut tree, BlurStyle::Outer, 8., Offset::ZERO, 0.);
    let inner = capture(&mut tree, BlurStyle::Inner, 8., Offset::ZERO, 0.);
    let sharp = capture(&mut tree, BlurStyle::Normal, 0., Offset::ZERO, 0.);
    // Rotating the local (0, 34) point around (128, 0) lands inside the
    // untinted banner. (110, 18) is outside that diagonal rectangle.
    let sample = |pixels: &[u8], x: usize, y: usize| {
        let index = (y * SIDE + x) * 4;
        <[u8; 4]>::try_from(&pixels[index..index + 4]).unwrap()
    };
    let center = |pixels: &[u8]| sample(pixels, 104, 24);
    let halo = |pixels: &[u8]| sample(pixels, 110, 18);
    for pixels in [
        &normal.rgba8,
        &solid.rgba8,
        &inner.rgba8,
        &outer.rgba8,
        &sharp.rgba8,
    ] {
        assert_eq!(sample(pixels, 4, 90), WHITE, "no tint outside the corner");
    }
    assert!(center(&normal.rgba8)[0] < halo(&normal.rgba8)[0]);
    assert!(halo(&normal.rgba8)[0] < 255);
    assert_eq!(
        center(&outer.rgba8),
        WHITE,
        "outer mask excludes its interior"
    );
    assert!(halo(&outer.rgba8)[0] < 255);
    assert!(center(&inner.rgba8)[0] < 255);
    assert_eq!(
        halo(&inner.rgba8),
        WHITE,
        "inner mask excludes its exterior"
    );
    assert_eq!(halo(&sharp.rgba8), WHITE, "zero blur has no halo");
    assert_eq!(center(&solid.rgba8), center(&sharp.rgba8));
}
