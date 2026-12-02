#![cfg(all(feature = "vulkan", target_os = "linux"))]

use std::path::PathBuf;

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Offset, Size, Transform as Affine, time::Instant};
use incular_rendering::ImageFilter;
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    Directionality, ImageFiltered, Placeholder, Positioned, RepaintBoundary, Stack, Transform,
    Widget, internal::WidgetTree,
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

#[test]
fn rotated_anisotropic_dilation_expands_along_the_filter_axis_not_the_axes_of_the_target() {
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = io.block_on(WgpuRenderer::new_headless()).unwrap();
    for enabled in [false, true] {
        let rgba = capture_transformed_morphology(
            &mut renderer,
            Affine::rotation(std::f32::consts::FRAC_PI_4),
            ImageFilter::dilate(5., 0.24),
            enabled,
        );
        let alpha = |x: usize, y: usize| rgba[(y * 40 + x) * 4 + 3];
        assert_eq!(alpha(20, 20), 255);
        for (x, y) in [(25, 25), (26, 26), (13, 13)] {
            assert_eq!(
                alpha(x, y),
                if enabled { 255 } else { 0 },
                "axis at ({x},{y})"
            );
        }
        for (x, y) in [(27, 27), (25, 15), (20, 26), (26, 20)] {
            assert_eq!(alpha(x, y), 0, "outside oriented footprint at ({x},{y})");
        }
    }
}

#[test]
fn axis_scale_applies_before_resolving_physical_morphology_radii() {
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = io.block_on(WgpuRenderer::new_headless()).unwrap();
    for (filter, reach) in [
        (ImageFilter::dilate(1.26, 0.24), 3),
        (ImageFilter::erode(1.26, 0.24), -3),
    ] {
        let rgba = capture_transformed_morphology(&mut renderer, Affine::scale(2.), filter, true);
        for y in 0..40 {
            for x in 0..40 {
                let expected = if (10 - reach..30 + reach).contains(&x) && (14..26).contains(&y) {
                    [0x50, 0x80, 0x50, 0xff]
                } else {
                    [0; 4]
                };
                let i = ((y * 40 + x) * 4) as usize;
                assert_eq!(rgba[i..i + 4], expected, "({x},{y}) reach={reach}");
            }
        }
    }
}

fn capture_transformed_morphology(
    renderer: &mut WgpuRenderer,
    local: Affine,
    filter: ImageFilter,
    enabled: bool,
) -> Vec<u8> {
    let rect = Widget::box_(Size::new(10., 6.), Color::from_argb32(0xff508050));
    let filtered = ImageFiltered::new(filter, rect).unwrap().enabled(enabled);
    let rotate = Affine::translation(Offset::new(20., 20.))
        .then(local)
        .then(Affine::translation(Offset::new(-5., -3.)));
    let root = Directionality::new(
        TextDirection::Ltr,
        Stack::new([Positioned::new(Transform::new(rotate, filtered))
            .left(0.)
            .top(0.)
            .width(10.)
            .height(6.)]),
    );
    let mut tree = WidgetTree::new();
    let boundary = tree.mount(RepaintBoundary::new(root).into()).unwrap();
    tree.layout(Constraints::tight(Size::new(40., 40.)))
        .unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    let _ = tree.paint();
    let capture = tree
        .record_repaint_boundary_for_image(boundary, 1.)
        .unwrap();
    let frame = renderer.capture_layer_image(&capture).unwrap();
    assert_eq!((frame.width, frame.height), (40, 40));
    frame.rgba8
}

