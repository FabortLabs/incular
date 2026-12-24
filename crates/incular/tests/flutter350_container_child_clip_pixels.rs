#![cfg(all(
    any(feature = "gl", feature = "vulkan"),
    any(target_os = "linux", target_os = "windows")
))]

//! WGPU readback of the neutral Container's independently scoped child clip.

use incular_config::{Clip, Constraints};
use incular_core::{Color, Offset, Rect, Size, time::Instant};
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    BorderRadius, BoxDecoration, BoxShadow, BoxShape, ClipPath, ColoredBox, Container, Padding,
    RepaintBoundary, SizedBox, Widget, internal::WidgetTree,
};

fn renderer() -> Option<WgpuRenderer> {
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    match io.block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => Some(renderer),
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for Container readback: {error}");
            None
        }
        Err(error) => panic!("Required WGPU renderer unavailable: {error}"),
    }
}

fn capture(renderer: &mut WgpuRenderer, size: (u32, u32), contents: impl Into<Widget>) -> Vec<u8> {
    capture_with_box_shadow_debug(renderer, size, contents, false)
}

fn capture_with_box_shadow_debug(
    renderer: &mut WgpuRenderer,
    size: (u32, u32),
    contents: impl Into<Widget>,
    disable_blur: bool,
) -> Vec<u8> {
    let mut tree = WidgetTree::new();
    tree.set_debug_disable_box_shadow_blur(disable_blur);
    let boundary = tree.mount(RepaintBoundary::new(contents).into()).unwrap();
    tree.layout(Constraints::tight(Size::new(size.0 as f32, size.1 as f32)))
        .unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    let _ = tree.paint();
    let scene = tree
        .record_repaint_boundary_for_image(boundary, 1.)
        .unwrap();
    let frame = renderer.capture_layer_image(&scene).unwrap();
    assert_eq!((frame.width, frame.height), size);
    frame.rgba8
}

fn pixel(frame: &[u8], width: usize, x: usize, y: usize) -> [u8; 4] {
    let start = (width * y + x) * 4;
    frame[start..start + 4].try_into().unwrap()
}

#[test]
fn hard_clipping_only_masks_the_child_without_adding_a_border() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let flutter_left = [
        45, 41, 38, 36, 34, 33, 32, 30, 29, 28, 27, 27, 26, 25, 24, 24, 23, 23, 22, 22, 22, 21, 21,
        21, 21, 20, 20, 20, 20, 20,
    ];
    let decoration = BoxDecoration::new().shape(BoxShape::Circle);
    let child = ColoredBox::empty(Color::rgba(0, 255, 0, 255));
    let rect = Rect::from_origin_size(Offset::ZERO, Size::new(100., 60.));
    let path = decoration.clip_path(rect);

    let variants: [(&str, Widget); 3] = [
        (
            "none",
            Container::new()
                .decoration(decoration.clone())
                .child(child.clone())
                .into(),
        ),
        (
            "analytic",
            Container::new()
                .decoration(decoration)
                .clip_behavior(Clip::HardEdge)
                .child(child.clone())
                .into(),
        ),
        (
            "path",
            ClipPath::new(path, child)
                .clip_behavior(Clip::HardEdge)
                .into(),
        ),
    ];
    for (variant, widget) in variants {
        let frame = capture(
            &mut renderer,
            (100, 60),
            ColoredBox::new(Color::WHITE, widget),
        );
        for (y, flutter_left) in flutter_left
            .into_iter()
            .chain(flutter_left.into_iter().rev())
            .enumerate()
        {
            for x in 0..100 {
                let pixel = pixel(&frame, 100, x, y);
                let green = [0, 255, 0, 255];
                let white = [255; 4];
                let inside = variant == "none" || (flutter_left..(100 - flutter_left)).contains(&x);
                let expected = if inside { green } else { white };
                assert_eq!(pixel, expected, "{variant} pixel ({x},{y})");
            }
        }
    }
}

#[test]
fn child_clip_leaves_every_decoration_shadow_pixel_unchanged() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    // Flutter's golden binding strips the blur mask. Use zero blur to
    // compare that endpoint and separately exercise production blur.
    for blur_radius in [0., 20.] {
        let [unclipped, clipped] = [Clip::None, Clip::HardEdge].map(|clip| {
            capture(
                &mut renderer,
                (110, 110),
                Padding::all(
                    30.,
                    Container::new()
                        .decoration(
                            BoxDecoration::new()
                                .color(Color::from_argb32(0xfff44336))
                                .border_radius(BorderRadius::circular(30.))
                                .box_shadow([BoxShadow {
                                    color: Color::from_argb32(0xff2196f3),
                                    spread_radius: 10.,
                                    blur_radius,
                                    ..BoxShadow::default()
                                }]),
                        )
                        .clip_behavior(clip)
                        .child(SizedBox::square(50.)),
                ),
            )
        });
        assert_eq!(pixel(&clipped, 110, 55, 55), [244, 67, 54, 255]);
        let [r, g, b, a] = pixel(&clipped, 110, 55, 20);
        if blur_radius == 0. {
            assert_eq!([r, g, b, a], [33, 150, 243, 255]);
        } else {
            assert!(
                b > r && (1..255).contains(&a),
                "outside-shadow sample = [{r}, {g}, {b}, {a}]"
            );
        }
        assert!(
            clipped == unclipped,
            "adding the child clip changed {} of 12100 shadow and fill pixels",
            clipped
                .as_chunks::<4>()
                .0
                .iter()
                .zip(unclipped.as_chunks::<4>().0.iter())
                .filter(|(a, b)| a != b)
                .count()
        );
    }
}

