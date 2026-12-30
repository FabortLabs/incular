#![cfg(all(feature = "vulkan", any(target_os = "linux", target_os = "windows")))]

use std::path::PathBuf;

use incular_config::{Alignment, Constraints, TextDirection};
use incular_core::{Color, Offset, Size, Transform as Affine, time::Instant};
use incular_rendering::ImageFilter;
use incular_text::{TextStyle, register_application_font_as};
use incular_wgpu::{CapturedFrame, WgpuRenderer};
use incular_widgets::{
    Align, Banner, BannerLocation, BoxDecoration, BoxShape, Center, ColoredBox, Column,
    DecoratedBox, Directionality, Expanded, ImageFiltered, Padding, RawImage, RepaintBoundary,
    SizedBox, Text, Transform, Widget, internal::WidgetTree,
};

fn page(family: &str) -> Widget {
    const BLUE: Color = Color::rgba(0, 0, 255, 255);
    let style = TextStyle::new()
        .font_family(family)
        .font_size(14.)
        .color(Color::WHITE);
    let text = |message: &str| Text::new(message).style(style.clone());
    let column = Column::new([
        Widget::from(ColoredBox::new(
            BLUE,
            SizedBox::from_dimensions(
                Some(800.),
                Some(56.),
                Some(Center::new(text("Matrix ImageFilter Test"))),
            ),
        )),
        Widget::from(Expanded::new(Center::new(text("Hooray!")))),
        Widget::from(Align::new(
            Alignment::BOTTOM_RIGHT,
            Padding::all(
                16.,
                SizedBox::from_dimensions(
                    Some(56.),
                    Some(56.),
                    Some(
                        DecoratedBox::new(Center::new(text("+")))
                            .decoration(BoxDecoration::new().color(BLUE).shape(BoxShape::Circle)),
                    ),
                ),
            ),
        )),
    ]);
    let banner = Banner::new("DEBUG", BannerLocation::TopEnd);
    // Flutter's app uses the default checked-mode banner. Only replace
    // the font family so the native capture uses the same test face.
    let banner_style = banner.text_style_value().clone().font_family(family);
    // Automated Flutter tests remove BoxShadow's mask filter, not its ink.
    // This matches the golden fixture without changing the production banner.
    let mut shadow = banner.shadow_value();
    shadow.blur_radius = 0.;
    Directionality::new(
        TextDirection::Ltr,
        banner.text_style(banner_style).shadow(shadow).child(column),
    )
    .into()
}

fn capture_page(renderer: &mut WgpuRenderer, root: Widget) -> CapturedFrame {
    capture_sized(renderer, root, Size::new(800., 600.))
}

fn capture_sized(renderer: &mut WgpuRenderer, root: Widget, size: Size) -> CapturedFrame {
    let mut tree = WidgetTree::new();
    let boundary = tree.mount(RepaintBoundary::new(root).into()).unwrap();
    tree.layout(Constraints::tight(size)).unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    let _ = tree.paint();
    let scene = tree
        .record_repaint_boundary_for_image(boundary, 1.)
        .unwrap();
    let frame = renderer.capture_layer_image(&scene).unwrap();
    assert_eq!(
        (frame.width, frame.height),
        (size.width as u32, size.height as u32)
    );
    frame
}

