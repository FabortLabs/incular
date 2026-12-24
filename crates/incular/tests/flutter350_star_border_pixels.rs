#![cfg(all(feature = "vulkan", any(target_os = "linux", target_os = "windows")))]

use std::rc::Rc;

use incular_config::Constraints;
use incular_core::{Color, Size, time::Instant};
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    BorderRadius, BorderSide, BorderStyle, CircleBorder, DecoratedShapeBox, Radius,
    RepaintBoundary, RoundedRectangleBorder, ShapeBorder, ShapeDecoration, SizedBox, StadiumBorder,
    StarBorder, Widget, internal::WidgetTree,
};

fn fixtures() -> Vec<(&'static str, StarBorder)> {
    let star = StarBorder::new();
    let polygon = StarBorder::polygon();
    let red = Color::from_argb32(0xffff0000);
    let line = BorderSide::solid(red, 1.);
    let thick = BorderSide::solid(red, 10.);
    let center = BorderSide {
        stroke_align: 0.,
        ..line
    };
    let outside = BorderSide {
        stroke_align: 1.,
        ..line
    };
    let none = BorderSide::new(Color::BLACK, 1., BorderStyle::None);
    vec![
        ("basic_star", star),
        ("basic_polygon", polygon),
        ("points_6", star.points(6.)),
        ("points_2", star.points(2.)),
        ("inner_radius_0", star.inner_radius_ratio(0.)),
        ("inner_radius_20", star.inner_radius_ratio(0.2)),
        ("inner_radius_70", star.inner_radius_ratio(0.7)),
        ("point_rounding_20", star.point_rounding(0.2)),
        ("point_rounding_70", star.point_rounding(0.7)),
        ("point_rounding_100", star.point_rounding(1.)),
        ("valley_rounding_20", star.valley_rounding(0.2)),
        ("valley_rounding_70", star.valley_rounding(0.7)),
        ("valley_rounding_100", star.valley_rounding(1.)),
        ("squash_2", star.squash(0.2)),
        ("squash_7", star.squash(0.7)),
        ("squash_10", star.squash(1.)),
        ("rotate_27", star.rotation(27.)),
        ("rotate_270", star.rotation(270.)),
        ("rotate_360", star.rotation(360.)),
        ("side_none", star.side(none)),
        ("side_1", star.side(line)),
        ("side_10", star.side(thick)),
        ("side_align_center", star.side(center)),
        ("side_align_outside", star.side(outside)),
        ("poly_sides_6", polygon.points(6.)),
        ("poly_sides_2", polygon.points(2.)),
        ("poly_point_rounding_20", polygon.point_rounding(0.2)),
        ("poly_point_rounding_70", polygon.point_rounding(0.7)),
        ("poly_point_rounding_100", polygon.point_rounding(1.)),
        ("poly_squash_20", polygon.squash(0.2)),
        ("poly_squash_70", polygon.squash(0.7)),
        ("poly_squash_100", polygon.squash(1.)),
        ("poly_rotate_27", polygon.rotation(27.)),
        ("poly_rotate_270", polygon.rotation(270.)),
        ("poly_rotate_360", polygon.rotation(360.)),
        ("poly_side_none", polygon.side(none)),
        ("poly_side_1", polygon.side(line)),
        ("poly_side_10", polygon.side(thick)),
        ("poly_side_align_center", polygon.side(center)),
        ("poly_side_align_outside", polygon.side(outside)),
    ]
}

fn scene(shape: Rc<dyn ShapeBorder>) -> Widget {
    RepaintBoundary::new(DecoratedShapeBox::new(
        ShapeDecoration {
            color: Some(Color::BLACK),
            gradient: None,
            aligned_gradient: None,
            shadows: Vec::new(),
            image: None,
            shape,
        },
        SizedBox::new().width(200.).height(100.),
    ))
    .into()
}

#[test]
fn star_and_polygon_parameters_follow_the_pinned_raster() {
    check_raster(
        1.,
        fixtures()
            .into_iter()
            .map(|(name, shape)| (name, Rc::new(shape) as Rc<dyn ShapeBorder>)),
        include_bytes!(
            "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/star-border-parameter-coverage.zlib"
        ),
    );
}

#[test]
fn star_and_polygon_parameters_follow_the_original_3x_goldens() {
    check_raster(
        3.,
        fixtures()
            .into_iter()
            .map(|(name, shape)| (name, Rc::new(shape) as Rc<dyn ShapeBorder>)),
        include_bytes!(
            "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/star-border-original-parameters.zlib"
        ),
    );
}

