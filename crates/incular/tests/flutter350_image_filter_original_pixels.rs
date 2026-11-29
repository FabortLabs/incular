#![cfg(all(feature = "vulkan", target_os = "linux"))]

use std::path::PathBuf;

use incular_config::Constraints;
use incular_core::{Offset, Size, Transform as Affine, time::Instant};
use incular_rendering::ImageFilter;
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    ImageFiltered, Placeholder, RepaintBoundary, Transform, Widget, internal::WidgetTree,
};

#[test]
fn capture_original_blur_and_morphology_scenes() {
    let Some(directory) = std::env::var_os("INCULAR_FILTER_CAPTURE_DIR").map(PathBuf::from) else {
        return;
    };
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = io.block_on(WgpuRenderer::new_headless()).unwrap();
    for (name, filter, stroke, offset) in [
        ("blur", ImageFilter::blur(10., 10.), 2., Offset::ZERO),
        (
            "blur_offset",
            ImageFilter::blur(3., 3.),
            2.,
            Offset::new(50., 50.),
        ),
        ("dilate", ImageFilter::dilate(10., 10.), 2., Offset::ZERO),
        ("erode", ImageFilter::erode(1., 1.), 4., Offset::ZERO),
    ] {
        let child = Placeholder::new().stroke_width(stroke);
        let filtered: Widget = ImageFiltered::new(filter, child).unwrap().into();
        let root = if offset == Offset::ZERO {
            filtered
        } else {
            Transform::new(Affine::translation(offset), filtered).into()
        };

        let mut tree = WidgetTree::new();
        let boundary = tree.mount(RepaintBoundary::new(root).into()).unwrap();
        tree.layout(Constraints::tight(Size::new(800., 600.)))
            .unwrap();
        tree.update_compositor(Instant::now()).unwrap();
        let _ = tree.paint();
        let scene = tree
            .record_repaint_boundary_for_image(boundary, 1.)
            .unwrap();
        let frame = renderer.capture_layer_image(&scene).unwrap();
        assert_eq!((frame.width, frame.height), (800, 600));
        std::fs::write(directory.join(format!("incular_{name}.rgba")), &frame.rgba8).unwrap();
    }
}

#[test]
fn mounted_morphology_matches_the_pinned_rectangular_device_footprint() {
    use incular_config::TextDirection;
    use incular_core::Color;
    use incular_widgets::{Directionality, Positioned, Stack};

    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = io.block_on(WgpuRenderer::new_headless()).unwrap();
    let mut tree = WidgetTree::new();
    let scene = |dilate, rx, ry, enabled| {
        let filter = if dilate {
            ImageFilter::dilate(rx, ry)
        } else {
            ImageFilter::erode(rx, ry)
        };
        let filtered = ImageFiltered::new(
            filter,
            Widget::box_(Size::new(8., 6.), Color::from_argb32(0xff508050)),
        )
        .unwrap()
        .enabled(enabled);
        RepaintBoundary::new(Directionality::new(
            TextDirection::Ltr,
            Stack::new([Positioned::new(filtered)
                .left(4.)
                .top(4.)
                .width(8.)
                .height(6.)]),
        ))
        .into()
    };
    let boundary = tree.mount(scene(true, 2., 1., true)).unwrap();
    for (dilate, rx, ry, enabled) in [
        (true, 2., 1., true),
        (false, 2., 1., true),
        (true, 1.49, 0.51, true),
        (false, 1.49, 0.51, true),
        (true, 1.5, 0.5, true),
        (false, 1.5, 0.5, true),
        (true, 1.5, 0.5, false),
        (true, 0.24, 1., true),
        (false, 2., 0.24, true),
        (true, 0., 1., true),
        (false, 2., 0., true),
        (true, -1., 1., true),
        (false, 2., f32::INFINITY, true),
        (true, 1. / 4096., 1., true),
        (false, 2., 1. / 2048., true),
        (true, 0., 0., true),
        (false, 100., 0., true),
    ] {
        tree.update(boundary, scene(dilate, rx, ry, enabled))
            .unwrap();
        tree.layout(Constraints::tight(Size::new(16., 14.)))
            .unwrap();
        tree.update_compositor(Instant::now()).unwrap();
        let _ = tree.paint();
        let capture = tree
            .record_repaint_boundary_for_image(boundary, 1.)
            .unwrap();
        let frame = renderer.capture_layer_image(&capture).unwrap();
        assert_eq!((frame.width, frame.height), (16, 14));
        let active =
            enabled && rx.is_finite() && ry.is_finite() && rx > 1. / 4096. && ry > 1. / 4096.;
        let sign = if active {
            if dilate { 1 } else { -1 }
        } else {
            0
        };
        let (dx, dy) = (sign * rx.round() as i32, sign * ry.round() as i32);
        for y in 0..14 {
            for x in 0..16 {
                let expected = if (4 - dx..12 + dx).contains(&x) && (4 - dy..10 + dy).contains(&y) {
                    [0x50, 0x80, 0x50, 0xff]
                } else {
                    [0; 4]
                };
                let i = ((y * 16 + x) * 4) as usize;
                assert_eq!(
                    frame.rgba8[i..i + 4],
                    expected,
                    "({x},{y}) dilate={dilate} ({rx},{ry}) enabled={enabled}",
                );
            }
        }
    }
}