#[test]
fn capture_rotated_matrix_coverage_and_its_quad_control() {
    use incular_rendering::{Canvas, FillRule, FilterQuality, Path};
    use incular_widgets::{CustomPaint, Positioned, Stack};
    use std::sync::Arc;

    let directory = std::env::var_os("INCULAR_ROTATED_QUAD_DIR").map(PathBuf::from);
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = match io.block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for rotated matrix readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let origin = Offset::new(28., 20.);
    let source = Size::new(152., 88.);
    let capture = Size::new(192., 160.);
    let blue = Color::from_argb32(0xff0000ff);
    let theta = std::f32::consts::PI / 18.;
    let (s, c) = theta.sin_cos();
    let point = |x, y| origin + Offset::new(x * c - y * s, x * s + y * c);
    let mut path = Path::builder();
    path.move_to(origin)
        .line_to(point(source.width, 0.))
        .line_to(point(source.width, source.height))
        .line_to(point(0., source.height))
        .close();
    let mut canvas = Canvas::default();
    canvas.fill_path(Arc::new(path.build()), blue, FillRule::NonZero);
    let shape = CustomPaint::new(capture, canvas.finish());
    let scene = |quality| {
        let filter = ImageFilter::matrix_with_quality(Affine::rotation(theta), quality);
        let filtered = ImageFiltered::new(filter, Widget::box_(source, blue)).unwrap();
        Stack::new([Positioned::new(filtered)
            .left(origin.x)
            .top(origin.y)
            .width(source.width)
            .height(source.height)])
        .into()
    };
    let mut quad = Vec::new();
    let edge = (45 * 192 + 174) * 4 + 3;
    for (name, root) in [
        ("quad", shape.into()),
        ("low", scene(FilterQuality::Low)),
        ("medium", scene(FilterQuality::Medium)),
    ] {
        let frame = capture_sized(&mut renderer, root, capture);
        assert_eq!(frame.rgba8[0..4], [0; 4]);
        assert_eq!(frame.rgba8[(80 * 192 + 80) * 4..][..4], [0, 0, 255, 255]);
        if let Some(directory) = &directory {
            std::fs::write(directory.join(format!("incular_{name}.rgba")), &frame.rgba8).unwrap();
        }
        match name {
            "quad" => {
                assert_eq!(frame.rgba8[edge], 15);
                quad = frame.rgba8;
            }
            "medium" => {
                let different = frame
                    .rgba8
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .zip(quad.as_chunks::<4>().0.iter())
                    .filter(|(a, b)| a != b)
                    .count();
                assert_eq!(
                    different, 0,
                    "the rotated Medium filter must paint the exact quad"
                );
            }
            _ => assert!(frame.rgba8[edge].abs_diff(44) <= 1),
        }
    }
}

#[test]
fn capture_original_matrix_filter_scenes_for_pixel_comparison() {
    let Some(directory) = std::env::var_os("INCULAR_MATRIX_CAPTURE_DIR").map(PathBuf::from) else {
        return;
    };
    let font = std::env::var_os("INCULAR_MATRIX_REFERENCE_FONT")
        .map(PathBuf::from)
        .expect("the matrix replay supplies the pinned flutter_tester font");
    let family = "Pinned matrix filter FlutterTest";
    register_application_font_as(family, std::fs::read(font).unwrap());
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = io.block_on(WgpuRenderer::new_headless()).unwrap();

    let mut save = |suffix, scene| {
        let frame = capture_page(&mut renderer, scene);
        std::fs::write(
            directory.join(format!("incular_matrix{suffix}.rgba")),
            &frame.rgba8,
        )
        .unwrap();
    };
    let filtered = |child, rotated| {
        let matrix = if rotated {
            // Flutter's Matrix4 computes the rotation in double
            // precision, then ToDlMatrix narrows its coefficients.
            let (sin, cos) = (std::f64::consts::PI / 18.).sin_cos();
            let [cos, sin] = [cos, sin].map(|v| f64::from(v as f32));
            Affine::from_coefficients([cos, sin, -sin, cos, 0., 0.])
        } else {
            Affine::scale(0.5)
        };
        let widget: Widget = ImageFiltered::new(ImageFilter::matrix(matrix), child)
            .unwrap()
            .into();
        if rotated {
            Transform::new(Affine::translation(Offset::new(50., 50.)), widget).into()
        } else {
            widget
        }
    };

    if std::env::var_os("INCULAR_MATRIX_CAPTURE_SOURCE").is_some() {
        save("_source", page(family));
        let pixels = std::fs::read(directory.join("shared_matrix_bitmap.rgba")).unwrap();
        let image = incular_image::ImageHandle::from_rgba8(800, 600, pixels).unwrap();
        let bitmap = || {
            RawImage::new()
                .image(image.clone())
                .alignment(Alignment::TOP_LEFT)
                .filter_quality(incular_rendering::FilterQuality::None)
                .into()
        };
        save("_bitmap", bitmap());
        save("_bitmap_scale", filtered(bitmap(), false));
        save("_bitmap_offset", filtered(bitmap(), true));
    }
    save("", filtered(page(family), false));
    save("_offset", filtered(page(family), true));
}