#[test]
fn star_morphs_follow_the_pinned_raster_in_both_directions() {
    let star = StarBorder::new();
    let other: [(&str, Rc<dyn ShapeBorder>); 6] = [
        (
            "star",
            Rc::new(
                star.points(6.)
                    .point_rounding(0.5)
                    .valley_rounding(0.5)
                    .inner_radius_ratio(0.5)
                    .rotation(90.),
            ),
        ),
        ("circle", Rc::new(CircleBorder::default())),
        (
            "eccentric_circle",
            Rc::new(CircleBorder::default().with_eccentricity(0.6)),
        ),
        (
            "rect",
            Rc::new(RoundedRectangleBorder::new(
                BorderSide::NONE,
                BorderRadius::ZERO,
            )),
        ),
        (
            "rrect",
            Rc::new(RoundedRectangleBorder::new(
                BorderSide::NONE,
                BorderRadius::only(
                    Radius::ZERO,
                    Radius::ZERO,
                    Radius::circular(10.),
                    Radius::circular(10.),
                ),
            )),
        ),
        ("stadium", Rc::new(StadiumBorder::default())),
    ];
    let mut fixtures = Vec::new();
    for (label, other) in other {
        for reverse in [false, true] {
            for t in [0.2, 0.7, 1.] {
                let (direction, shape) = if reverse {
                    ("from", star.lerp_from(Some(other.as_ref()), t))
                } else {
                    ("to", star.lerp_to(Some(other.as_ref()), t))
                };
                let name = format!("{direction}_{label}_{t}");
                let shape = shape.expect("compatible star transition");
                let mut canvas = incular_rendering::Canvas::default();
                shape.paint(
                    &mut canvas,
                    incular_core::Rect::from_origin_size(
                        incular_core::Offset::ZERO,
                        Size::new(800., 600.),
                    ),
                );
                assert!(
                    canvas.finish().commands().is_empty(),
                    "{name}: no outline was requested"
                );
                fixtures.push((name, shape));
            }
        }
    }
    check_raster(
        3.,
        fixtures,
        include_bytes!(
            "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/star-border-morph-coverage.zlib"
        ),
    );
}