#[test]
fn subtree_blur_reads_the_requested_tile_mode_at_a_two_color_edge() {
    use incular_rendering::TileMode;

    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = io.block_on(WgpuRenderer::new_headless()).unwrap();
    let samples = [
        (
            TileMode::Clamp,
            [
                0x00000000, 0xff0000ff, 0xff0000ff, 0xff0000ff, 0xff0000ff, 0xfe0001ff, 0xf0000fff,
                0xb2004dff, 0x4d00b2ff, 0x0f00f0ff, 0x0100feff, 0x0000ffff, 0x0000ffff, 0x0000ffff,
                0x0000ffff, 0x00000000, 0x00000000,
            ],
        ),
        (
            TileMode::Repeated,
            [
                0x00000000, 0x1000efff, 0x1000efff, 0x4d00b2ff, 0xb2004dff, 0xef0010ff, 0xef0010ff,
                0xb2004dff, 0x4d00b2ff, 0x1000efff, 0x1000efff, 0x4d00b2ff, 0xb2004dff, 0xef0010ff,
                0xef0010ff, 0x00000000, 0x00000000,
            ],
        ),
        (
            TileMode::Mirror,
            [
                0x00000000, 0xf0000fff, 0xfe0001ff, 0xff0000ff, 0xff0000ff, 0xfe0001ff, 0xf0000fff,
                0xb2004dff, 0x4d00b2ff, 0x0f00f0ff, 0x0100feff, 0x0000ffff, 0x0000ffff, 0x0100feff,
                0x0f00f0ff, 0x00000000, 0x00000000,
            ],
        ),
        (
            TileMode::Decal,
            [
                0x00000000, 0xff000001, 0xff00000f, 0xff00004d, 0xff0000b2, 0xfe0001f0, 0xf0000ffe,
                0xb2004dff, 0x4d00b2ff, 0x0f00f0fe, 0x0100fef0, 0x0000ffb2, 0x0000ff4d, 0x0000ff0f,
                0x0000ff01, 0x00000000, 0x00000000,
            ],
        ),
    ];
    for vertical in [false, true] {
        for (mode, expected) in samples {
            let axes = |x, y| if vertical { (y, x) } else { (x, y) };
            let (w, h) = axes(4., 6.);
            let (inner_w, inner_h) = axes(8., 6.);
            let (blue_x, blue_y) = axes(4., 0.);
            let (sigma_x, sigma_y) = axes(1., 0.);
            let child = Stack::new([
                Positioned::new(Widget::box_(
                    Size::new(w, h),
                    Color::from_argb32(0xffff0000),
                ))
                .left(0.)
                .top(0.)
                .width(w)
                .height(h),
                Positioned::new(Widget::box_(
                    Size::new(w, h),
                    Color::from_argb32(0xff0000ff),
                ))
                .left(blue_x)
                .top(blue_y)
                .width(w)
                .height(h),
            ]);
            let filtered = ImageFiltered::new(
                ImageFilter::blur_with_tile_mode(sigma_x, sigma_y, mode),
                child,
            )
            .unwrap();
            let root = Directionality::new(
                TextDirection::Ltr,
                Stack::new([Positioned::new(filtered)
                    .left(8.)
                    .top(8.)
                    .width(inner_w)
                    .height(inner_h)]),
            );
            let mut tree = WidgetTree::new();
            let boundary = tree.mount(RepaintBoundary::new(root).into()).unwrap();
            tree.layout(Constraints::tight(Size::new(24., 24.)))
                .unwrap();
            tree.update_compositor(Instant::now()).unwrap();
            let _ = tree.paint();
            let capture = tree
                .record_repaint_boundary_for_image(boundary, 1.)
                .unwrap();
            let frame = renderer.capture_layer_image(&capture).unwrap();
            assert_eq!((frame.width, frame.height), (24, 24));
            let pixels = std::array::from_fn(|index| {
                let (x, y) = if vertical {
                    (11, index + 4)
                } else {
                    (index + 4, 11)
                };
                let i = (y * 24 + x) * 4;
                u32::from_be_bytes(frame.rgba8[i..i + 4].try_into().unwrap())
            });
            assert_eq!(pixels, expected, "{mode:?}, vertical={vertical}");
        }
    }
}

