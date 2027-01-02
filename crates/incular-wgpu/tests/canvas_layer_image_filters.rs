//! Pixel checks at the actual GPU restore boundary, against the existing
//! retained ImageFiltered stages rather than a second filter implementation.
#![cfg(not(target_arch = "wasm32"))]

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{
    BlendMode, BlurProfile, Canvas, CanvasLayerPaint, ColorFilter, DisplayList, FilterQuality,
    GaussianBlur, ImageFilter, LayerId, LayerTree, Morphology, MorphologyOp, TileMode,
};
use incular_wgpu::{CapturedFrame, WgpuRenderer};

const SIDE: f32 = 48.;
const RED: Color = Color::rgba(220, 30, 14, 255);
const GREEN: Color = Color::rgba(17, 190, 62, 255);
const BLUE: Color = Color::rgba(0, 0, 255, 255);

fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_origin_size(Offset::new(x, y), Size::new(w, h))
}
fn renderer() -> Option<WgpuRenderer> {
    match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => Some(renderer),
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for layer-filter readback: {error}");
            None
        }
        Err(error) => panic!("Required renderer unavailable: {error}"),
    }
}
fn capture_tree(renderer: &mut WgpuRenderer, tree: &mut LayerTree) -> CapturedFrame {
    let root = tree.root().unwrap();
    let scene = tree
        .record_offset_layer_for_image(root, rect(0., 0., SIDE, SIDE), 1.)
        .unwrap();
    renderer.capture_layer_image(&scene).unwrap()
}
fn capture(renderer: &mut WgpuRenderer, list: DisplayList) -> CapturedFrame {
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let p = tree.create_picture(list, rect(0., 0., SIDE, SIDE));
    tree.set_children(root, [p]);
    tree.set_root(root);
    capture_tree(renderer, &mut tree)
}
fn pixel(frame: &CapturedFrame, x: u32, y: u32) -> [u8; 4] {
    let at = ((y * frame.width + x) * 4) as usize;
    frame.rgba8[at..at + 4].try_into().unwrap()
}
fn equal(actual: &CapturedFrame, expected: &CapturedFrame, name: &str) {
    assert_eq!(
        (actual.width, actual.height),
        (expected.width, expected.height)
    );
    assert_eq!(
        actual
            .rgba8
            .chunks_exact(4)
            .zip(expected.rgba8.chunks_exact(4))
            .enumerate()
            .find(|(_, (a, b))| a != b),
        None,
        "{name} first different pixel"
    );
}
fn paint_source(canvas: &mut Canvas) {
    canvas.rect(rect(6., 7., 10., 10.), RED);
    canvas.rect(rect(12., 11., 8., 8.), GREEN);
}
fn source_bounds() -> Rect {
    rect(6., 7., 14., 12.)
}

fn retained_reference(
    renderer: &mut WgpuRenderer,
    placement: Transform,
    stage: impl FnOnce(&mut LayerTree, LayerId) -> LayerId,
) -> CapturedFrame {
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let transform = tree.create_transform(placement);
    let mut source = Canvas::default();
    paint_source(&mut source);
    let picture = tree.create_picture(source.finish(), source_bounds());
    let effect = stage(&mut tree, picture);
    tree.set_children(transform, [effect]);
    tree.set_children(root, [transform]);
    tree.set_root(root);
    capture_tree(renderer, &mut tree)
}
fn filtered(
    renderer: &mut WgpuRenderer,
    placement: Transform,
    filter: ImageFilter,
) -> CapturedFrame {
    let mut canvas = Canvas::default();
    canvas.save();
    canvas.transform_affine(placement);
    canvas.save_layer_filtered(None, CanvasLayerPaint::default(), filter);
    paint_source(&mut canvas);
    canvas.restore();
    canvas.restore();
    capture(renderer, canvas.finish())
}

