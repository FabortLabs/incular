#![cfg(all(feature = "vulkan", any(target_os = "linux", target_os = "windows")))]

use incular_config::{Clip, Constraints};
use incular_core::{Color, Size, time::Instant};
use incular_rendering::{ColorFilter, ImageFilter};
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    ColorFiltered, ImageFiltered, Positioned, RepaintBoundary, Stack, Widget, internal::WidgetTree,
};

#[test]
fn foreground_gaussian_follows_scale_and_quarter_turn_placement() {
    check_foreground_gaussian_placement(false);
}

#[test]
fn bounded_foreground_gaussian_follows_scale_and_quarter_turn_placement() {
    check_foreground_gaussian_placement(true);
}

fn check_foreground_gaussian_placement(bounded: bool) {
    use incular_config::Alignment;
    use incular_core::{Offset, Rect, Transform as Affine};
    use incular_widgets::{Center, Transform};

    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = io.block_on(WgpuRenderer::new_headless()).unwrap();
    let mut tree = WidgetTree::new();
    let extent = Size::new(64., 64.);
    let mut boundary = None;
    let mut capture = |width,
                       sigma_x,
                       sigma_y,
                       placement: Option<Affine>,
                       column,
                       wrapped,
                       sample_width: Option<f32>| {
        let size = Size::new(width, 4.);
        let source = Widget::box_(size, Color::from_argb32(0xffff0000));
        let filter = if bounded {
            ImageFilter::bounded_blur(
                sigma_x,
                sigma_y,
                Rect::from_origin_size(Offset::ZERO, Size::new(sample_width.unwrap_or(width), 4.)),
            )
        } else {
            ImageFilter::blur(sigma_x, sigma_y)
        };
        let filtered = ImageFiltered::new(filter, source).unwrap();
        let painted = if let Some(placement) = placement {
            Widget::from(Transform::new(placement, filtered).alignment(Alignment::CENTER))
        } else {
            Widget::from(filtered)
        };
        let painted = if wrapped {
            let blue = ColorFilter::mode(
                Color::rgba(0, 0, 255, 255),
                incular_rendering::BlendMode::SrcIn,
            )
            .unwrap();
            Widget::from(ColorFiltered::new(blue, painted))
        } else {
            painted
        };
        let scene = RepaintBoundary::new(Center::new(painted)).into();
        let root = if let Some(root) = boundary {
            tree.update(root, scene).unwrap();
            root
        } else {
            let root = tree.mount(scene).unwrap();
            boundary = Some(root);
            root
        };
        tree.layout(Constraints::tight(extent)).unwrap();
        tree.update_compositor(Instant::now()).unwrap();
        let _ = tree.paint();
        let snapshot = tree.record_repaint_boundary_for_image(root, 1.).unwrap();
        let frame = renderer.capture_layer_image(&snapshot).unwrap();
        (0..64)
            .map(|i| {
                let (x, y) = if column { (31, i) } else { (i, 31) };
                frame.rgba8[(y * 64 + x) * 4 + 3]
            })
            .collect::<Vec<_>>()
    };

    let narrow = capture(8., 4., 0., None, false, false, None);
    let wide = capture(8., 8., 0., None, false, false, None);
    let scaled = capture(
        4.,
        4.,
        0.,
        Some(Affine::scale_non_uniform(2., 1.)),
        false,
        false,
        None,
    );
    assert_ne!(narrow, wide);
    assert_eq!(scaled, wide);
    let wrapped = capture(
        4.,
        4.,
        0.,
        Some(Affine::scale_non_uniform(2., 1.)),
        false,
        true,
        None,
    );
    assert_eq!(wrapped, wide);

    let vertical = capture(4., 0., 4., None, true, false, None);
    let quarter = Affine::from_coefficients([0., 1., -1., 0., 0., 0.]);
    let rotated = capture(4., 4., 0., Some(quarter), true, false, None);
    assert_eq!(rotated, vertical);
    if bounded {
        for (width, sigma, first, last) in [
            (4., 1., 29, 34),
            (4., 3., 25, 38),
            (4., 5., 22, 41),
            (4., 5.75, 21, 42),
            (8., 1., 27, 33),
            (8., 3., 23, 36),
            (8., 5., 20, 40),
            (8., 5.75, 19, 41),
        ] {
            for (dx, offset) in [(0., 0), (0.25, 0), (0.5, 1), (0.75, 1), (1., 1)] {
                let placement =
                    (dx != 0.).then(|| Affine::from_coefficients([1., 0., 0., 1., dx, 0.]));
                let profile = capture(width, sigma, 0., placement, false, false, Some(4.));
                let expected = (0..64)
                    .map(|pixel| {
                        if (first + offset..=last + offset).contains(&pixel) {
                            255
                        } else {
                            0
                        }
                    })
                    .collect::<Vec<_>>();
                assert_eq!(profile, expected, "width {width}, sigma {sigma}, dx {dx}");
            }
        }

        for (width, sigma, first, last_opaque, edge) in [
            (4., 6., 20, 43, &[][..]),
            (8., 6., 18, 42, &[191, 64][..]),
            (8., 8., 15, 43, &[191, 64][..]),
            (8., 12., 8, 49, &[223, 159, 96, 32][..]),
        ] {
            for dx in [0., 0.5] {
                let placement =
                    (dx != 0.).then(|| Affine::from_coefficients([1., 0., 0., 1., dx, 0.]));
                let profile = capture(width, sigma, 0., placement, false, false, Some(4.));
                let offset = usize::from(dx != 0.);
                let mut expected = [0; 64];
                expected[first + offset..=last_opaque + offset].fill(255);
                let edge_start = last_opaque + offset + 1;
                expected[edge_start..edge_start + edge.len()].copy_from_slice(edge);
                assert_eq!(profile, expected, "width {width}, sigma {sigma}, dx {dx}");
            }
        }
    }
    assert!(vertical[39] > 0);
}