#[test]
fn a_blurred_subtree_keeps_source_pixels_just_outside_its_parent_clip() {
    use incular_rendering::TileMode;
    use incular_widgets::{Clip, ClipRect};

    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = io.block_on(WgpuRenderer::new_headless()).unwrap();
    for mode in [TileMode::Decal, TileMode::Clamp] {
        let child = Widget::box_(Size::new(2., 6.), Color::from_argb32(0xffff0000));
        let blurred =
            ImageFiltered::new(ImageFilter::blur_with_tile_mode(1., 0., mode), child).unwrap();
        let outside_clip = Stack::new([Positioned::new(blurred)
            .left(-2.)
            .top(2.)
            .width(2.)
            .height(6.)])
        .clip_behavior(Clip::None);
        let clipped = Positioned::new(ClipRect::new(outside_clip))
            .left(10.)
            .top(10.)
            .width(10.)
            .height(10.);
        let root = Directionality::new(TextDirection::Ltr, Stack::new([clipped]));
        let mut tree = WidgetTree::new();
        let boundary = tree.mount(RepaintBoundary::new(root).into()).unwrap();
        tree.layout(Constraints::tight(Size::new(24., 24.)))
            .unwrap();
        tree.update_compositor(Instant::now()).unwrap();
        let _ = tree.paint();
        let capture = tree
            .record_repaint_boundary_for_image(boundary, 1.)
            .unwrap();
        let frame = renderer.capture_layer_image(&capture).unwrap();
        assert_eq!((frame.width, frame.height), (24, 24));
        let alpha = (7..=14)
            .map(|x| frame.rgba8[(14 * 24 + x) * 4 + 3])
            .collect::<Vec<_>>();
        let expected = if mode == TileMode::Decal {
            [0, 0, 0, 75, 15, 1, 0, 0]
        } else {
            [0, 0, 0, 255, 255, 255, 0, 0]
        };
        assert_eq!(alpha, expected, "{mode:?}");
    }
}

#[test]
fn bounded_child_blur_masks_neighbouring_color_before_normalizing_alpha() {
    use incular_core::Rect;

    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = io.block_on(WgpuRenderer::new_headless()).unwrap();
    for sigma in [0., 1.] {
        let size = Size::new(4., 6.);
        let child = Stack::new([
            Positioned::new(Widget::box_(size, Color::from_argb32(0x80ff0000)))
                .left(0.)
                .top(0.)
                .width(4.)
                .height(6.),
            Positioned::new(Widget::box_(size, Color::from_argb32(0xff0000ff)))
                .left(4.)
                .top(0.)
                .width(4.)
                .height(6.),
        ]);
        let filter =
            ImageFilter::bounded_blur(sigma, 0., Rect::from_origin_size(Offset::ZERO, size));
        let filtered = ImageFiltered::new(filter, child).unwrap();
        let root = Directionality::new(
            TextDirection::Ltr,
            Stack::new([Positioned::new(filtered)
                .left(8.)
                .top(7.)
                .width(8.)
                .height(6.)]),
        );
        let mut tree = WidgetTree::new();
        let boundary = tree.mount(RepaintBoundary::new(root).into()).unwrap();
        tree.layout(Constraints::tight(Size::new(24., 20.)))
            .unwrap();
        tree.update_compositor(Instant::now()).unwrap();
        let _ = tree.paint();
        let capture = tree
            .record_repaint_boundary_for_image(boundary, 1.)
            .unwrap();
        let frame = renderer.capture_layer_image(&capture).unwrap();
        assert_eq!((frame.width, frame.height), (24, 20));
        let samples = (4..21)
            .map(|x| {
                let offset = (10 * 24 + x) * 4;
                u32::from_be_bytes(frame.rgba8[offset..offset + 4].try_into().unwrap())
            })
            .collect::<Vec<_>>();
        if sigma == 0. {
            assert_eq!(
                samples,
                [
                    0, 0, 0, 0, 0xff000080, 0xff000080, 0xff000080, 0xff000080, 0x0000ffff,
                    0x0000ffff, 0x0000ffff, 0x0000ffff, 0, 0, 0, 0, 0,
                ],
            );
        } else {
            const RED: u32 = 0xff0000ff;
            // Coverage where the pinned engine definitely has a signal.
            assert!(samples[3..10].iter().all(|pixel| *pixel == RED));
            // The bounded source may not leak blue. If there is any
            // contributing weight, its result is fully opaque red.
            assert!(samples.iter().all(|pixel| *pixel == 0 || *pixel == RED));
            assert_eq!(samples[0], 0);
            assert!(samples[11..].iter().all(|pixel| *pixel == 0));
        }
    }
}