#[test]
fn half_scale_uses_ink_and_sampling_bounds_without_cutting_overflow() {
    use incular_core::Rect;
    use incular_rendering::{Canvas, Paint};
    use incular_widgets::CustomPaint;

    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = io.block_on(WgpuRenderer::new_headless()).unwrap();
    let size = Size::new(20., 16.);
    for (red_width, red_end) in [(2., 10), (6., 12)] {
        let rect = |x, y, width, height| {
            Rect::from_origin_size(Offset::new(x, y), Size::new(width, height))
        };
        let blue = rect(4., 10., 8., 4.);
        let red = rect(18., -3., red_width, 11.);
        for clipped in [false, true] {
            let mut canvas = Canvas::default();
            if clipped {
                canvas.save_clip(blue);
                canvas.save_clip(rect(14., 17., 12., 6.));
                // The two clips are disjoint. An invisible draw cannot
                // expand the input grid with a transparent strip.
                canvas.draw_rect(rect(0., 6., 30., 18.), &Paint::new().color(Color::BLACK));
                canvas.restore();
            }
            canvas.draw_rect(
                if clipped {
                    rect(0., 6., 16., 12.)
                } else {
                    blue
                },
                &Paint::new().color(Color::from_argb32(0xff0000ff)),
            );
            if clipped {
                canvas.restore();
                canvas.save_clip(rect(14., -4., red_width + 4., 13.));
                canvas.save_clip(rect(18., -3., 12., 11.));
            }
            canvas.draw_rect(
                if clipped {
                    rect(17., -9., 15., 22.)
                } else {
                    red
                },
                &Paint::new().color(Color::from_argb32(0xffff0000)),
            );
            if clipped {
                canvas.restore();
                canvas.restore();
            }
            let child = CustomPaint::new(size, canvas.finish());
            let root = ImageFiltered::new(ImageFilter::matrix(Affine::scale(0.5)), child).unwrap();
            let frame = capture_sized(&mut renderer, root.into(), size);
            for (index, pixel) in frame.rgba8.as_chunks::<4>().0.iter().enumerate() {
                let (x, y) = (index % 20, index / 20);
                let expected = match (x, y) {
                    (9.., 0..=4) if x < red_end => [255, 0, 0, [255, 255, 255, 233, 26][y]],
                    (2..=5, 4..=6) => [0, 0, 255, [16, 226, 255][y - 4]],
                    _ => [0; 4],
                };
                // Drivers filter in different steps, so the coverage may be
                // one off.
                assert!(
                    pixel[3].abs_diff(expected[3]) <= 1 && pixel[..3] == expected[..3],
                    "red width {red_width}, clipped {clipped}, at ({x},{y}): \
                     {pixel:?} vs {expected:?}"
                );
            }
        }
    }
}

