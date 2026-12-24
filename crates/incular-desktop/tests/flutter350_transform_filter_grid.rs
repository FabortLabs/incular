//! Original pinned Flutter transform-filter grid compared through wgpu.
#![cfg(all(target_os = "linux", feature = "vulkan"))]

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Offset, Size};
use incular_image::ImageHandle;
use incular_rendering::FilterQuality;
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    Center, Container, Directionality, GridView, RepaintBoundary, Transform, Widget,
    internal::WidgetTree,
};

#[test]
fn the_transform_filter_grid_matches_fill_positions_and_reports_raster_edges() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for the widget transform-filter grid: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let cells = (0..6).map(|index| {
        let color = if index < 3 {
            Color::rgba(255, 255, 0, 255)
        } else {
            Color::rgba(0, 255, 0, 255)
        };
        let child = Center::new(Container::new().width(100.).height(20.).color(color));
        let transform = match index % 3 {
            0 => Transform::rotation(std::f32::consts::FRAC_PI_6, child),
            1 => Transform::scale(1.5, child),
            _ => Transform::translation(Offset::new(20., 60.), child),
        };
        Widget::from(if index >= 3 {
            transform.filter_quality(FilterQuality::Low)
        } else {
            transform
        })
    });
    let grid = Directionality::new(TextDirection::Ltr, GridView::count(3, cells));
    let mut tree = WidgetTree::new();
    let root = tree.mount(RepaintBoundary::new(grid).into()).unwrap();
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    let _ = tree.paint();
    let scene = tree.record_repaint_boundary_for_image(root, 1.).unwrap();
    let image = renderer.capture_layer_image(&scene).unwrap();
    let expected = ImageHandle::from_bytes(include_bytes!(
        "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/transform-filter-grid-3.50.0.png"
    )).unwrap();
    let expected = expected.decoded();
    assert_eq!((image.width, image.height), (800, 600));
    assert_eq!(
        (image.width, image.height),
        (expected.width(), expected.height())
    );
    let pixel = |bytes: &[u8], x: usize, y: usize| {
        let at = (y * 800 + x) * 4;
        <[u8; 4]>::try_from(&bytes[at..at + 4]).unwrap()
    };
    for (x, y, ink) in [
        (133, 133, [255, 255, 0, 255]),
        (400, 133, [255, 255, 0, 255]),
        (686, 193, [255, 255, 0, 255]),
        (133, 400, [0, 255, 0, 255]),
        (400, 400, [0, 255, 0, 255]),
        (686, 460, [0, 255, 0, 255]),
        (10, 10, [0; 4]),
        (0, 599, [0; 4]),
    ] {
        assert_eq!(pixel(expected.pixels(), x, y), ink);
        assert_eq!(pixel(&image.rgba8, x, y), ink, "native ({x}, {y})");
    }

    let mut differences = [0usize; 6];
    let mut support = [0usize; 6];
    let mut max_alpha = [0u8; 6];
    for (index, (a, b)) in image
        .rgba8
        .as_chunks::<4>()
        .0
        .iter()
        .zip(expected.pixels().as_chunks::<4>().0.iter())
        .enumerate()
    {
        let cell = ((index % 800) * 3 / 800) + if index / 800 >= 267 { 3 } else { 0 };
        differences[cell] += usize::from(a != b);
        support[cell] += usize::from((a[3] != 0) != (b[3] != 0));
        max_alpha[cell] = max_alpha[cell].max(a[3].abs_diff(b[3]));
    }
    eprintln!(
        "grid pixel mismatches {differences:?}; ink support {support:?}; max alpha {max_alpha:?}"
    );
    // Non-rotated cells must preserve the ink support exactly. A small
    // bounded raster tolerance accommodates coverage differences around
    // the rotated edges and low-quality interpolation of the scaled row.
    for (cell, max_diff, max_support, alpha) in [
        (0, 360, 25, 57),
        (1, 320, 0, 9),
        (2, 260, 0, 11),
        (3, 100, 8, 29),
        (4, 390, 0, 90),
        (5, 65, 0, 10),
    ] {
        assert!(differences[cell] <= max_diff, "cell {cell} differences");
        assert!(support[cell] <= max_support, "cell {cell} painted support");
        assert!(max_alpha[cell] <= alpha, "cell {cell} edge alpha");
    }
}

#[test]
fn matrix_color_and_composed_filters_replay_exact_pixels_when_toggled() {
    use incular_core::Transform as Matrix;
    use incular_rendering::{BlendMode, ColorFilter, ImageFilter};

    let shift = ImageFilter::matrix(Matrix::translation(Offset::new(24., 0.)));
    let tint = ImageFilter::color(
        ColorFilter::mode(Color::rgba(255, 0, 0, 255), BlendMode::SrcIn).unwrap(),
    );
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for retained matrix filtering: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let composed = ImageFilter::compose(shift.clone(), tint.clone());
    let singular = ImageFilter::matrix(Matrix::scale(0.));
    for (filter, translates, colors, collapses) in [
        (shift.clone(), true, false, false),
        (tint.clone(), false, true, false),
        (composed.clone(), true, true, false),
        (singular, false, false, true),
    ] {
        check_filter_updates(
            &mut renderer,
            [true, false, true, false]
                .map(|enabled| (filter.clone(), enabled, translates, colors, collapses)),
        );
    }
    check_filter_updates(
        &mut renderer,
        [
            (shift.clone(), true, true, false, false),
            (tint, true, false, true, false),
            (composed.clone(), true, true, true, false),
            (composed, false, false, false, false),
            (shift, true, true, false, false),
        ],
    );
}

fn check_filter_updates<const N: usize>(
    renderer: &mut WgpuRenderer,
    frames: [(incular_rendering::ImageFilter, bool, bool, bool, bool); N],
) {
    use incular_config::Alignment;
    use incular_widgets::{Align, ImageFiltered};

    const VIEW: Size = Size {
        width: 60.,
        height: 40.,
    };
    let blue = Color::rgba(0, 0, 255, 255);
    let scene = |filter, enabled| -> Widget {
        RepaintBoundary::new(Align::new(
            Alignment::TOP_LEFT,
            ImageFiltered::new(filter, Widget::box_(Size::new(12., 10.), blue))
                .unwrap()
                .enabled(enabled),
        ))
        .into()
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(frames[0].0.clone(), frames[0].1)).unwrap();
    for (filter, enabled, translates, colors, collapses) in frames {
        tree.update(root, scene(filter, enabled)).unwrap();
        tree.layout(Constraints::tight(VIEW)).unwrap();
        let _ = tree.paint();
        let scene = tree.record_repaint_boundary_for_image(root, 1.).unwrap();
        let capture = renderer.capture_layer_image(&scene).unwrap();
        let left = if enabled && translates { 24 } else { 0 };
        assert_eq!((capture.width, capture.height), (60, 40));
        for (index, pixel) in capture.rgba8.as_chunks::<4>().0.iter().enumerate() {
            let x = index % 60;
            let y = index / 60;
            let expected = if !(enabled && collapses) && y < 10 && (left..left + 12).contains(&x) {
                if enabled && colors {
                    [255, 0, 0, 255]
                } else {
                    [0, 0, 255, 255]
                }
            } else {
                [0; 4]
            };
            assert_eq!(*pixel, expected, "enabled={enabled}, ({x}, {y})");
        }
    }
}