#[test]
fn foreground_gaussian_follows_diagonal_placement() {
    check_diagonal_gaussian_placement(false);
}

#[test]
fn bounded_foreground_gaussian_uses_both_target_axes_at_a_diagonal() {
    check_diagonal_gaussian_placement(true);
}

fn check_diagonal_gaussian_placement(bounded: bool) {
    use incular_core::{Offset, Rect};
    use incular_widgets::{Center, Transform};

    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = io.block_on(WgpuRenderer::new_headless()).unwrap();
    let extent = Size::new(48., 48.);
    let mut tree = WidgetTree::new();
    let mut retained = None;
    let mut capture = |angle, sigma_y, wrapped| {
        let size = Size::new(4., 4.);
        let filter = if bounded {
            ImageFilter::bounded_blur(4., sigma_y, Rect::from_origin_size(Offset::ZERO, size))
        } else {
            ImageFilter::blur(4., sigma_y)
        };
        let filter =
            ImageFiltered::new(filter, Widget::box_(size, Color::from_argb32(0xffff0000))).unwrap();
        let placed = Widget::from(Transform::rotation(angle, filter));
        let painted = if wrapped {
            let blue = ColorFilter::mode(
                Color::rgba(0, 0, 255, 255),
                incular_rendering::BlendMode::SrcIn,
            )
            .unwrap();
            Widget::from(ColorFiltered::new(blue, placed))
        } else {
            placed
        };
        let widget = RepaintBoundary::new(Center::new(painted)).into();
        let root = if let Some(root) = retained {
            tree.update(root, widget).unwrap();
            root
        } else {
            let root = tree.mount(widget).unwrap();
            retained = Some(root);
            root
        };
        tree.layout(Constraints::tight(extent)).unwrap();
        tree.update_compositor(Instant::now()).unwrap();
        let _ = tree.paint();
        let snapshot = tree.record_repaint_boundary_for_image(root, 1.).unwrap();
        let frame = renderer.capture_layer_image(&snapshot).unwrap();
        [(19, 19), (28, 28), (19, 28), (28, 19), (21, 26)]
            .map(|(x, y)| frame.rgba8[(y * 48 + x) * 4 + 3])
    };

    let flat = capture(0., 0., false);
    assert_eq!(&flat[..4], &[0, 0, 0, 0]);
    let angle = std::f32::consts::FRAC_PI_4;
    let single = capture(angle, 0., false);
    if bounded {
        assert_eq!(&single[..4], &[255; 4]);
        assert_eq!(&capture(-angle, 0., false)[..4], &single[..4]);
        assert_eq!(&capture(angle, 4., false)[..4], &[0; 4]);
        assert_eq!(&capture(-angle, 4., false)[..4], &[0; 4]);
        assert_eq!(capture(angle, 0., true), single);
        return;
    }
    assert!(single[0] > 20 && single[1] > 20, "{single:?}");
    assert_eq!(&single[2..4], &[0, 0]);
    let dual = capture(angle, 2., false);
    assert!(dual[4] > single[4], "single={single:?}, dual={dual:?}");
    assert_eq!(capture(angle, 0., true), single);
}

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