#[cfg(debug_assertions)]
#[test]
fn original_container_child_clip_keeps_its_whole_shadow() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let scene = |clip| {
        Padding::all(
            30.,
            Container::new()
                .clip_behavior(clip)
                .decoration(
                    BoxDecoration::new()
                        .border_radius(BorderRadius::circular(30.))
                        .color(Color::from_argb32(0xfff44336))
                        .box_shadow([BoxShadow::new(
                            Color::from_argb32(0xff2196f3),
                            Offset::ZERO,
                            20.,
                            10.,
                        )]),
                )
                .child(SizedBox::square(50.)),
        )
    };
    let clipped =
        capture_with_box_shadow_debug(&mut renderer, (800, 600), scene(Clip::HardEdge), true);
    let unclipped =
        capture_with_box_shadow_debug(&mut renderer, (800, 600), scene(Clip::None), true);
    assert_eq!(
        clipped, unclipped,
        "the empty child's clip altered its decoration"
    );
    if let Some(path) = std::env::var_os("INCULAR_CONTAINER_ORIGINAL_CAPTURE") {
        std::fs::write(path, &clipped).unwrap();
    }
    let reference = incular_image::ImageHandle::embedded(include_bytes!(
        "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/container.clipBehaviour.with.shadow.png"
    ))
    .unwrap();
    let decoded = reference.decoded();
    let expected = decoded.pixels();
    assert_eq!(clipped.len(), expected.len());
    let near_arc = |x: f32, y: f32, inset: f32| {
        let radius = 30.;
        let dx = (x - 400.).abs() - (400. - inset - radius);
        let dy = (y - 300.).abs() - (300. - inset - radius);
        dx > 0. && dy > 0. && (dx.hypot(dy) - radius).abs() <= 0.71
    };
    let premultiplied = |rgba: &[u8], channel: usize| {
        if channel == 3 {
            u32::from(rgba[3])
        } else {
            (u32::from(rgba[channel]) * u32::from(rgba[3]) + 127) / 255
        }
    };
    let mut differing = 0;
    let mut maximum = 0;
    let mut total = 0;
    for (index, (actual, expected)) in clipped
        .as_chunks::<4>()
        .0
        .iter()
        .zip(expected.as_chunks::<4>().0.iter())
        .enumerate()
    {
        if actual == expected {
            continue;
        }
        let (x, y) = (index % 800, index / 800);
        let (cx, cy) = (x as f32 + 0.5, y as f32 + 0.5);
        // No difference is allowed in either shape's solid interior,
        // along any straight edge, or outside the corner AA fringe.
        assert!(
            near_arc(cx, cy, 20.) || near_arc(cx, cy, 30.),
            "unexpected change at ({x}, {y}): actual {actual:?}, Flutter {expected:?}"
        );
        differing += 1;
        for channel in 0..4 {
            let diff = premultiplied(actual, channel).abs_diff(premultiplied(expected, channel));
            maximum = maximum.max(diff);
            total += diff;
        }
    }
    eprintln!("corner discrepancies: {differing} pixels, premultiplied max {maximum}, sum {total}");
    assert!(differing <= 480 && maximum <= 54 && total <= 18_000);
}