#[test]
fn half_scale_mip_rounds_byte_samples_like_flutter() {
    use incular_core::Rect;
    use incular_rendering::{Canvas, Paint};
    use incular_widgets::CustomPaint;

    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = io.block_on(WgpuRenderer::new_headless()).unwrap();
    let size = Size::new(20., 16.);
    for (shift, red) in [
        (
            -0.75,
            [
                [96, 159, 0],
                [96, 159, 0],
                [93, 155, 0],
                [61, 100, 0],
                [3, 4, 0],
            ],
        ),
        (
            -0.5,
            [
                [64, 191, 0],
                [64, 191, 0],
                [63, 188, 0],
                [46, 139, 0],
                [3, 10, 0],
            ],
        ),
        (
            -0.25,
            [
                [32, 223, 0],
                [32, 223, 0],
                [32, 221, 0],
                [26, 183, 0],
                [3, 18, 0],
            ],
        ),
        (
            0.25,
            [
                [15, 176, 64],
                [15, 176, 64],
                [15, 176, 64],
                [13, 166, 57],
                [5, 34, 17],
            ],
        ),
        (
            0.5,
            [
                [10, 156, 80],
                [10, 156, 80],
                [10, 156, 80],
                [9, 149, 74],
                [4, 49, 28],
            ],
        ),
        (
            0.75,
            [
                [5, 137, 96],
                [5, 137, 96],
                [5, 137, 96],
                [5, 132, 92],
                [3, 60, 43],
            ],
        ),
    ] {
        let mut canvas = Canvas::default();
        canvas.draw_rect(
            Rect::from_origin_size(Offset::new(4., 10.), Size::new(8., 4.)),
            &Paint::new().color(Color::rgba(0, 0, 255, 255)),
        );
        canvas.draw_rect(
            Rect::from_origin_size(Offset::new(18. + shift, -3. + shift), Size::new(2., 11.)),
            &Paint::new().color(Color::rgba(255, 0, 0, 255)),
        );
        let child = CustomPaint::new(size, canvas.finish());
        let root = ImageFiltered::new(ImageFilter::matrix(Affine::scale(0.5)), child).unwrap();
        let frame = capture_sized(&mut renderer, root.into(), size);
        for (index, pixel) in frame.rgba8.as_chunks::<4>().0.iter().enumerate() {
            let (x, y) = (index % 20, index / 20);
            let expected = match (x, y) {
                (8..=10, 0..=4) if red[y][x - 8] != 0 => [255, 0, 0, red[y][x - 8]],
                (2..=5, 4..=6) if shift < 0. || x <= 4 => [0, 0, 255, [16, 226, 255][y - 4]],
                (5, 4..=6) => [0, 0, 255, [13, 207, 230][y - 4]],
                (6, 4..=6) if shift > 0. => [0, 0, 255, [3, 20, 25][y - 4]],
                _ => [0; 4],
            };
            // A graphics card filters in steps of 1/256, so the coverage may
            // be one off, and Mesa's software renderer in coarser ones.
            assert!(
                pixel[3].abs_diff(expected[3]) <= 3
                    && (pixel[3] == 0) == (expected[3] == 0)
                    && pixel[..3] == expected[..3],
                "shift {shift} at ({x},{y}): {pixel:?} vs {expected:?}"
            );
        }
    }
}

#[test]
fn half_scale_oval_ink_does_not_leave_a_mip_tail_below_the_shape() {
    use incular_core::Rect;
    use incular_rendering::{Canvas, CornerRadii, Paint, RRect};
    use incular_widgets::CustomPaint;

    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = io.block_on(WgpuRenderer::new_headless()).unwrap();
    let size = Size::new(20., 16.);
    let blue = Color::rgba(0, 0, 255, 255);
    let red = Color::rgba(255, 0, 0, 255);
    for (radius, red_edge, red_body) in [
        (2., [0; 5], [255, 255, 255, 233, 26]),
        (3., [10, 10, 10, 8, 2], [223, 223, 223, 206, 20]),
        (4., [0; 5], [255, 255, 255, 233, 26]),
    ] {
        let center = Offset::new(8., 14. - radius);
        for rounded in [false, true] {
            let mut canvas = Canvas::default();
            if rounded {
                canvas.rrect(
                    RRect {
                        rect: Rect::from_origin_size(
                            center - Offset::new(radius, radius),
                            Size::new(radius * 2., radius * 2.),
                        ),
                        radii: CornerRadii::uniform(radius),
                    },
                    blue,
                );
            } else {
                canvas.draw_circle(center, radius, &Paint::new().color(blue));
            }
            canvas.draw_rect(
                Rect::from_origin_size(Offset::new(18., -3.), Size::new(2., 11.)),
                &Paint::new().color(red),
            );
            let root = ImageFiltered::new(
                ImageFilter::matrix(Affine::scale(0.5)),
                CustomPaint::new(size, canvas.finish()),
            )
            .unwrap();
            let frame = capture_sized(&mut renderer, root.into(), size);
            // The source circle ends at y=14; its scaled output is
            // transparent from y=7. Check the ink above it so dropping
            // the whole draw cannot pass the vacated-row assertion.
            assert!(frame.rgba8[7 * 20 * 4..].iter().all(|&byte| byte == 0));
            let last_row_ink = (6 * 20 + 4) * 4;
            assert_eq!(&frame.rgba8[last_row_ink..last_row_ink + 3], &[0, 0, 255]);
            assert!(frame.rgba8[last_row_ink + 3] >= 198);
            for y in 0..7 {
                for x in 7..20 {
                    let alpha = match x {
                        8 if y < 5 => red_edge[y],
                        9 if y < 5 => red_body[y],
                        _ => 0,
                    };
                    let expected = if alpha == 0 {
                        [0; 4]
                    } else {
                        [255, 0, 0, alpha]
                    };
                    let at = (y * 20 + x) * 4;
                    assert_eq!(
                        &frame.rgba8[at..at + 4],
                        &expected,
                        "radius {radius}, rounded {rounded}, at ({x},{y})"
                    );
                }
            }
        }
    }
}