#[test]
fn all_existing_image_filter_stages_restore_a_composited_group() {
    let Some(mut gpu) = renderer() else {
        return;
    };
    for transform in [
        Transform::IDENTITY,
        Transform::translation(Offset::new(9., 3.)),
        Transform::translation(Offset::new(8., 6.)).then(Transform::scale(1.5)),
        Transform::translation(Offset::new(16., 1.)).then(Transform::rotation(0.25)),
        Transform::from_coefficients([1.25, 0.2, -0.15, 1.4, 7., 4.]),
        Transform::from_coefficients([-1., 0., 0., 1., 32., 2.]),
    ] {
        let blur = GaussianBlur::new(1.5, 2.);
        let actual = filtered(&mut gpu, transform, ImageFilter::Blur(blur));
        let expected = retained_reference(&mut gpu, transform, |tree, child| {
            let layer = tree.create_blur_with_profile(blur, BlurProfile::CoverageMask);
            tree.update_blur_tile_mode(layer, TileMode::Decal);
            tree.set_children(layer, [child]);
            layer
        });
        equal(&actual, &expected, &format!("blur {transform:?}"));
        for op in [MorphologyOp::Dilate, MorphologyOp::Erode] {
            let filter = match op {
                MorphologyOp::Dilate => ImageFilter::dilate(2., 1.),
                MorphologyOp::Erode => ImageFilter::erode(2., 1.),
            };
            let actual = filtered(&mut gpu, transform, filter);
            let expected = retained_reference(&mut gpu, transform, |tree, child| {
                let layer = tree.create_morphology(Morphology::new(op, 2., 1.));
                tree.set_children(layer, [child]);
                layer
            });
            equal(
                &actual,
                &expected,
                &format!("morphology {op:?} {transform:?}"),
            );
        }
        let matrix = Transform::translation(Offset::new(4., 2.)).then(Transform::scale(0.75));
        for quality in [
            FilterQuality::None,
            FilterQuality::Low,
            FilterQuality::Medium,
            FilterQuality::High,
        ] {
            let actual = filtered(
                &mut gpu,
                transform,
                ImageFilter::matrix_with_quality(matrix, quality),
            );
            let expected = retained_reference(&mut gpu, transform, |tree, child| {
                let layer = tree.create_transform(matrix);
                tree.update_transform_sampling(layer, Some(quality.matrix_sampling()));
                tree.set_children(layer, [child]);
                layer
            });
            equal(
                &actual,
                &expected,
                &format!("matrix {quality:?} {transform:?}"),
            );
        }
        let color = ColorFilter::invert(1.);
        let actual = filtered(
            &mut gpu,
            transform,
            ImageFilter::compose(ImageFilter::color(color), ImageFilter::Blur(blur)),
        );
        let expected = retained_reference(&mut gpu, transform, |tree, child| {
            let inner = tree.create_blur_with_profile(blur, BlurProfile::CoverageMask);
            tree.update_blur_tile_mode(inner, TileMode::Decal);
            tree.set_children(inner, [child]);
            let outer = tree.create_color_filter(color);
            tree.set_children(outer, [inner]);
            outer
        });
        equal(
            &actual,
            &expected,
            &format!("compose inner then outer {transform:?}"),
        );
    }
}

#[test]
fn image_filter_then_alpha_then_color_then_blend_with_prior_clip() {
    let Some(mut gpu) = renderer() else {
        return;
    };
    let mut canvas = Canvas::default();
    canvas.rect(rect(0., 0., SIDE, SIDE), BLUE);
    canvas.save_clip(rect(4., 4., 24., 24.));
    let paint = CanvasLayerPaint {
        opacity: 0.5,
        color_filter: Some(ColorFilter::blend(
            Color::rgba(255, 0, 0, 255),
            BlendMode::SrcIn,
        )),
        ..Default::default()
    };
    canvas.save_layer_filtered(
        Some(rect(6., 7., 14., 12.)),
        paint,
        ImageFilter::color(ColorFilter::blend(GREEN, BlendMode::Src)),
    );
    paint_source(&mut canvas);
    canvas.restore();
    canvas.restore();
    let result = capture(&mut gpu, canvas.finish());
    assert_eq!(pixel(&result, 0, 0), [0, 0, 255, 255]);
    assert_eq!(pixel(&result, 35, 20), [0, 0, 255, 255]);
    for p in [(5, 5), (8, 8), (13, 13), (24, 24)] {
        assert_eq!(pixel(&result, p.0, p.1), [128, 0, 127, 255], "{p:?}");
    }
}

#[test]
fn empty_filtered_layer_can_replace_prior_clip_without_leaking_placeholder() {
    let Some(mut gpu) = renderer() else {
        return;
    };
    for mode in [BlendMode::Src, BlendMode::Clear, BlendMode::SrcOver] {
        let mut canvas = Canvas::default();
        canvas.rect(rect(0., 0., SIDE, SIDE), BLUE);
        canvas.save_clip(rect(4., 4., 10., 10.));
        canvas.save_layer_filtered(
            Some(rect(7., 7., 2., 2.)),
            CanvasLayerPaint {
                blend_mode: mode,
                ..Default::default()
            },
            ImageFilter::blur(2., 2.),
        );
        canvas.restore();
        canvas.restore();
        let result = capture(&mut gpu, canvas.finish());
        assert_eq!(pixel(&result, 0, 0), [0, 0, 255, 255]);
        assert_eq!(
            pixel(&result, 5, 5),
            if mode == BlendMode::SrcOver {
                [0, 0, 255, 255]
            } else {
                [0, 0, 0, 0]
            },
            "{mode:?}"
        );
        assert_eq!(pixel(&result, 20, 20), [0, 0, 255, 255]);
    }
}