#[test]
fn a_box_decoration_color_sets_gradient_opacity_without_tinting() {
    use incular_rendering::{GradientStops, LinearGradient};

    let Some(mut renderer) = renderer() else {
        return;
    };
    let green = Color::rgba(0, 255, 0, 255);
    let ramp = LinearGradient::new(
        Offset::ZERO,
        Offset::new(16., 0.),
        GradientStops::even(&[green, green]),
    );
    let mut problems = Vec::new();
    for alpha in [None, Some(255), Some(128), Some(0)] {
        let mut decoration = BoxDecoration::new().gradient(ramp.clone());
        if let Some(alpha) = alpha {
            decoration = decoration.color(Color::rgba(255, 0, 0, alpha));
        }
        let expected = match alpha {
            Some(0) => [0; 4],
            alpha => [0, 255, 0, alpha.unwrap_or(255)],
        };
        for foreground in [false, true] {
            let container = Container::new().child(SizedBox::expand());
            let widget = if foreground {
                container.foreground_decoration(decoration.clone())
            } else {
                container.decoration(decoration.clone())
            };
            let actual = capture(&mut renderer, (16, 16), widget);
            if let Some((i, actual)) = actual
                .as_chunks::<4>()
                .0
                .iter()
                .enumerate()
                .find(|(_, actual)| **actual != expected)
            {
                problems.push(format!(
                    "alpha {alpha:?}, foreground {foreground}, pixel {i}: {actual:?} vs {expected:?}"
                ));
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn hard_oval_clip_matches_fractional_reference_scanlines() {
    use incular_core::Transform;
    use incular_rendering::{Canvas, ClipCoverage, FillRule, Path, RRect};
    use incular_widgets::CustomPaint;
    use std::sync::Arc;

    let Some(mut renderer) = renderer() else {
        return;
    };
    let reference: serde_json::Value = serde_json::from_str(include_str!(
        "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/hard-oval-clip/scanlines.json"
    ))
    .unwrap();
    let limited: serde_json::Value = serde_json::from_str(include_str!(
        "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/hard-oval-clip/trimmed-scanlines.json"
    ))
    .unwrap();
    let size = Size::new(100., 80.);
    let mut differences = Vec::new();
    for case in reference
        .as_array()
        .unwrap()
        .iter()
        .chain(limited.as_array().unwrap())
    {
        let [x, y, width, height] =
            std::array::from_fn(|i| case["rect"][i].as_f64().unwrap() as f32);
        let mut expected = vec![false; 100 * 80];
        for row in case["rows"].as_array().unwrap() {
            let index = |i: usize| row[i].as_u64().unwrap() as usize;
            expected[index(0) * 100 + index(1)..index(0) * 100 + index(2)].fill(true);
        }
        let reference_path = case["consumer"] == "path";
        let consumers: &[&str] = if reference_path {
            &["path"]
        } else if width == height {
            &["oval", "rrect"]
        } else {
            &["oval"]
        };
        let flips: &[(f32, f32)] = if case["name"] != "circle" {
            &[(1., 1.), (-1., 1.), (1., -1.), (-1., -1.)]
        } else {
            &[(1., 1.)]
        };
        for &consumer in consumers {
            for scale in [1., 2.] {
                for &(sx, sy) in flips {
                    let local_x = if sx < 0. { 100. - x - width } else { x };
                    let local_y = if sy < 0. { 80. - y - height } else { y };
                    let bounds = Rect::from_origin_size(
                        Offset::new(local_x / scale, local_y / scale),
                        Size::new(width / scale, height / scale),
                    );
                    let mut canvas = Canvas::default();
                    let outer = case["parent"].as_array().map(|values| {
                        let [x, y, w, h] =
                            std::array::from_fn(|i| values[i].as_f64().unwrap() as f32);
                        Rect::from_origin_size(Offset::new(x, y), Size::new(w, h))
                    });
                    if let Some(outer) = outer {
                        canvas.save_clip(outer);
                    }
                    let origin = Offset::new(
                        if sx < 0. { 100. } else { 0. },
                        if sy < 0. { 80. } else { 0. },
                    );
                    canvas.save_transform(
                        Transform::translation(origin)
                            .then(Transform::scale_non_uniform(sx * scale, sy * scale)),
                    );
                    match consumer {
                        "path" => {
                            let mut shape = Path::builder();
                            shape.add_oval(bounds);
                            canvas.save_clip_path(Arc::new(shape.build()), FillRule::NonZero);
                        }
                        "rrect" => canvas.save_clip_rrect_with_coverage(
                            RRect::uniform(bounds, width / (2. * scale)),
                            ClipCoverage::HardEdge,
                        ),
                        _ => canvas.save_clip_oval(bounds),
                    };
                    canvas.rect(
                        Rect::from_origin_size(Offset::ZERO, Size::new(100. / scale, 80. / scale)),
                        Color::rgba(0, 255, 0, 255),
                    );
                    canvas.restore();
                    canvas.restore();
                    if outer.is_some() {
                        canvas.restore();
                    }
                    let tessellations = renderer.counters().path_tessellation_cache_misses;
                    let max_stencil_depth = renderer.counters().stencil_depth_max;
                    let actual = capture(
                        &mut renderer,
                        (100, 80),
                        CustomPaint::new(size, canvas.finish()),
                    );
                    assert_eq!(
                        renderer.counters().path_tessellation_cache_misses,
                        tessellations
                    );
                    assert_eq!(renderer.counters().stencil_depth_max, max_stencil_depth);
                    let mismatches: Vec<_> = actual
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .zip(&expected)
                        .enumerate()
                        .filter_map(|(index, (rgba, &covered))| {
                            let pixel = if covered { [0, 255, 0, 255] } else { [0; 4] };
                            (*rgba != pixel).then_some((index % 100, index / 100, rgba[3]))
                        })
                        .collect();
                    if !mismatches.is_empty() {
                        differences.push(format!(
                        "{} {consumer} at {scale}× with axes ({sx},{sy}): {} pixels, first {:?}",
                        case["name"],
                        mismatches.len(),
                        mismatches[0]
                    ));
                    }
                }
            }
        }
    }
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}

#[test]
fn affine_hard_oval_clip_matches_pinned_scanline_coverage() {
    use incular_core::Transform;
    use incular_rendering::{Canvas, ClipCoverage, FillRule, Path, RRect};
    use incular_widgets::CustomPaint;
    use std::sync::Arc;

    let Some(mut renderer) = renderer() else {
        return;
    };
    let pinned: serde_json::Value = serde_json::from_str(include_str!(
        "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/hard-oval-clip/affine-scanlines.json"
    ))
    .unwrap();
    let target_size = Size::new(128., 128.);
    let mut failures = Vec::new();
    for case in pinned.as_array().unwrap() {
        let [w, h] = std::array::from_fn(|i| case["size"][i].as_f64().unwrap() as f32);
        let affine = std::array::from_fn(|i| case["affine"][i].as_f64().unwrap());
        let transform = Transform::from_coefficients(affine);
        let rect = Rect::from_origin_size(Offset::ZERO, Size::new(w, h));
        let representations: &[&str] = if case["consumer"] == "path" {
            &["path"]
        } else if w == h {
            &["oval", "rrect"]
        } else {
            &["oval"]
        };
        let mut mask = [false; 128 * 128];
        for row in case["rows"].as_array().unwrap() {
            let [y, start, stop] = std::array::from_fn(|i| row[i].as_u64().unwrap() as usize);
            mask[y * 128 + start..y * 128 + stop].fill(true);
        }
        for &kind in representations {
            let mut canvas = Canvas::default();
            let parent = case["parent"].as_array().map(|bounds| {
                let [l, t, r, b] = std::array::from_fn(|i| bounds[i].as_f64().unwrap() as f32);
                Rect::from_origin_size(Offset::new(l, t), Size::new(r - l, b - t))
            });
            if let Some(parent) = parent {
                canvas.save_clip(parent);
            }
            canvas.save_transform(transform);
            match kind {
                "path" => {
                    let mut builder = Path::builder();
                    builder.add_oval(rect);
                    canvas.save_clip_path(Arc::new(builder.build()), FillRule::NonZero);
                }
                "rrect" => {
                    canvas.save_clip_rrect_with_coverage(
                        RRect::uniform(rect, w * 0.5),
                        ClipCoverage::HardEdge,
                    );
                }
                _ => canvas.save_clip_oval(rect),
            }
            canvas.save_transform(transform.inverse().unwrap());
            canvas.rect(
                Rect::from_origin_size(Offset::new(-1., -1.), Size::new(130., 130.)),
                Color::rgba(0, 255, 0, 255),
            );
            canvas.restore();
            canvas.restore();
            canvas.restore();
            if parent.is_some() {
                canvas.restore();
            }
            let meshes = renderer.counters().path_tessellation_cache_misses;
            let actual = capture(
                &mut renderer,
                (128, 128),
                CustomPaint::new(target_size, canvas.finish()),
            );
            let mut differences = actual
                .as_chunks::<4>()
                .0
                .iter()
                .zip(mask)
                .enumerate()
                .filter(|(_, (rgba, covered))| {
                    **rgba != if *covered { [0, 255, 0, 255] } else { [0; 4] }
                });
            if let Some((pixel, (rgba, expected))) = differences.next() {
                failures.push(format!(
                    "{} {kind}: {} differ, initially at ({},{}) {rgba:?} vs {expected}",
                    case["name"],
                    1 + differences.count(),
                    pixel % 128,
                    pixel / 128,
                ));
            } else if renderer.counters().path_tessellation_cache_misses != meshes {
                failures.push(format!(
                    "{} {kind}: unexpectedly tessellated the clip",
                    case["name"]
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn affine_saved_oval_clip_matches_one_mask_application() {
    use incular_config::Alignment;
    use incular_core::Transform as Matrix;
    use incular_widgets::{Align, ClipOval, ClipShape, CustomClipper, Transform};
    struct Oval;
    impl CustomClipper for Oval {
        fn get_clip(&self, _: Size) -> ClipShape {
            ClipShape::Rect(Rect::from_origin_size(
                Offset::new(17., 19.),
                Size::new(48., 29.),
            ))
        }
    }
    let Some(mut renderer) = renderer() else {
        return;
    };
    let scene = |angle, clip, red_under_white| {
        let inner = ColoredBox::empty(Color::WHITE);
        let field = if red_under_white {
            Widget::from(ColoredBox::new(Color::rgba(255, 0, 0, 255), inner))
        } else {
            inner.into()
        };
        let oval = ClipOval::new(field)
            .custom_clipper(Oval)
            .clip_behavior(clip);
        let placement = Matrix::translation(Offset::new(64., 58.))
            .then(Matrix::rotation(angle))
            .then(Matrix::translation(Offset::new(-40., -32.)));
        Align::new(
            Alignment::TOP_LEFT,
            Transform::new(
                placement,
                SizedBox::new().width(80.).height(64.).child(oval),
            ),
        )
    };
    for angle in [0.63, -0.63, 1.] {
        let each = capture(
            &mut renderer,
            (128, 128),
            scene(angle, Clip::AntiAlias, true),
        );
        let saved = capture(
            &mut renderer,
            (128, 128),
            scene(angle, Clip::AntiAliasWithSaveLayer, true),
        );
        let white = capture(
            &mut renderer,
            (128, 128),
            scene(angle, Clip::AntiAlias, false),
        );
        assert_eq!(pixel(&saved, 128, 64, 58), [255; 4]);
        assert_eq!(pixel(&saved, 128, 0, 0), [0; 4]);
        let mut partial = 0;
        let mut red_fringe = 0;
        let mut differences = Vec::new();
        for (i, ((saved, white), each)) in saved
            .as_chunks::<4>()
            .0
            .iter()
            .zip(white.as_chunks::<4>().0.iter())
            .zip(each.as_chunks::<4>().0.iter())
            .enumerate()
        {
            if saved != white {
                differences.push((i % 128, i / 128, saved.to_vec(), white.to_vec()));
            }
            if saved[3] > 0 && saved[3] < 255 {
                partial += 1;
                if each[0] > each[1] {
                    red_fringe += 1;
                }
            }
        }
        assert!(
            differences.is_empty(),
            "rotation {angle}: {} differences; first {:?}",
            differences.len(),
            differences.first()
        );
        assert!(partial > 50, "saved clip unexpectedly binary at {angle}");
        assert!(
            red_fringe > 25,
            "per-draw clipping hid the red fringe at {angle}"
        );
    }
}

#[test]
fn canvas_saved_oval_clip_matches_one_mask_application_and_restores() {
    use incular_core::Transform;
    use incular_rendering::{Canvas, ClipCoverage};
    use incular_widgets::CustomPaint;

    let Some(mut renderer) = renderer() else {
        return;
    };
    let shape = Rect::from_origin_size(Offset::new(17., 19.), Size::new(48., 29.));
    let field = Rect::from_origin_size(Offset::ZERO, Size::new(80., 64.));
    let target = Size::new(128., 128.);
    let make = |placement, coverage, double_draw| {
        let mut canvas = Canvas::default();
        canvas.save_transform(placement);
        canvas.save_clip_oval_with_coverage(shape, coverage);
        if double_draw {
            canvas.rect(field, Color::rgba(255, 0, 0, 255));
        }
        canvas.rect(field, Color::WHITE);
        canvas.restore();
        canvas.restore();
        canvas.rect(
            Rect::from_origin_size(Offset::new(3., 5.), Size::new(7., 11.)),
            Color::rgba(0, 255, 0, 255),
        );
        CustomPaint::new(target, canvas.finish())
    };
    for angle in [0., 0.63, -0.63] {
        let placement = Transform::translation(Offset::new(64., 58.))
            .then(Transform::rotation(angle))
            .then(Transform::translation(Offset::new(-40., -32.)));
        let saved = capture(
            &mut renderer,
            (128, 128),
            make(placement, ClipCoverage::AntiAliasWithSaveLayer, true),
        );
        let one = capture(
            &mut renderer,
            (128, 128),
            make(placement, ClipCoverage::AntiAlias, false),
        );
        let each = capture(
            &mut renderer,
            (128, 128),
            make(placement, ClipCoverage::AntiAlias, true),
        );
        assert_eq!(pixel(&saved, 128, 6, 9), [0, 255, 0, 255]);
        assert_eq!(pixel(&saved, 128, 64, 58), [255; 4]);
        assert_eq!(pixel(&saved, 128, 0, 0), [0; 4]);
        assert!(
            each.as_chunks::<4>()
                .0
                .iter()
                .any(|px| px[0] > px[1] && px[3] < 255)
        );
        let different = saved
            .as_chunks::<4>()
            .0
            .iter()
            .zip(one.as_chunks::<4>().0.iter())
            .position(|(a, b)| a != b);
        assert_eq!(different, None, "Canvas oval isolation at {angle} radians");
    }
}

#[test]
fn canvas_saved_rounded_clip_matches_the_composited_subtree() {
    use incular_core::Transform;
    use incular_rendering::{Canvas, ClipCoverage, CornerRadii, RRect};
    use incular_widgets::CustomPaint;

    let Some(mut renderer) = renderer() else {
        return;
    };
    let clip = RRect::new(
        Rect::from_origin_size(Offset::new(7.25, 8.75), Size::new(30., 22.)),
        CornerRadii {
            top_left: 9.,
            top_right: 2.,
            bottom_right: 6.,
            bottom_left: 4.,
        },
    );
    let field = Rect::from_origin_size(Offset::ZERO, Size::new(46., 40.));
    let target = Size::new(96., 88.);
    for factor in [1., 1.5] {
        let mut frame = |coverage, red| {
            let mut canvas = Canvas::default();
            canvas.save_transform(
                Transform::translation(Offset::new(9.25, 11.5)).then(Transform::scale(factor)),
            );
            canvas.save_clip_rrect_with_coverage(clip, coverage);
            if red {
                canvas.rect(field, Color::rgba(255, 0, 0, 255));
            }
            canvas.rect(field, Color::WHITE);
            canvas.restore();
            canvas.restore();
            capture(
                &mut renderer,
                (96, 88),
                CustomPaint::new(target, canvas.finish()),
            )
        };
        let each = frame(ClipCoverage::AntiAlias, true);
        let saved = frame(ClipCoverage::AntiAliasWithSaveLayer, true);
        let one = frame(ClipCoverage::AntiAlias, false);
        assert_eq!(pixel(&one, 96, 30, 36), [255; 4]);
        assert_eq!(pixel(&one, 96, 0, 0), [0; 4]);
        assert!(
            each.as_chunks::<4>()
                .0
                .iter()
                .any(|px| px[0] > px[1] && px[3] < 255)
        );
        assert_eq!(
            saved
                .as_chunks::<4>()
                .0
                .iter()
                .zip(one.as_chunks::<4>().0.iter())
                .position(|(a, b)| a != b),
            None,
            "rounded rectangle isolation at scale {factor}"
        );
    }
}

#[test]
fn canvas_saved_polygon_clip_matches_one_coverage_application() {
    use std::sync::Arc;

    use incular_core::Transform;
    use incular_rendering::{Canvas, ClipCoverage, FillRule, Path};
    use incular_widgets::CustomPaint;

    let Some(mut renderer) = renderer() else {
        return;
    };
    let mut path = Path::builder();
    path.add_polygon(
        &[
            Offset::new(11.25, 12.),
            Offset::new(54.5, 14.5),
            Offset::new(61., 35.25),
            Offset::new(26.5, 48.),
        ],
        true,
    );
    let path = Arc::new(path.build());
    let field = Rect::from_origin_size(Offset::ZERO, Size::new(72., 58.));
    let target = Size::new(128., 112.);
    for radians in [0., 0.48] {
        let transform = Transform::translation(Offset::new(46., 48.))
            .then(Transform::rotation(radians))
            .then(Transform::translation(Offset::new(-32., -28.)));
        let mut frame = |coverage, red| {
            let mut canvas = Canvas::default();
            canvas.save_transform(transform);
            canvas.save_clip_path_with_coverage(path.clone(), FillRule::NonZero, coverage);
            if red {
                canvas.rect(field, Color::rgba(255, 0, 0, 255));
            }
            canvas.rect(field, Color::WHITE);
            canvas.restore();
            canvas.restore();
            capture(
                &mut renderer,
                (128, 112),
                CustomPaint::new(target, canvas.finish()),
            )
        };
        let each = frame(ClipCoverage::AntiAlias, true);
        let saved = frame(ClipCoverage::AntiAliasWithSaveLayer, true);
        let one = frame(ClipCoverage::AntiAlias, false);
        assert_eq!(pixel(&one, 128, 46, 48), [255; 4]);
        assert_eq!(pixel(&one, 128, 0, 0), [0; 4]);
        assert!(
            each.as_chunks::<4>()
                .0
                .iter()
                .any(|px| px[0] > px[1] && px[3] < 255)
        );
        assert_eq!(
            saved
                .as_chunks::<4>()
                .0
                .iter()
                .zip(one.as_chunks::<4>().0.iter())
                .position(|(a, b)| a != b),
            None,
            "polygon isolation at {radians} radians"
        );
    }
}

#[test]
fn hard_affine_oval_clip_matches_flutter_under_a_fractional_rectangle() {
    use incular_core::Transform;
    use incular_rendering::{Canvas, ClipOp, FillRule, Path};
    use incular_widgets::CustomPaint;
    use std::sync::Arc;

    let Some(mut renderer) = renderer() else {
        return;
    };
    let expected = include_bytes!(
        "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/hard-oval-clip/soft-parent-oval.alpha"
    );
    let mut path = Path::builder();
    path.add_oval(Rect::from_origin_size(Offset::ZERO, Size::new(60., 60.)));
    let path = Arc::new(path.build());
    let placement =
        Transform::from_coefficients([0.5403023, 0.841471, -0.841471, 0.5403023, 40.25, 3.5]);
    let scene = |parent_left, use_path| {
        let mut canvas = Canvas::default();
        canvas.save_clip_rect(
            Rect::from_origin_size(Offset::new(parent_left, 17.5), Size::new(49.5, 37.75)),
            ClipOp::Intersect,
            true,
        );
        canvas.save_transform(placement);
        if use_path {
            canvas.save_clip_path(path.clone(), FillRule::NonZero);
        } else {
            canvas.save_clip_oval(Rect::from_origin_size(Offset::ZERO, Size::new(60., 60.)));
        }
        canvas.save_transform(placement.inverse().unwrap());
        canvas.rect(
            Rect::from_origin_size(Offset::new(-1., -1.), Size::new(98., 98.)),
            Color::rgba(0, 255, 0, 255),
        );
        for _ in 0..4 {
            canvas.restore();
        }
        CustomPaint::new(Size::new(96., 96.), canvas.finish())
    };
    for use_path in [false, true] {
        let meshes = renderer.counters().path_tessellation_cache_misses;
        let actual = capture(&mut renderer, (96, 96), scene(15.25, use_path));
        let deltas: Vec<_> = actual
            .as_chunks::<4>()
            .0
            .iter()
            .zip(expected)
            .enumerate()
            .filter_map(|(index, (px, alpha))| {
                let rgba = if *alpha == 0 {
                    [0; 4]
                } else {
                    [0, 255, 0, *alpha]
                };
                (*px != rgba).then_some((index % 96, index / 96, px[3], *alpha))
            })
            .collect();
        assert!(
            deltas.is_empty(),
            "path {use_path}: {} differences, first {:?}",
            deltas.len(),
            deltas.first()
        );
        assert_eq!(renderer.counters().path_tessellation_cache_misses, meshes);
    }
    let meshes = renderer.counters().path_tessellation_cache_misses;
    let _ = capture(&mut renderer, (96, 96), scene(15.2, true));
    assert_eq!(
        renderer.counters().path_tessellation_cache_misses,
        meshes + 1,
        "an off-grid soft rectangle must keep the safe fallback"
    );
}

#[test]
fn near_integral_rect_clip_matches_flutter_without_softening_the_edge() {
    use incular_core::Transform;
    use incular_rendering::{Canvas, ClipOp, RRect};
    use incular_widgets::CustomPaint;

    let Some(mut renderer) = renderer() else {
        return;
    };
    for rounded in [false, true] {
        for scale in [1., 2.] {
            let mut frame = |delta: f32, soft_parent: bool, width: f32| {
                let size = Size::new(16., 16.);
                let mut canvas = Canvas::default();
                if soft_parent {
                    canvas.save_clip_rect(
                        Rect::from_origin_size(Offset::new(1.25, 1.25), Size::new(13.5, 13.5)),
                        ClipOp::Intersect,
                        true,
                    );
                }
                canvas.save_transform(Transform::scale(scale));
                let rect = Rect::from_origin_size(
                    Offset::new((4. + delta) / scale, 4. / scale),
                    Size::new(width / scale, 8. / scale),
                );
                if rounded {
                    canvas.save_clip_rrect(RRect::uniform(rect, 0.));
                } else {
                    canvas.save_clip_rect(rect, ClipOp::Intersect, true);
                }
                canvas.rect(
                    Rect::from_origin_size(Offset::ZERO, Size::new(16. / scale, 16. / scale)),
                    Color::WHITE,
                );
                canvas.restore();
                canvas.restore();
                if soft_parent {
                    canvas.restore();
                }
                capture(
                    &mut renderer,
                    (16, 16),
                    CustomPaint::new(size, canvas.finish()),
                )
            };
            let center = frame(0., false, 8.);
            assert_eq!(pixel(&center, 16, 4, 8), [255; 4]);
            assert_eq!(pixel(&center, 16, 12, 8), [0; 4]);
            for delta in [-0.125, -0.0625, 0.0625] {
                let shifted = frame(delta, false, 8.);
                assert_eq!(
                    shifted
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .zip(center.as_chunks::<4>().0.iter())
                        .position(|(a, b)| a != b),
                    None,
                    "{delta} at scale {scale}, rrect {rounded}"
                );
            }
            let threshold = frame(0.125, false, 8.);
            let soft_nested = frame(0.0625, true, 8.);
            assert!((1..255).contains(&pixel(&threshold, 16, 4, 8)[3]));
            assert!((1..255).contains(&pixel(&soft_nested, 16, 4, 8)[3]));
            assert!(frame(0.015625, false, 0.0625).iter().all(|byte| *byte == 0));
        }
    }
}

#[test]
fn mounted_near_integral_clip_matches_through_retained_edge_updates() {
    use incular_widgets::{ClipRect, ClipShape, CustomClipper};

    struct EdgeClipper(f32);
    impl CustomClipper for EdgeClipper {
        fn get_clip(&self, _: Size) -> ClipShape {
            ClipShape::Rect(Rect::from_origin_size(
                Offset::new(self.0, 4.),
                Size::new(8., 8.),
            ))
        }

        fn should_reclip(&self, old: &Self) -> bool {
            self.0 != old.0
        }
    }

    let Some(mut renderer) = renderer() else {
        return;
    };
    let size = Size::new(16., 16.);
    let scene = |edge| {
        RepaintBoundary::new(
            ClipRect::new(Widget::box_(size, Color::WHITE).with_key("clip child"))
                .clip_behavior(Clip::AntiAlias)
                .custom_clipper(EdgeClipper(edge)),
        )
        .into()
    };
    let mut tree = WidgetTree::new();
    let boundary = tree.mount(scene(4.0625)).unwrap();
    let child = tree.element_with_key(&"clip child".into()).unwrap();
    let mut first = None;
    for (index, edge) in [4.0625, 4.125, 4.0625].into_iter().enumerate() {
        if index != 0 {
            tree.update(boundary, scene(edge)).unwrap();
        }
        tree.layout(Constraints::tight(size)).unwrap();
        tree.update_compositor(Instant::now()).unwrap();
        let _ = tree.paint();
        assert_eq!(tree.element_with_key(&"clip child".into()), Some(child));
        let replay = tree
            .record_repaint_boundary_for_image(boundary, 1.)
            .unwrap();
        let captured = renderer.capture_layer_image(&replay).unwrap().rgba8;
        let alpha = pixel(&captured, 16, 4, 8)[3];
        if index == 1 {
            assert!((1..255).contains(&alpha));
        } else {
            assert_eq!(alpha, 255);
            if index == 0 {
                first = Some(captured);
            } else {
                assert!(first.as_ref() == Some(&captured));
            }
        }
    }
}

#[test]
fn unrelated_backdrop_sibling_does_not_harden_soft_clips() {
    use incular_config::{StackFit, TextDirection};
    use incular_rendering::{Canvas, ClipOp, ImageFilter, Path};
    use incular_widgets::{
        BackdropFilter, ClipOval, ClipPath, ClipRect, ClipShape, CustomClipper, CustomPaint,
        Directionality, Positioned, Stack,
    };
    use std::sync::Arc;

    struct FractionalPanel;
    impl CustomClipper for FractionalPanel {
        fn get_clip(&self, _: Size) -> ClipShape {
            ClipShape::Rect(Rect::from_origin_size(
                Offset::new(2.25, 2.5),
                Size::new(8., 8.),
            ))
        }
    }

    let Some(mut renderer) = renderer() else {
        return;
    };
    let mut path = Path::builder();
    path.add_polygon(
        &[
            Offset::new(2.25, 2.5),
            Offset::new(10.25, 6.5),
            Offset::new(2.25, 10.5),
        ],
        true,
    );
    let path = Arc::new(path.build());
    let scene = |with_filter, shape| {
        let child = ColoredBox::empty(Color::WHITE);
        let clip: Widget = match shape {
            0 => ClipRect::new(child)
                .clip_behavior(Clip::AntiAlias)
                .custom_clipper(FractionalPanel)
                .into(),
            1 => ClipOval::new(child)
                .clip_behavior(Clip::AntiAlias)
                .custom_clipper(FractionalPanel)
                .into(),
            2 => ClipPath::new(path.clone(), child)
                .clip_behavior(Clip::AntiAlias)
                .into(),
            _ => {
                let size = Size::new(16., 16.);
                let mut canvas = Canvas::default();
                canvas.save_clip_rect(
                    Rect::from_origin_size(Offset::new(2.25, 2.5), Size::new(8., 8.)),
                    ClipOp::Difference,
                    true,
                );
                canvas.rect(Rect::from_origin_size(Offset::ZERO, size), Color::WHITE);
                canvas.restore();
                CustomPaint::new(size, canvas.finish()).into()
            }
        };
        let mut children: Vec<Widget> = vec![
            Positioned::new(clip)
                .left(0.)
                .top(0.)
                .width(16.)
                .height(16.)
                .into(),
            Positioned::new(ColoredBox::empty(Color::rgba(255, 0, 0, 255)))
                .left(30.)
                .top(4.)
                .width(4.)
                .height(4.)
                .into(),
        ];
        if with_filter {
            let filter =
                BackdropFilter::image_filter(ImageFilter::blur(1., 1.), SizedBox::new()).unwrap();
            children.push(
                Positioned::new(ClipRect::new(filter))
                    .left(28.)
                    .top(0.)
                    .width(16.)
                    .height(16.)
                    .into(),
            );
        }
        Directionality::new(
            TextDirection::Ltr,
            Stack::new(children).fit(StackFit::Expand),
        )
    };
    for shape in [0, 1, 2, 3] {
        let baseline = capture(&mut renderer, (48, 24), scene(false, shape));
        assert!((1..255).contains(&pixel(&baseline, 48, 2, 6)[3]));
        let filtered = capture(&mut renderer, (48, 24), scene(true, shape));
        assert_ne!(
            pixel(&filtered, 48, 29, 6),
            pixel(&baseline, 48, 29, 6),
            "the isolated right panel must actually filter the backdrop"
        );
        for y in 0..16 {
            assert_eq!(
                &filtered[(y * 48 * 4)..(y * 48 * 4 + 16 * 4)],
                &baseline[(y * 48 * 4)..(y * 48 * 4 + 16 * 4)],
                "shape {shape}, left panel row {y}"
            );
        }
    }
}

#[test]
fn src_over_backdrop_respects_the_soft_rectangle_that_contains_it() {
    use incular_config::{StackFit, TextDirection};
    use incular_rendering::{BlendMode, ColorFilter, ImageFilter};
    use incular_widgets::{
        BackdropFilter, ClipRect, ClipShape, CustomClipper, Directionality, Stack,
    };

    struct FractionalPanel;
    impl CustomClipper for FractionalPanel {
        fn get_clip(&self, _: Size) -> ClipShape {
            ClipShape::Rect(Rect::from_origin_size(
                Offset::new(2.25, 2.5),
                Size::new(8., 8.),
            ))
        }
    }

    let Some(mut renderer) = renderer() else {
        return;
    };
    let scene = |with_filter| {
        let child: Widget = if with_filter {
            let filter = ColorFilter::mode(Color::WHITE, BlendMode::Src).unwrap();
            BackdropFilter::image_filter(ImageFilter::color(filter), SizedBox::expand())
                .unwrap()
                .into()
        } else {
            ColoredBox::empty(Color::WHITE).into()
        };
        let clip: Widget = ClipRect::new(child)
            .clip_behavior(Clip::AntiAlias)
            .custom_clipper(FractionalPanel)
            .into();
        Directionality::new(
            TextDirection::Ltr,
            Stack::new([ColoredBox::empty(Color::BLACK).into(), clip]).fit(StackFit::Expand),
        )
    };
    let plain = capture(&mut renderer, (16, 16), scene(false));
    let filtered = capture(&mut renderer, (16, 16), scene(true));
    assert_eq!(pixel(&filtered, 16, 0, 0), [0, 0, 0, 255]);
    assert_eq!(pixel(&filtered, 16, 6, 6), [255; 4]);
    assert!((1..255).contains(&pixel(&plain, 16, 2, 6)[0]));
    assert_eq!(
        filtered
            .as_chunks::<4>()
            .0
            .iter()
            .zip(plain.as_chunks::<4>().0.iter())
            .position(|(a, b)| a != b),
        None,
        "the filtered source must use the fractional clip"
    );
}

#[test]
fn retained_source_and_clear_blends_keep_fractional_clip_coverage() {
    use incular_config::{StackFit, TextDirection};
    use incular_rendering::BlendMode;
    use incular_widgets::{
        ClipRect, ClipShape, CustomClipper, Directionality, Stack, internal::Blend,
    };

    struct FractionalPanel;
    impl CustomClipper for FractionalPanel {
        fn get_clip(&self, _: Size) -> ClipShape {
            ClipShape::Rect(Rect::from_origin_size(
                Offset::new(2.25, 2.5),
                Size::new(8., 8.),
            ))
        }
    }

    let Some(mut renderer) = renderer() else {
        return;
    };
    let expected = include_bytes!(
        "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/rect-clip-blend/contained.rgba"
    );
    for (index, mode) in [BlendMode::Src, BlendMode::Clear].into_iter().enumerate() {
        let panel: Widget = ClipRect::new(Blend::new(mode, ColoredBox::empty(Color::WHITE)))
            .clip_behavior(Clip::AntiAlias)
            .custom_clipper(FractionalPanel)
            .into();
        let scene = Directionality::new(
            TextDirection::Ltr,
            Stack::new([ColoredBox::empty(Color::BLACK).into(), panel]).fit(StackFit::Expand),
        );
        let frame = capture(&mut renderer, (16, 16), scene);
        let pinned = &expected[index * 1024..(index + 1) * 1024];
        let differing = frame
            .as_chunks::<4>()
            .0
            .iter()
            .zip(pinned.as_chunks::<4>().0.iter())
            .enumerate()
            .find(|(_, (actual, reference))| actual != reference);
        assert_eq!(
            differing, None,
            "blend {mode:?} differs from pinned Flutter"
        );
    }
}