#[test]
fn half_scale_keeps_glyph_ink_outside_the_shape_hull() {
    use incular_widgets::{Positioned, Stack};

    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = io.block_on(WgpuRenderer::new_headless()).unwrap();
    let size = Size::new(80., 60.);
    let family = "Matrix glyph overflow";
    register_application_font_as(
        family,
        include_bytes!("../../incular-assets/fonts/Inter-Regular.ttf").to_vec(),
    );
    let scene = Directionality::new(
        TextDirection::Ltr,
        Stack::new([
            Widget::from(
                Positioned::new(SizedBox::from_dimensions(
                    Some(40.),
                    Some(12.),
                    Some(ColoredBox::new(
                        Color::rgba(0, 0, 255, 255),
                        SizedBox::new(),
                    )),
                ))
                .left(0.)
                .top(0.),
            ),
            Widget::from(
                Positioned::new(
                    Text::new("ink").style(
                        TextStyle::new()
                            .font_family(family)
                            .font_size(16.)
                            .color(Color::WHITE),
                    ),
                )
                .left(0.)
                .top(40.),
            ),
        ]),
    );
    let root = ImageFiltered::new(ImageFilter::matrix(Affine::scale(0.5)), scene).unwrap();
    let frame = capture_sized(&mut renderer, root.into(), size);
    assert!(
        frame.rgba8[18 * 80 * 4..30 * 80 * 4]
            .as_chunks::<4>()
            .0
            .iter()
            .any(|p| p[0] > 0 && p[3] > 0)
    );
}

#[test]
fn nearest_matrix_filters_cull_remote_ink_without_cutting_visible_pixels() {
    use incular_core::Rect;
    use incular_rendering::{Canvas, FilterQuality, Paint};
    use incular_widgets::CustomPaint;

    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = io.block_on(WgpuRenderer::new_headless()).unwrap();
    let size = Size::new(20., 16.);
    let color = Color::from_argb32(0xff508050);
    for (shift, x_end) in [(5., 12), (-3., 4)] {
        let mut canvas = Canvas::default();
        canvas.draw_rect(
            Rect::from_origin_size(Offset::new(-32_768., 4.), Size::new(32_775., 8.)),
            &Paint::new().color(color),
        );
        let child = CustomPaint::new(size, canvas.finish());
        let matrix = ImageFilter::matrix_with_quality(
            Affine::translation(Offset::new(shift, 2.)),
            FilterQuality::None,
        );
        let mut tree = WidgetTree::new();
        let boundary = tree
            .mount(RepaintBoundary::new(ImageFiltered::new(matrix, child).unwrap()).into())
            .unwrap();
        tree.layout(Constraints::tight(size)).unwrap();
        tree.update_compositor(Instant::now()).unwrap();
        let _ = tree.paint();
        for scale in [1, 2] {
            let capture = tree
                .record_repaint_boundary_for_image(boundary, f64::from(scale))
                .unwrap();
            let frame = renderer.capture_layer_image(&capture).unwrap();
            assert_eq!((frame.width, frame.height), (20 * scale, 16 * scale));
            for (index, pixel) in frame.rgba8.as_chunks::<4>().0.iter().enumerate() {
                let x = index as u32 % frame.width;
                let y = index as u32 / frame.width;
                let expected = if x < x_end * scale && (6 * scale..14 * scale).contains(&y) {
                    [0x50, 0x80, 0x50, 0xff]
                } else {
                    [0; 4]
                };
                assert_eq!(*pixel, expected, "shift={shift} scale={scale} ({x},{y})");
            }
        }
    }
}