#[test]
fn blur_reaches_inside_clip_from_source_outside_without_drawing_beyond_it() {
    let Some(mut gpu) = renderer() else {
        return;
    };
    let mut canvas = Canvas::default();
    canvas.save_clip(rect(10., 2., 12., 26.));
    canvas.save_layer_filtered(None, CanvasLayerPaint::default(), ImageFilter::blur(3., 3.));
    canvas.rect(rect(2., 9., 6., 10.), Color::rgba(255, 0, 0, 255));
    canvas.restore();
    canvas.restore();
    let result = capture(&mut gpu, canvas.finish());
    assert_eq!(pixel(&result, 9, 12), [0, 0, 0, 0]);
    assert!(
        pixel(&result, 10, 12)[3] > 0,
        "outside source must contribute through blur"
    );
    assert_eq!(pixel(&result, 22, 12), [0, 0, 0, 0]);
}

#[test]
fn empty_color_image_filter_still_receives_transparent_source() {
    let Some(mut gpu) = renderer() else {
        return;
    };
    let mut canvas = Canvas::default();
    canvas.save_clip(rect(4., 4., 12., 12.));
    canvas.save_layer_filtered(
        None,
        CanvasLayerPaint::default(),
        ImageFilter::color(ColorFilter::blend(RED, BlendMode::Src)),
    );
    canvas.restore();
    canvas.restore();
    let result = capture(&mut gpu, canvas.finish());
    assert_eq!(pixel(&result, 0, 0), [0, 0, 0, 0]);
    assert_eq!(
        pixel(&result, 5, 5),
        [RED.red, RED.green, RED.blue, RED.alpha]
    );
}

#[test]
fn sampled_blur_modes_and_bounded_blur_match_retained_stages() {
    let Some(mut gpu) = renderer() else {
        return;
    };
    let blur = GaussianBlur::new(1.25, 1.5);
    for sample in [None, Some(source_bounds())] {
        for tile in [
            TileMode::Clamp,
            TileMode::Repeated,
            TileMode::Mirror,
            TileMode::Decal,
        ] {
            if sample.is_some() && tile != TileMode::Decal {
                continue;
            }
            let filter = match sample {
                Some(bounds) => ImageFilter::bounded_blur(blur.sigma_x, blur.sigma_y, bounds),
                None => ImageFilter::blur_with_tile_mode(blur.sigma_x, blur.sigma_y, tile),
            };
            let actual = filtered(&mut gpu, Transform::IDENTITY, filter);
            let reference = retained_reference(&mut gpu, Transform::IDENTITY, |tree, child| {
                let profile = if tile == TileMode::Decal && sample.is_none() {
                    BlurProfile::CoverageMask
                } else {
                    BlurProfile::Gaussian
                };
                let layer = tree.create_blur_with_profile(blur, profile);
                tree.update_blur_tile_mode(layer, tile);
                tree.update_blur_sample_bounds(layer, sample);
                tree.set_children(layer, [child]);
                layer
            });
            equal(
                &actual,
                &reference,
                &format!("sampled blur {tile:?} {sample:?}"),
            );
        }
    }
}

