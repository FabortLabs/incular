//! Clipped, live backdrop updates on the real Linux Vulkan wgpu path.
#![cfg(all(target_os = "linux", feature = "vulkan"))]

use incular_config::Constraints;
use incular_core::{Color, Offset, Size, Transform};
use incular_rendering::{BackdropKey, GaussianBlur, ImageFilter};
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    BackdropFilter, BackdropGroup, ClipRect, Positioned, RepaintBoundary, SizedBox, Stack, Widget,
    internal::WidgetTree,
};

#[test]
fn changing_a_grouped_backdrop_keeps_its_pixels_inside_the_same_clip() {
    let red = Color::rgba(255, 0, 0, 255);
    let blue = Color::rgba(0, 0, 255, 255);
    let inherited = BackdropKey::new();
    let explicit = BackdropKey::new();
    let other_group = BackdropKey::new();
    let matrix = Transform::translation(Offset::new(5., 0.));
    let scene = |key, grouped, active| -> Widget {
        let filter = if grouped {
            BackdropFilter::grouped(GaussianBlur::uniform(0.), SizedBox::expand())
                .with_image_filter(ImageFilter::matrix(matrix))
                .unwrap()
        } else {
            BackdropFilter::matrix(matrix, SizedBox::expand()).backdrop_key(explicit)
        }
        .enabled(active);
        RepaintBoundary::new(Stack::new([
            Widget::from(Positioned::fill(Widget::box_(Size::ZERO, red))),
            Positioned::new(Widget::box_(Size::ZERO, blue))
                .top(0.)
                .bottom(0.)
                .left(30.)
                .right(0.)
                .into(),
            Positioned::new(ClipRect::new(BackdropGroup::new(filter).backdrop_key(key)))
                .left(20.)
                .top(3.)
                .width(20.)
                .height(14.)
                .into(),
        ]))
        .into()
    };
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for group backdrop readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(inherited, true, true)).unwrap();
    for (group, grouped, active) in [
        (inherited, true, true),
        (inherited, false, true),
        (other_group, true, false),
        (other_group, true, true),
    ] {
        tree.update(root, scene(group, grouped, active)).unwrap();
        tree.layout(Constraints::tight(Size::new(60., 20.)))
            .unwrap();
        let _ = tree.paint();
        let render = tree.record_repaint_boundary_for_image(root, 1.).unwrap();
        let frame = renderer.capture_layer_image(&render).unwrap();
        assert_eq!((frame.width, frame.height), (60, 20));
        for (i, pixel) in frame.rgba8.as_chunks::<4>().0.iter().enumerate() {
            let (x, y) = (i % 60, i / 60);
            let expected = if x < 30 || (active && (30..35).contains(&x) && (3..17).contains(&y)) {
                [255, 0, 0, 255]
            } else {
                [0, 0, 255, 255]
            };
            assert_eq!(
                *pixel, expected,
                "grouped={grouped}, active={active}, ({x}, {y})"
            );
        }
    }
}

#[test]
fn a_shared_backdrop_key_reuses_one_capture_and_does_not_double_filter_overlap() {
    use incular_rendering::ColorFilter;

    let base = Color::rgba(240, 32, 16, 255);
    let group = BackdropKey::new();
    let separate = BackdropKey::new();
    let image_filter = ImageFilter::color(ColorFilter::flutter_matrix([
        0.5, 0., 0., 0., 0., 0., 1., 0., 0., 0., 0., 0., 1., 0., 0., 0., 0., 0., 1., 0.,
    ]));
    let stage = |x, grouped| -> Widget {
        let filter = if grouped {
            BackdropFilter::grouped(GaussianBlur::uniform(0.), SizedBox::expand())
                .with_image_filter(image_filter.clone())
                .unwrap()
        } else {
            BackdropFilter::image_filter(image_filter.clone(), SizedBox::expand())
                .unwrap()
                .backdrop_key(separate)
        };
        Positioned::new(ClipRect::new(filter))
            .left(x)
            .top(3.)
            .width(20.)
            .height(14.)
            .into()
    };
    let scene = |shared, overlap| -> Widget {
        let group = BackdropGroup::new(Stack::new([
            Widget::from(Positioned::fill(Widget::box_(Size::ZERO, base))),
            stage(5., true),
            stage(if overlap { 15. } else { 25. }, shared),
        ]))
        .backdrop_key(group);
        RepaintBoundary::new(group).into()
    };
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for overlapping backdrop readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(true, true)).unwrap();
    for (shared, overlap) in [
        (true, true),
        (false, true),
        (true, true),
        (true, false),
        (false, false),
        (true, false),
    ] {
        tree.update(root, scene(shared, overlap)).unwrap();
        tree.layout(Constraints::tight(Size::new(45., 20.)))
            .unwrap();
        let _ = tree.paint();
        let render = tree.record_repaint_boundary_for_image(root, 1.).unwrap();
        let before = renderer.counters().backdrop_capture_texels;
        let frame = renderer.capture_layer_image(&render).unwrap();
        assert_eq!((frame.width, frame.height), (45, 20));
        assert_eq!(
            renderer.counters().backdrop_capture_texels - before,
            if shared { 900 } else { 1800 },
            "share the full source capture, not just a numeric key",
        );
        for (i, pixel) in frame.rgba8.as_chunks::<4>().0.iter().enumerate() {
            let (x, y) = (i % 45, i / 45);
            let covered = (5..if overlap { 35 } else { 45 }).contains(&x) && (3..17).contains(&y);
            let twice = overlap && (15..25).contains(&x);
            let expected = if !covered {
                240
            } else if !shared && twice {
                60
            } else {
                120
            };
            assert_eq!(
                *pixel,
                [expected, 32, 16, 255],
                "shared={shared}, ({x}, {y})"
            );
        }
    }
}