#[test]
fn rotated_affines_keep_the_transparent_reconstruction_boundary() {
    use incular_rendering::FilterQuality;
    use incular_widgets::{Positioned, Stack};

    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = match io.block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for matrix filter readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let positions = [(7, 7), (8, 7), (7, 9), (7, 10), (19, 9), (7, 13), (10, 12)];
    for (quality, expected, tolerance) in [
        (
            FilterQuality::Medium,
            [24_u8, 234, 112, 152, 184, 255, 255],
            6,
        ),
        (FilterQuality::Low, [24_u8, 231, 113, 157, 182, 255, 255], 2),
    ] {
        let color = Widget::box_(Size::new(12., 8.), Color::rgba(0, 0, 255, 255));
        let filter =
            ImageFilter::matrix_with_quality(Affine::rotation(std::f32::consts::PI / 18.), quality);
        let child = ImageFiltered::new(filter, color).unwrap();
        let positioned = Positioned::new(child)
            .left(8.)
            .top(7.)
            .width(12.)
            .height(8.);
        let root = Directionality::new(TextDirection::Ltr, Stack::new([positioned]));
        let mut tree = WidgetTree::new();
        let boundary = tree.mount(RepaintBoundary::new(root).into()).unwrap();
        tree.layout(Constraints::tight(Size::new(24., 24.)))
            .unwrap();
        tree.update_compositor(Instant::now()).unwrap();
        let _ = tree.paint();
        let scene = tree
            .record_repaint_boundary_for_image(boundary, 1.)
            .unwrap();
        let frame = renderer.capture_layer_image(&scene).unwrap();
        let alpha = positions.map(|(x, y)| frame.rgba8[4 * (y * 24 + x) + 3]);
        for ((point, actual), target) in positions.into_iter().zip(alpha).zip(expected) {
            let permitted = if target == 0 || target == 255 {
                0
            } else {
                tolerance
            };
            assert!(
                actual.abs_diff(target) <= permitted,
                "{quality:?} at {point:?}: alpha {actual}, pinned {target}; all {alpha:?}"
            );
            if target > 0 {
                let at = 4 * (point.1 * 24 + point.0);
                assert_eq!(&frame.rgba8[at..at + 3], &[0, 0, 255]);
            }
        }
        assert_eq!(&frame.rgba8[0..4], &[0, 0, 0, 0]);
    }
}