#[test]
fn capture_filters_with_identical_source_alpha() {
    let Some(directory) = std::env::var_os("INCULAR_FILTER_ISOLATION_DIR").map(PathBuf::from)
    else {
        return;
    };
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = io.block_on(WgpuRenderer::new_headless()).unwrap();
    for (name, filter, offset) in [
        ("source", None, Offset::ZERO),
        ("blur_1", Some(ImageFilter::blur(1., 1.)), Offset::ZERO),
        ("blur_3", Some(ImageFilter::blur(3., 3.)), Offset::ZERO),
        ("blur_10", Some(ImageFilter::blur(10., 10.)), Offset::ZERO),
        (
            "blur_offset",
            Some(ImageFilter::blur(3., 3.)),
            Offset::new(5., 6.),
        ),
        ("dilate", Some(ImageFilter::dilate(3., 2.)), Offset::ZERO),
        ("erode", Some(ImageFilter::erode(1., 1.)), Offset::ZERO),
    ] {
        let source = Stack::new(
            [
                (7., 7., 6., 4., 255),
                (13., 7., 3., 4., 129),
                (10., 11., 4., 3., 65),
                (20., 9., 2., 4., 193),
                (6., 17., 11., 2., 255),
            ]
            .map(|(x, y, width, height, alpha)| {
                Positioned::new(Widget::box_(
                    Size::new(width, height),
                    Color::rgba(255, 255, 255, alpha),
                ))
                .left(x)
                .top(y)
                .width(width)
                .height(height)
            }),
        );
        let content: Widget = filter.map_or_else(
            || source.clone().into(),
            |filter| ImageFiltered::new(filter, source.clone()).unwrap().into(),
        );
        let root = Directionality::new(
            TextDirection::Ltr,
            Widget::from(RepaintBoundary::new(Transform::new(
                Affine::translation(offset),
                content,
            )))
            .with_key("filter capture"),
        );

        let mut tree = WidgetTree::new();
        tree.mount(root.into()).unwrap();
        tree.layout(Constraints::tight(Size::new(64., 48.)))
            .unwrap();
        tree.update_compositor(Instant::now()).unwrap();
        let _ = tree.paint();
        let boundary = tree.element_with_key(&"filter capture".into()).unwrap();
        let record = tree
            .record_repaint_boundary_for_image(boundary, 1.)
            .unwrap();
        let frame = renderer.capture_layer_image(&record).unwrap();
        assert_eq!((frame.width, frame.height), (64, 48));
        let pinned = std::fs::read(directory.join(format!("flutter_{name}.rgba"))).unwrap();
        assert_eq!(pinned.len(), frame.rgba8.len());
        std::fs::write(directory.join(format!("incular_{name}.rgba")), &frame.rgba8).unwrap();
        let samples = pinned.chunks_exact(4).zip(frame.rgba8.chunks_exact(4));
        match name {
            "source" | "blur_1" | "dilate" | "erode" => {
                assert!(
                    samples
                        .clone()
                        .all(|(reference, actual)| reference == actual),
                    "{name}: every RGBA byte should match"
                );
            }
            "blur_3" | "blur_offset" => {
                let mut rounding_differences = 0;
                for (index, (reference, actual)) in samples.enumerate() {
                    let location = (index % 64, index / 64);
                    assert_eq!(reference[..3], actual[..3], "{name} RGB at {location:?}");
                    assert_eq!(
                        reference[3] == 0,
                        actual[3] == 0,
                        "{name} alpha support at {location:?}"
                    );
                    let delta = reference[3].abs_diff(actual[3]);
                    assert!(
                        delta <= 1,
                        "{name} alpha at {location:?}: {} versus {}",
                        reference[3],
                        actual[3]
                    );
                    rounding_differences += usize::from(delta != 0);
                }
                assert!(
                    rounding_differences <= 2,
                    "{name}: {rounding_differences} rounding differences"
                );
            }
            "blur_10" => assert!(
                samples
                    .clone()
                    .all(|(reference, actual)| reference[3].abs_diff(actual[3]) <= 1),
                "the downsampled blur differs by more than one alpha level",
            ),
            _ => unreachable!("all isolation fixtures are listed above"),
        }
    }
}