#[test]
fn nested_filters_and_fractional_dpr_preserve_group_opacity() {
    let Some(mut gpu) = renderer() else {
        return;
    };
    let area = rect(0., 0., SIDE, SIDE);
    let scale = 1.25;
    let capture_scaled = |gpu: &mut WgpuRenderer, list: DisplayList| {
        let mut tree = LayerTree::new();
        let root = tree.create_transform(Transform::IDENTITY);
        let content = tree.create_picture(list, area);
        tree.set_children(root, [content]);
        tree.set_root(root);
        gpu.capture_layer_image(
            &tree
                .record_offset_layer_for_image(root, area, scale)
                .unwrap(),
        )
        .unwrap()
    };
    let rgba = [
        CanvasLayerPaint {
            opacity: 0.5,
            ..Default::default()
        },
        CanvasLayerPaint::default(),
    ];
    let mut nested = Canvas::default();
    nested.save_layer_filtered(
        Some(source_bounds()),
        rgba[0],
        ImageFilter::matrix_with_quality(Transform::IDENTITY, FilterQuality::None),
    );
    nested.save_layer_filtered(Some(source_bounds()), rgba[1], ImageFilter::blur(0., 0.));
    paint_source(&mut nested);
    nested.restore();
    nested.restore();
    let mut reference = Canvas::default();
    reference.save_layer(Some(source_bounds()), rgba[0]);
    reference.save_layer(Some(source_bounds()), rgba[1]);
    paint_source(&mut reference);
    reference.restore();
    reference.restore();
    let actual = capture_scaled(&mut gpu, nested.finish());
    let expected = capture_scaled(&mut gpu, reference.finish());
    equal(
        &actual,
        &expected,
        "nested identity filters at fractional DPI",
    );
    assert_eq!(pixel(&actual, 17, 16)[3], 128);
    assert_eq!(pixel(&actual, 0, 0), [0, 0, 0, 0]);
}

#[test]
fn transformed_dilation_keeps_the_device_pixel_fringe_at_fractional_dpi() {
    let Some(mut gpu) = renderer() else {
        return;
    };
    let area = rect(0., 0., SIDE, SIDE);
    let transform = Transform::translation(Offset::new(8., 6.)).then(Transform::scale(1.5));
    for scale in [1.25, 2.] {
        let capture_scaled = |gpu: &mut WgpuRenderer, tree: &mut LayerTree| {
            gpu.capture_layer_image(
                &tree
                    .record_offset_layer_for_image(tree.root().unwrap(), area, scale)
                    .unwrap(),
            )
            .unwrap()
        };
        let mut actual = Canvas::default();
        actual.save();
        actual.transform_affine(transform);
        actual.save_layer_filtered(
            None,
            CanvasLayerPaint::default(),
            ImageFilter::dilate(2., 1.),
        );
        paint_source(&mut actual);
        actual.restore();
        actual.restore();
        let mut actual_tree = LayerTree::new();
        let root = actual_tree.create_transform(Transform::IDENTITY);
        let picture = actual_tree.create_picture(actual.finish(), area);
        actual_tree.set_children(root, [picture]);
        actual_tree.set_root(root);
        let mut expected_tree = LayerTree::new();
        let root = expected_tree.create_transform(Transform::IDENTITY);
        let placement = expected_tree.create_transform(transform);
        let mut source = Canvas::default();
        paint_source(&mut source);
        let child = expected_tree.create_picture(source.finish(), source_bounds());
        let filter = expected_tree.create_morphology(Morphology::new(MorphologyOp::Dilate, 2., 1.));
        expected_tree.set_children(filter, [child]);
        expected_tree.set_children(placement, [filter]);
        expected_tree.set_children(root, [placement]);
        expected_tree.set_root(root);
        let got = capture_scaled(&mut gpu, &mut actual_tree);
        let want = capture_scaled(&mut gpu, &mut expected_tree);
        equal(&got, &want, &format!("dilation at {scale} DPI"));
    }
}

#[test]
fn hairline_filter_source_preserves_device_width_under_minification() {
    let Some(mut gpu) = renderer() else {
        return;
    };
    let paint = incular_rendering::Paint::new()
        .color(Color::WHITE)
        .stroke_width(0.);
    for transform in [
        Transform::translation(Offset::new(6., 6.)).then(Transform::scale(0.25)),
        Transform::from_coefficients([0.25, 0.05, 0.1, 0.3, 6., 6.]),
    ] {
        let make = |filtered: bool| {
            let mut canvas = Canvas::default();
            canvas.save();
            canvas.transform_affine(transform);
            if filtered {
                canvas.save_layer_filtered(
                    None,
                    CanvasLayerPaint::default(),
                    ImageFilter::blur(0., 0.),
                );
            } else {
                canvas.save_layer(None, CanvasLayerPaint::default());
            }
            canvas.draw_line(Offset::new(2., 3.), Offset::new(65., 3.), &paint);
            canvas.restore();
            canvas.restore();
            canvas.finish()
        };
        let actual = capture(&mut gpu, make(true));
        let reference = capture(&mut gpu, make(false));
        equal(&actual, &reference, &format!("hairline {transform:?}"));
        assert!(reference.rgba8.chunks_exact(4).any(|p| p[3] != 0));
    }
}