#[test]
fn medium_minification_keeps_axis_aligned_solid_edges_opaque() {
    use incular_widgets::{Positioned, Stack};

    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = match io.block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for mip edge readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let samples = [
        (0, 0),
        (1, 0),
        (1, 1),
        (1, 7),
        (1, 8),
        (1, 15),
        (1, 16),
        (7, 1),
        (8, 1),
        (15, 1),
        (16, 1),
    ];
    for (sx, sy, expected) in [
        (0.25, 1., [255, 255, 255, 255, 255, 255, 0, 255, 0, 0, 0]),
        (0.5, 0.5, [255, 255, 255, 255, 0, 0, 0, 255, 255, 255, 0]),
    ] {
        let rect = Widget::box_(Size::new(32., 16.), Color::rgba(0, 0, 255, 255));
        let filter =
            ImageFiltered::new(ImageFilter::matrix(Affine::scale_non_uniform(sx, sy)), rect)
                .unwrap();
        let root = Stack::new([Positioned::new(filter)
            .left(0.)
            .top(0.)
            .width(32.)
            .height(16.)])
        .alignment(Alignment::TOP_LEFT);
        let mut tree = WidgetTree::new();
        let boundary = tree.mount(RepaintBoundary::new(root).into()).unwrap();
        tree.layout(Constraints::tight(Size::new(40., 24.)))
            .unwrap();
        tree.update_compositor(Instant::now()).unwrap();
        let _ = tree.paint();
        let scene = tree
            .record_repaint_boundary_for_image(boundary, 1.)
            .unwrap();
        let frame = renderer.capture_layer_image(&scene).unwrap();
        for ((x, y), alpha) in samples.into_iter().zip(expected) {
            let at = (y * 40 + x) * 4;
            let pixel = if alpha == 0 {
                [0, 0, 0, 0]
            } else {
                [0, 0, 255, 255]
            };
            assert_eq!(
                &frame.rgba8[at..at + 4],
                &pixel,
                "({sx}, {sy}) at ({x}, {y})"
            );
        }
    }
}

#[test]
fn half_scale_odd_capture_preserves_the_pinned_origin_and_edge_footprint() {
    use incular_core::Rect;
    use incular_rendering::{DisplayList, PaintCommand};
    use incular_widgets::{Clip, CustomPaint, Positioned, Stack};

    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = match io.block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for matrix crop readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let rect = |x, y, w, h| Rect::from_origin_size(Offset::new(x, y), Size::new(w, h));
    for (extension, expected) in [
        (
            None,
            [
                [255, 255, 255, 255, 0, 0, 0],
                [255, 255, 255, 255, 0, 0, 0],
                [0; 7],
            ],
        ),
        (
            Some(rect(31., -3., 2., 1.)),
            [
                [235, 255, 255, 255, 0, 0, 0],
                [221, 238, 238, 238, 0, 0, 0],
                [41, 48, 48, 48, 0, 0, 0],
            ],
        ),
        (
            Some(rect(31., 9., 2., 1.)),
            [
                [255, 255, 255, 255, 0, 0, 0],
                [238, 238, 238, 238, 57, 0, 0],
                [48, 48, 48, 48, 56, 0, 0],
            ],
        ),
        (
            Some(rect(-3., 0., 1., 1.)),
            [
                [255, 255, 255, 255, 0, 0, 0],
                [255, 255, 255, 255, 0, 0, 0],
                [0; 7],
            ],
        ),
    ] {
        let mut list = DisplayList::new();
        list.push(PaintCommand::Rect {
            rect: rect(0., 0., 32., 8.),
            color: Color::rgba(0, 0, 255, 255),
        });
        if let Some(extra) = extension {
            list.push(PaintCommand::Rect {
                rect: extra,
                color: Color::rgba(255, 0, 0, 255),
            });
        }
        let source = CustomPaint::new(Size::new(32., 8.), list);
        let filtered = ImageFiltered::new(ImageFilter::matrix(Affine::scale(0.5)), source).unwrap();
        let root = Stack::new([Positioned::new(filtered)
            .left(0.)
            .top(0.)
            .width(32.)
            .height(8.)])
        .clip_behavior(Clip::None);
        let mut tree = WidgetTree::new();
        let boundary = tree.mount(RepaintBoundary::new(root).into()).unwrap();
        tree.layout(Constraints::tight(Size::new(24., 12.)))
            .unwrap();
        tree.update_compositor(Instant::now()).unwrap();
        let _ = tree.paint();
        let scene = tree
            .record_repaint_boundary_for_image(boundary, 1.)
            .unwrap();
        let frame = renderer.capture_layer_image(&scene).unwrap();
        for (x, target_column) in [2, 15, 16].into_iter().zip(expected) {
            for (y, target) in target_column.into_iter().enumerate() {
                let alpha = frame.rgba8[(y * 24 + x) * 4 + 3];
                let tolerance = if target == 0 || target == 255 { 0 } else { 3 };
                assert!(
                    alpha.abs_diff(target) <= tolerance,
                    "{extension:?} at ({x},{y}): alpha {alpha}, pinned {target}"
                );
            }
        }
    }
}

