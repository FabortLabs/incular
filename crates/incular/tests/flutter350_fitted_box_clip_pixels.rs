//! Flutter 3.50.0 FittedBox retained clip cases, with observable wgpu ink.
#![cfg(all(target_os = "linux", feature = "vulkan"))]

use incular_config::{Clip, Constraints};
use incular_core::{Color, Size};
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    BoxFit, Center, ColoredBox, FittedBox, RepaintBoundary, SizedBox, internal::WidgetTree,
};

#[test]
fn contain_cover_and_none_preserve_the_exact_fitted_box_ink() {
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut gpu = match io.block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for FittedBox readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let mut test = |outer: Size, inner: Size, fit: BoxFit, clip: Clip, visible: Size| {
        let color = Color::from_argb32(0xffff0000);
        let marker = SizedBox::from_size(inner).child(RepaintBoundary::new(ColoredBox::new(
            color,
            SizedBox::expand(),
        )));
        let fitted = FittedBox::new(marker).fit(fit).clip_behavior(clip);
        let root = RepaintBoundary::new(Center::new(SizedBox::from_size(outer).child(fitted)));
        let mut tree = WidgetTree::new();
        let boundary = tree.mount(root.into()).unwrap();
        tree.layout(Constraints::tight(Size::new(160., 160.)))
            .unwrap();
        let _ = tree.paint();
        let scene = tree
            .record_repaint_boundary_for_image(boundary, 1.)
            .unwrap();
        let image = gpu.capture_layer_image(&scene).unwrap();
        assert_eq!((image.width, image.height), (160, 160));
        let left = ((160. - visible.width) * 0.5) as usize;
        let top = ((160. - visible.height) * 0.5) as usize;
        for (i, color) in image.rgba8.as_chunks::<4>().0.iter().enumerate() {
            let (x, y) = (i % 160, i / 160);
            let ink = (left..left + visible.width as usize).contains(&x)
                && (top..top + visible.height as usize).contains(&y);
            assert_eq!(
                color,
                if ink { &[255, 0, 0, 255] } else { &[0; 4] },
                "{fit:?} {clip:?} {outer:?} -> {inner:?} at ({x}, {y})"
            );
        }
    };
    let s = Size::new;
    test(
        s(100., 10.),
        s(50., 50.),
        BoxFit::Contain,
        Clip::None,
        s(10., 10.),
    );
    test(
        s(100., 10.),
        s(10., 50.),
        BoxFit::Cover,
        Clip::HardEdge,
        s(100., 10.),
    );
    test(
        s(10., 100.),
        s(50., 10.),
        BoxFit::Cover,
        Clip::HardEdge,
        s(10., 100.),
    );
    test(
        s(100., 10.),
        s(10., 50.),
        BoxFit::Cover,
        Clip::None,
        s(100., 160.),
    );
    for width in [10_f32, 50., 100.] {
        for height in [10_f32, 50., 100.] {
            for child_width in [10_f32, 50., 100.] {
                for child_height in [10_f32, 50., 100.] {
                    test(
                        s(width, height),
                        s(child_width, child_height),
                        BoxFit::None,
                        Clip::HardEdge,
                        s(width.min(child_width), height.min(child_height)),
                    );
                }
            }
        }
    }
}