fn check_raster<N: AsRef<str>>(
    pixel_ratio: f32,
    fixtures: impl IntoIterator<Item = (N, Rc<dyn ShapeBorder>)>,
    mut frames: &[u8],
) {
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = match io.block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for star border readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let mut tree = WidgetTree::new();
    let boundary = tree.mount(scene(Rc::new(StarBorder::new()))).unwrap();
    let mut failures = Vec::new();
    for (name, shape) in fixtures {
        let name = name.as_ref();
        let take_u32 = |bytes: &[u8], i| u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap());
        let (width, height, len) = (
            take_u32(frames, 0),
            take_u32(frames, 4),
            take_u32(frames, 8),
        );
        let (encoded, rest) = frames[12..].split_at(len as usize);
        frames = rest;
        let expected = miniz_oxide::inflate::decompress_to_vec_zlib(encoded).unwrap();
        tree.update(boundary, scene(shape)).unwrap();
        tree.layout(Constraints::tight(Size::new(
            width as f32 / pixel_ratio,
            height as f32 / pixel_ratio,
        )))
        .unwrap();
        tree.update_compositor(Instant::now()).unwrap();
        let _ = tree.paint();
        let scene = tree
            .record_repaint_boundary_for_image(boundary, f64::from(pixel_ratio))
            .unwrap();
        let frame = renderer.capture_layer_image(&scene).unwrap();
        assert_eq!((frame.width, frame.height), (width, height), "{name}");
        assert_eq!(expected.len() * 4, frame.rgba8.len(), "{name}");
        let pixel = |source: &[u8], x: u32, y: u32| {
            let i = ((y * width + x) * 4) as usize;
            <[u8; 4]>::try_from(&source[i..i + 4]).unwrap()
        };
        let around = |x: u32, y: u32| {
            (y.saturating_sub(1)..=(y + 1).min(height - 1)).flat_map(move |yy| {
                (x.saturating_sub(1)..=(x + 1).min(width - 1)).map(move |xx| (xx, yy))
            })
        };
        let substantial_red = |[r, _, _, a]: [u8; 4]| u16::from(r) * u16::from(a) >= 96 * 255;
        let visible_red = |[r, _, _, a]: [u8; 4]| u16::from(r) * u16::from(a) >= 40 * 255;
        let mut first_bad = None;
        let mut stable = 0u32;
        let mut mismatched = 0u32;
        let mut stroke = 0u32;
        let mut unmatched_stroke = 0u32;
        for y in 0..height {
            for x in 0..width {
                let mask = expected[(y * width + x) as usize];
                let got = pixel(&frame.rgba8, x, y);
                let wanted = match mask & 7 {
                    1 => Some([0, 0, 0, 0]),
                    2 => Some([0, 0, 0, 255]),
                    3 => Some([255, 0, 0, 255]),
                    4 => {
                        // A sharp miter's AA fringe can extend into the
                        // second pixel without granting opaque coverage.
                        if got[3] > 127 {
                            first_bad.get_or_insert((x, y, [0, 0, 0, 0], got));
                            mismatched += 1;
                        }
                        None
                    }
                    _ => None,
                };
                if let Some(wanted) = wanted {
                    stable += 1;
                    let surface_edge = x == 0 || y == 0 || x + 1 == width || y + 1 == height;
                    // A contour tangent to the capture boundary can lose
                    // a fractional AA sample where the path meets the
                    // physical clip. Keep interiors exact. The 3x pass
                    // allows up to 8/255 alpha on that outermost row/column.
                    let minimum_edge_alpha = if pixel_ratio == 1. { 253 } else { 247 };
                    let tiny_clip_delta = surface_edge
                        && wanted[3] == 255
                        && wanted[..3] == got[..3]
                        && got[3] >= minimum_edge_alpha;
                    if wanted != got && !tiny_clip_delta {
                        first_bad.get_or_insert((x, y, wanted, got));
                        mismatched += 1;
                    }
                }
                if mask & 16 != 0 {
                    stroke += 1;
                    unmatched_stroke += u32::from(
                        !around(x, y).any(|(xx, yy)| visible_red(pixel(&frame.rgba8, xx, yy))),
                    );
                }
                if substantial_red(got) {
                    stroke += 1;
                    unmatched_stroke += u32::from(
                        !around(x, y).any(|(xx, yy)| expected[(yy * width + xx) as usize] & 8 != 0),
                    );
                }
            }
        }
        assert!(
            stable > width * height / 2,
            "{name} stable interior: {stable}"
        );
        if mismatched != 0 || unmatched_stroke != 0 {
            failures.push((
                name.to_owned(),
                stable,
                mismatched,
                first_bad,
                stroke,
                unmatched_stroke,
            ));
        }
    }
    assert!(frames.is_empty(), "extra pinned raster frames");
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn every_visible_star_and_polygon_stroke_has_a_mesh() {
    use incular_rendering::{FillRule, PaintCommand};
    for (name, shape) in fixtures()
        .into_iter()
        .filter(|(name, _)| name.contains("side_") && !name.ends_with("none"))
    {
        let output = ShapeDecoration::new(shape)
            .color(Color::BLACK)
            .paint(Size::new(800., 600.));
        let (path, stroke) = output
            .commands()
            .iter()
            .find_map(|cmd| match cmd {
                PaintCommand::StrokePath { path, stroke, .. } => Some((path, *stroke)),
                _ => None,
            })
            .unwrap_or_else(|| panic!("no stroke command: {name}"));
        let mesh = incular_wgpu::tessellate_path(path, FillRule::NonZero, Some(stroke))
            .unwrap_or_else(|| panic!("outline dropped before rendering: {name}"));
        assert!(!mesh.indices.is_empty(), "{name}");
    }
}