#[test]
fn exact_half_scale_truncates_premultiplied_box_averages() {
    use incular_widgets::{Positioned, Stack};

    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = io.block_on(WgpuRenderer::new_headless()).unwrap();
    let red = |r| [r, 0, 0, 255];
    let blue = |a| [0, 0, 255, a];
    let source = [
        red(0),
        red(2),
        blue(255),
        blue(255),
        red(0),
        red(0),
        blue(0),
        blue(0),
        [255, 0, 0, 255],
        blue(129),
        blue(9),
        blue(1),
        [255, 0, 0, 65],
        [0; 4],
        blue(0),
        blue(1),
    ]
    .concat();
    let image = incular_image::ImageHandle::from_rgba8(4, 4, source).unwrap();
    let bitmap = RawImage::new()
        .image(image)
        .alignment(Alignment::TOP_LEFT)
        .filter_quality(incular_rendering::FilterQuality::None);
    let filtered = ImageFiltered::new(ImageFilter::matrix(Affine::scale(0.5)), bitmap).unwrap();
    let mut tree = WidgetTree::new();
    let boundary = tree
        .mount(
            RepaintBoundary::new(Stack::new([Positioned::new(filtered)
                .left(2.)
                .top(2.)
                .width(4.)
                .height(4.)]))
            .into(),
        )
        .unwrap();
    tree.layout(Constraints::tight(Size::new(8., 8.))).unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    let _ = tree.paint();
    let scene = tree
        .record_repaint_boundary_for_image(boundary, 1.)
        .unwrap();
    let frame = renderer.capture_layer_image(&scene).unwrap();
    for y in 0..8 {
        for x in 0..8 {
            let at = (y * 8 + x) * 4;
            let expected = match (x, y) {
                (2, 2) => red(0),
                (3, 2) => blue(127),
                (2, 3) => [182, 0, 73, 112],
                (3, 3) => blue(2),
                _ => [0; 4],
            };
            assert_eq!(frame.rgba8[at..at + 4], expected, "at {x},{y}");
        }
    }
}

#[test]
fn half_scale_interior_blue_edge_with_an_offscreen_sibling() {
    use incular_widgets::{Clip, Positioned, Stack};

    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = match io.block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for subtree fringe readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    for marker in [false, true] {
        let blue = Widget::box_(Size::new(16., 16.), Color::rgba(0, 0, 255, 255));
        let mut children = vec![
            Positioned::new(blue)
                .left(8.)
                .top(16.)
                .width(16.)
                .height(16.),
        ];
        if marker {
            let red = Widget::box_(Size::new(2., 1.), Color::rgba(255, 0, 0, 255));
            children.push(Positioned::new(red).left(0.).top(-1.).width(2.).height(1.));
        }
        let filtered = ImageFiltered::new(
            ImageFilter::matrix(Affine::scale(0.5)),
            Stack::new(children).clip_behavior(Clip::None),
        )
        .unwrap();
        let root = Align::new(
            Alignment::TOP_LEFT,
            SizedBox::from_dimensions(Some(40.), Some(40.), Some(filtered)),
        );
        let frame = capture_page(&mut renderer, root.into());
        let samples = [14, 15, 16, 17].map(|y| {
            let at = 4 * (y * 800 + 8);
            <[u8; 4]>::try_from(&frame.rgba8[at..at + 4]).unwrap()
        });
        assert_eq!(
            samples,
            [[0, 0, 255, 255], [0, 0, 255, 255], [0; 4], [0; 4]],
            "upper marker {marker}"
        );
    }
}