#[test]
fn destructive_restore_keeps_source_support_outside_the_prior_clip() {
    let Some(mut gpu) = renderer() else {
        return;
    };
    let make = |blend_mode| {
        let mut canvas = Canvas::default();
        canvas.save_clip(rect(10., 2., 12., 26.));
        canvas.save_layer_filtered(
            None,
            CanvasLayerPaint {
                blend_mode,
                ..Default::default()
            },
            ImageFilter::blur(3., 3.),
        );
        canvas.rect(rect(2., 9., 6., 10.), Color::rgba(255, 0, 0, 255));
        canvas.restore();
        canvas.restore();
        canvas.finish()
    };
    let over = capture(&mut gpu, make(BlendMode::SrcOver));
    let src = capture(&mut gpu, make(BlendMode::Src));
    assert!(pixel(&over, 10, 12)[3] > 0);
    equal(
        &src,
        &over,
        "Src over a transparent destination has same filtered coverage",
    );
}

#[test]
fn high_level_rectangles_do_not_gain_a_border_or_change_fractional_samples() {
    let Some(mut gpu) = renderer() else {
        return;
    };
    let area = rect(0., 0., SIDE, SIDE);
    let draw = |canvas: &mut Canvas| {
        canvas.draw_rect(
            rect(6., 7., 10., 10.),
            &incular_rendering::Paint::new().color(RED),
        );
        canvas.draw_rect(
            rect(12., 11., 8., 8.),
            &incular_rendering::Paint::new().color(GREEN),
        );
    };
    for transform in [
        Transform::IDENTITY,
        Transform::translation(Offset::new(8., 6.)).then(Transform::scale(1.5)),
        Transform::translation(Offset::new(16., 1.)).then(Transform::rotation(0.25)),
    ] {
        let capture_scaled = |gpu: &mut WgpuRenderer, tree: &mut LayerTree| {
            gpu.capture_layer_image(
                &tree
                    .record_offset_layer_for_image(tree.root().unwrap(), area, 1.25)
                    .unwrap(),
            )
            .unwrap()
        };
        let mut canvas = Canvas::default();
        canvas.save();
        canvas.transform_affine(transform);
        canvas.save_layer_filtered(
            None,
            CanvasLayerPaint::default(),
            ImageFilter::dilate(2., 1.),
        );
        draw(&mut canvas);
        canvas.restore();
        canvas.restore();
        let mut actual = LayerTree::new();
        let root = actual.create_transform(Transform::IDENTITY);
        let picture = actual.create_picture(canvas.finish(), area);
        actual.set_children(root, [picture]);
        actual.set_root(root);
        let mut expected = LayerTree::new();
        let root = expected.create_transform(Transform::IDENTITY);
        let placement = expected.create_transform(transform);
        let mut source = Canvas::default();
        draw(&mut source);
        let picture = expected.create_picture(source.finish(), source_bounds());
        let layer = expected.create_morphology(Morphology::new(MorphologyOp::Dilate, 2., 1.));
        expected.set_children(layer, [picture]);
        expected.set_children(placement, [layer]);
        expected.set_children(root, [placement]);
        expected.set_root(root);
        equal(
            &capture_scaled(&mut gpu, &mut actual),
            &capture_scaled(&mut gpu, &mut expected),
            &format!("drawRect {transform:?}"),
        );
    }
}

#[test]
fn default_filtered_restore_uses_no_extra_group_snapshot() {
    let Some(mut gpu) = renderer() else {
        return;
    };
    let blur = GaussianBlur::new(1.5, 2.);
    let before = gpu.counters();
    let actual = filtered(&mut gpu, Transform::IDENTITY, ImageFilter::Blur(blur));
    let after = gpu.counters();
    let reference = retained_reference(&mut gpu, Transform::IDENTITY, |tree, child| {
        let layer = tree.create_blur_with_profile(blur, BlurProfile::CoverageMask);
        tree.update_blur_tile_mode(layer, TileMode::Decal);
        tree.set_children(layer, [child]);
        layer
    });
    let final_counters = gpu.counters();
    equal(&actual, &reference, "direct default filter restore");
    assert_eq!(
        after.offscreen_group_rerenders - before.offscreen_group_rerenders,
        final_counters.offscreen_group_rerenders - after.offscreen_group_rerenders
    );
    assert_eq!(
        after.effect_source_rerenders - before.effect_source_rerenders,
        final_counters.effect_source_rerenders - after.effect_source_rerenders
    );
    eprintln!(
        "Canvas and retained filter each rendered {} source group(s), {} additional opacity group(s)",
        after.effect_source_rerenders - before.effect_source_rerenders,
        after.offscreen_group_rerenders - before.offscreen_group_rerenders
    );
}