#[test]
fn rounded_star_tip_coverage_near_the_physical_viewport_edge() {
    use incular_core::{Offset, Transform as Affine};
    use incular_widgets::Transform;

    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = match io.block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for rounded star readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    for (offset, edge, column, tolerance) in [
        (0., [238, 241, 245, 255, 255, 255], [255, 255, 255, 255], 8),
        (
            1. / 12.,
            [173, 176, 180, 183, 187, 191],
            [191, 255, 255, 255],
            2,
        ),
        (
            1. / 6.,
            [109, 112, 116, 119, 123, 127],
            [127, 255, 255, 255],
            2,
        ),
        (2. / 3., [0; 6], [0, 0, 255, 255], 2),
    ] {
        let root = RepaintBoundary::new(Transform::new(
            Affine::translation(Offset::new(0., offset)),
            DecoratedShapeBox::new(
                ShapeDecoration {
                    color: Some(Color::BLACK),
                    shape: Rc::new(StarBorder::new().point_rounding(1.)),
                    gradient: None,
                    aligned_gradient: None,
                    shadows: Vec::new(),
                    image: None,
                },
                SizedBox::expand(),
            ),
        ));
        let mut tree = WidgetTree::new();
        let node = tree.mount(root.into()).unwrap();
        tree.layout(Constraints::tight(Size::new(800., 600.)))
            .unwrap();
        tree.update_compositor(Instant::now()).unwrap();
        let _ = tree.paint();
        let scene = tree.record_repaint_boundary_for_image(node, 3.).unwrap();
        let frame = renderer.capture_layer_image(&scene).unwrap();
        let alpha = |x: usize, y: usize| frame.rgba8[4 * (y * 2400 + x) + 3];
        assert_eq!((frame.width, frame.height), (2400, 1800));
        for (index, expected) in edge.into_iter().enumerate() {
            let (left, right) = (1194 + index, 1205 - index);
            let coverage = alpha(left, 0);
            // A graphics card may round the two sides apart by one step.
            assert!(
                coverage.abs_diff(alpha(right, 0)) <= 1,
                "asymmetric tip at {offset}, {left}"
            );
            assert!(
                coverage.abs_diff(expected) <= tolerance,
                "row at {offset}, {left}: {coverage} vs {expected}"
            );
        }
        for (y, expected) in column.into_iter().enumerate() {
            assert!(
                alpha(1200, y).abs_diff(expected) <= 2,
                "center at {offset}, row {y}"
            );
        }
        if offset == 0. {
            assert!(alpha(1198, 0) >= 250 && alpha(1201, 0) >= 250);
        }
    }
}

#[test]
fn rounded_star_tip_survives_an_integer_translation_and_hard_clip() {
    use std::sync::Arc;

    use incular_core::{Offset, Rect, Transform};
    use incular_rendering::{Canvas, ClipOp, FillRule};
    use incular_widgets::CustomPaint;

    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = match io.block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for clipped star readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(800., 600.));
    let path = Arc::new(StarBorder::new().point_rounding(1.).outer_path(bounds));
    for (shift, clipped) in [(0, false), (6, false), (6, true), (30, false), (30, true)] {
        let origin = Offset::new(0., shift as f32 / 3.);
        let mut canvas = Canvas::default();
        if clipped {
            canvas.save_clip_rect(
                Rect::from_origin_size(origin, bounds.size),
                ClipOp::Intersect,
                false,
            );
        }
        canvas.save_transform(Transform::translation(origin));
        canvas.fill_path(path.clone(), Color::BLACK, FillRule::NonZero);
        canvas.restore();
        if clipped {
            canvas.restore();
        }
        let size = Size::new(800., 600. + origin.y);
        let mut tree = WidgetTree::new();
        let node = tree
            .mount(RepaintBoundary::new(CustomPaint::new(size, canvas.finish())).into())
            .unwrap();
        tree.layout(Constraints::tight(size)).unwrap();
        tree.update_compositor(Instant::now()).unwrap();
        let _ = tree.paint();
        let scene = tree.record_repaint_boundary_for_image(node, 3.).unwrap();
        let frame = renderer.capture_layer_image(&scene).unwrap();
        assert_eq!((frame.width, frame.height), (2400, 1800 + shift));
        let alpha = |x, y| frame.rgba8[((y * frame.width + x) * 4 + 3) as usize];
        let reference = if shift == 0 || clipped {
            [219, 223, 227, 230, 234, 238, 241, 245, 255, 255, 255]
        } else {
            [218, 222, 226, 229, 233, 237, 240, 244, 247, 255, 255]
        };
        let expected_row = reference.into_iter().chain(reference.into_iter().rev());
        for (x, expected) in (1189..1211).zip(expected_row) {
            let coverage = alpha(x, shift);
            assert!(
                coverage.abs_diff(expected) <= 8,
                "shift {shift}, clipped {clipped}, x {x}: {coverage} vs {expected}"
            );
            assert_eq!(coverage, alpha(2399 - x, shift));
            if clipped {
                assert_eq!(alpha(x, shift - 1), 0, "hard clip leaked at x {x}");
            }
        }
    }
}
