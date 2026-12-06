#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{BlendMode, Canvas, FillRule, LayerTree, Paint, Path, RRect};
use incular_wgpu::{CapturedFrame, WgpuRenderer};
use std::sync::Arc;

#[test]
fn canvas_layer_rounding_is_stable_when_unrelated_draws_overlap_elsewhere_in_the_group() {
    use incular_rendering::ClipOp;
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No WGPU renderer for Canvas layer rounding readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let rect = |x, y, w, h| Rect::from_origin_size(Offset::new(x, y), Size::new(w, h));
    let bounds = rect(0., 0., 8., 8.);
    for (backdrop, expected) in [
        (Color::WHITE, [255, 127, 127, 255]),
        (Color::rgba(0, 0, 255, 255), [128, 0, 127, 255]),
        (Color::rgba(128, 128, 128, 255), [192, 64, 64, 255]),
        (Color::rgba(0, 0, 0, 0), [128, 0, 0, 128]),
    ] {
        for second in 0..3 {
            for (clip, translated) in [(false, false), (true, false), (false, true), (true, true)] {
                let mut canvas = Canvas::default();
                canvas.draw_color(backdrop, BlendMode::Src);
                canvas.save_opacity_layer(None, 128. / 255.);
                if clip {
                    canvas.clip_rect(rect(1., 1., 7., 6.), ClipOp::Intersect, false);
                }
                if translated {
                    canvas.translate(2., 2.);
                }
                canvas.draw_rect(
                    rect(0., 0., 4., 4.),
                    &Paint::new().color(Color::rgba(255, 0, 0, 255)),
                );
                if second != 0 {
                    let x = if second == 1 { 4. } else { 2. };
                    canvas.draw_rect(
                        rect(x, 2., 1., 1.),
                        &Paint::new().color(Color::rgba(0, 255, 0, 255)),
                    );
                }
                canvas.restore();
                let mut tree = LayerTree::new();
                let root = tree.create_transform(Transform::IDENTITY);
                let layer = tree.create_picture(canvas.finish(), bounds);
                tree.set_children(root, vec![layer]);
                tree.set_root(root);
                let scene = tree
                    .record_offset_layer_for_image(root, bounds, 1.)
                    .unwrap();
                let frame = renderer.capture_layer_image(&scene).unwrap();
                assert_eq!(
                    premultiplied(&frame, 3, 3),
                    expected,
                    "{backdrop:?}, second={second}, clip={clip}, translated={translated}"
                );
            }
        }
    }
}

#[test]
fn restoring_a_canvas_save_layer_retires_its_transform_and_clip_before_compositing() {
    use incular_rendering::ClipOp;
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No WGPU renderer for Canvas saved-layer readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let rect = |x, y, w, h| Rect::from_origin_size(Offset::new(x, y), Size::new(w, h));
    let mut canvas = Canvas::default();
    canvas.draw_color(Color::WHITE, BlendMode::Src);
    canvas.save();
    canvas.translate(2., 1.);
    canvas.save_opacity_layer(None, 128. / 255.);
    canvas.clip_rect(rect(0., 0., 4., 2.), ClipOp::Intersect, false);
    canvas.translate(1., 1.);
    canvas.draw_rect(
        rect(-2., -2., 8., 4.),
        &Paint::new().color(Color::rgba(255, 0, 0, 255)),
    );
    canvas.draw_rect(
        rect(0., 0., 1., 1.),
        &Paint::new().color(Color::rgba(0, 255, 0, 255)),
    );
    assert_eq!(canvas.save_count(), 3);
    canvas.restore_to_count(2);
    canvas.draw_rect(
        rect(0., 0., 1., 1.),
        &Paint::new().color(Color::rgba(0, 0, 255, 255)),
    );
    canvas.draw_rect(rect(5., 0., 1., 1.), &Paint::new().color(Color::BLACK));
    canvas.restore_to_count(1);
    assert_eq!(canvas.save_count(), 1);

    let bounds = rect(0., 0., 16., 12.);
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let layer = tree.create_picture(canvas.try_finish().unwrap(), bounds);
    tree.set_children(root, vec![layer]);
    tree.set_root(root);
    let scene = tree
        .record_offset_layer_for_image(root, bounds, 1.)
        .unwrap();
    let frame = renderer.capture_layer_image(&scene).unwrap();
    for y in 0..12 {
        for x in 0..16 {
            let expected = match (x, y) {
                (2, 1) => [0, 0, 255, 255],
                (7, 1) => [0, 0, 0, 255],
                (3, 2) => [127, 255, 127, 255],
                (2..=5, 1..=2) => [255, 127, 127, 255],
                _ => [255, 255, 255, 255],
            };
            assert_eq!(premultiplied(&frame, x, y), expected, "({x},{y})");
        }
    }
}

#[test]
fn canvas_save_restores_all_unsaved_transforms_and_clips_in_that_frame() {
    use incular_rendering::{ClipOp, UnbalancedCanvas};
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No WGPU renderer for Canvas saved-state readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let rect = |x, y, w, h| Rect::from_origin_size(Offset::new(x, y), Size::new(w, h));
    let mut canvas = Canvas::default();
    assert_eq!(canvas.save_count(), 1);
    canvas.translate(2., 1.);
    assert_eq!(canvas.save_count(), 1);
    canvas.save();
    canvas.translate(2., 1.);
    canvas.clip_rect(rect(0., 0., 8., 6.), ClipOp::Intersect, false);
    assert_eq!(canvas.save_count(), 2);
    canvas.save();
    canvas.translate(2., 1.);
    canvas.clip_rect(rect(-1., -1., 2., 2.), ClipOp::Difference, false);
    canvas.draw_rect(
        rect(0., 0., 4., 3.),
        &Paint::new().color(Color::rgba(204, 34, 0, 255)),
    );
    assert_eq!(canvas.save_count(), 3);
    canvas.restore();
    assert_eq!(canvas.save_count(), 2);
    canvas.restore_to_count(80);
    assert_eq!(canvas.save_count(), 2);
    canvas.draw_rect(
        rect(0., 0., 2., 2.),
        &Paint::new().color(Color::rgba(34, 153, 68, 255)),
    );
    canvas.restore_to_count(0);
    assert_eq!(canvas.save_count(), 1);
    assert_eq!(
        canvas.try_restore(),
        Err(UnbalancedCanvas::RestoreWithoutSave)
    );
    canvas.draw_rect(
        rect(0., 0., 1., 1.),
        &Paint::new().color(Color::rgba(255, 204, 0, 255)),
    );

    let bounds = rect(0., 0., 16., 12.);
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let layer = tree.create_picture(canvas.try_finish().unwrap(), bounds);
    tree.set_children(root, vec![layer]);
    tree.set_root(root);
    let scene = tree
        .record_offset_layer_for_image(root, bounds, 1.)
        .unwrap();
    let frame = renderer.capture_layer_image(&scene).unwrap();
    for y in 0..12 {
        for x in 0..16 {
            let expected = match (x, y) {
                (2, 1) => [255, 204, 0, 255],
                (4..=5, 2..=3) => [34, 153, 68, 255],
                (6..=9, 3..=5) if (x, y) != (6, 3) => [204, 34, 0, 255],
                _ => [0, 0, 0, 0],
            };
            assert_eq!(premultiplied(&frame, x, y), expected, "({x},{y})");
        }
    }
}

#[test]
fn canvas_color_fills_the_destination_clip_without_following_the_draw_transform() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No WGPU renderer for Canvas color readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let rect = |x, y, w, h| Rect::from_origin_size(Offset::new(x, y), Size::new(w, h));
    let blue = Color::rgba(0, 51, 102, 255);
    let red = Color::rgba(204, 34, 0, 255);
    let green = Color::rgba(34, 153, 68, 255);

    for sample in 0..4 {
        let mut canvas = Canvas::default();
        canvas.draw_color(blue, BlendMode::Src);
        match sample {
            0 => {}
            1 => {
                canvas.save_transform(Transform::translation(Offset::new(3., 2.)));
                canvas.save_clip(rect(1., 1., 8., 6.));
                canvas.save_transform(Transform::translation(Offset::new(999., 999.)));
                canvas.draw_color(red, BlendMode::Src);
                canvas.restore();
                canvas.restore();
                canvas.restore();
                canvas.draw_rect(rect(14., 10., 2., 2.), &Paint::new().brush(green));
            }
            2 => {
                canvas.save_clip(rect(1., 1., 4., 3.));
                canvas.draw_color(Color::rgba(255, 0, 0, 0), BlendMode::Src);
                canvas.restore();
                canvas.save_clip(rect(8., 6., 4., 3.));
                canvas.draw_color(red, BlendMode::Clear);
                canvas.restore();
            }
            _ => {
                canvas.save_clip_rect(
                    rect(4.5, 0., 7.5, 12.),
                    incular_rendering::ClipOp::Intersect,
                    true,
                );
                canvas.draw_color(red, BlendMode::Clear);
                canvas.restore();
            }
        }
        let mut tree = LayerTree::new();
        let root = tree.create_transform(Transform::IDENTITY);
        let picture = tree.create_picture(canvas.finish(), rect(4., 3., 8., 6.));
        tree.set_children(root, vec![picture]);
        tree.set_root(root);
        let scene = tree
            .record_offset_layer_for_image(root, rect(0., 0., 16., 12.), 1.)
            .unwrap();
        let frame = renderer.capture_layer_image(&scene).unwrap();
        assert_eq!((frame.width, frame.height), (16, 12));
        for y in 0..12 {
            for x in 0..16 {
                let want = match sample {
                    1 if x >= 14 && y >= 10 => [34, 153, 68, 255],
                    1 if (4..12).contains(&x) && (3..9).contains(&y) => [204, 34, 0, 255],
                    2 if ((1..5).contains(&x) && (1..4).contains(&y))
                        || ((8..12).contains(&x) && (6..9).contains(&y)) =>
                    {
                        [0, 0, 0, 0]
                    }
                    3 if x == 4 => [0, 25, 51, 127],
                    3 if (5..12).contains(&x) => [0, 0, 0, 0],
                    _ => [0, 51, 102, 255],
                };
                assert_eq!(
                    premultiplied(&frame, x, y),
                    want,
                    "sample {sample} at ({x},{y})"
                );
            }
        }
    }
}

#[test]
fn reused_canvas_picture_draws_into_the_callers_destination_without_isolation() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No WGPU renderer for Canvas picture readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let rect = |x, y, w, h| Rect::from_origin_size(Offset::new(x, y), Size::new(w, h));
    let mut inner = Canvas::default();
    inner.save_clip(rect(1., 1., 4., 4.));
    inner.draw_color(Color::WHITE, BlendMode::Clear);
    inner.restore();
    inner.draw_rect(
        rect(0., 0., 2., 2.),
        &Paint::new().color(Color::rgba(204, 34, 0, 255)),
    );
    let picture = inner.try_finish().unwrap();

    let mut outer = Canvas::default();
    outer.draw_color(Color::rgba(0, 51, 102, 255), BlendMode::Src);
    outer.save_clip(rect(3., 2., 12., 9.));
    for (dx, dy) in [(4., 2.), (10., 6.)] {
        outer.save_transform(Transform::translation(Offset::new(dx, dy)));
        let depth = outer.save_depth();
        outer.draw_picture(&picture);
        assert_eq!(outer.save_depth(), depth);
        outer.restore();
    }
    outer.restore();
    outer.draw_rect(
        rect(1., 1., 1., 1.),
        &Paint::new().color(Color::rgba(34, 153, 68, 255)),
    );
    drop(picture);
    let bounds = rect(0., 0., 16., 12.);
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let layer = tree.create_picture(outer.try_finish().unwrap(), bounds);
    tree.set_children(root, vec![layer]);
    tree.set_root(root);
    let scene = tree
        .record_offset_layer_for_image(root, bounds, 1.)
        .unwrap();
    let frame = renderer.capture_layer_image(&scene).unwrap();
    for y in 0..12i32 {
        for x in 0..16i32 {
            let mut expected = [0, 51, 102, 255];
            if (3..15).contains(&x) && (2..11).contains(&y) {
                for (dx, dy) in [(4, 2), (10, 6)] {
                    let (local_x, local_y) = (x - dx, y - dy);
                    if (1..5).contains(&local_x) && (1..5).contains(&local_y) {
                        expected = [0, 0, 0, 0];
                    }
                    if (0..2).contains(&local_x) && (0..2).contains(&local_y) {
                        expected = [204, 34, 0, 255];
                    }
                }
            }
            if (x, y) == (1, 1) {
                expected = [34, 153, 68, 255];
            }
            assert_eq!(
                premultiplied(&frame, x as u32, y as u32),
                expected,
                "({x},{y})"
            );
        }
    }
}

#[test]
fn canvas_paint_fills_the_clip_but_transforms_the_shader_coordinates() {
    use incular_rendering::{ColorFilter, GradientStops, LinearGradient};
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No WGPU renderer for Canvas paint readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let rect = |x, y, w, h| Rect::from_origin_size(Offset::new(x, y), Size::new(w, h));
    let brush = LinearGradient::new(
        Offset::ZERO,
        Offset::new(8., 0.),
        GradientStops::even(&[Color::BLACK, Color::WHITE]),
    );
    for sample in 0..4 {
        let quarter_turn = sample == 1;
        let filtered = sample == 2;
        let collapsed = sample == 3;
        let mut canvas = Canvas::default();
        canvas.draw_color(Color::rgba(0, 32, 64, 255), BlendMode::Src);
        canvas.save_clip(rect(2., 1., 12., 10.));
        let translation = Transform::translation(Offset::new(4., 0.));
        let transform = if collapsed {
            Transform::scale_non_uniform(0., 1.)
        } else if quarter_turn {
            translation.then(Transform::rotation(std::f32::consts::FRAC_PI_2))
        } else {
            translation
        };
        canvas.save_transform(transform);
        let mut paint = Paint::new().stroke().stroke_width(5.).brush(brush.clone());
        if filtered {
            paint = paint
                .color_filter(ColorFilter::mode(
                    Color::rgba(34, 153, 68, 255),
                    BlendMode::SrcIn,
                ))
                .blend_mode(BlendMode::Src);
        }
        canvas.draw_paint(&paint);
        canvas.restore();
        canvas.restore();

        let mut tree = LayerTree::new();
        let root = tree.create_transform(Transform::IDENTITY);
        let bounds = rect(0., 0., 16., 12.);
        let picture = tree.create_picture(canvas.finish(), bounds);
        tree.set_children(root, vec![picture]);
        tree.set_root(root);
        let scene = tree
            .record_offset_layer_for_image(root, bounds, 1.)
            .unwrap();
        let frame = renderer.capture_layer_image(&scene).unwrap();
        for y in 0..12 {
            for x in 0..16 {
                let actual = premultiplied(&frame, x, y);
                if !collapsed && (2..14).contains(&x) && (1..11).contains(&y) {
                    if filtered {
                        assert_eq!(actual, [34, 153, 68, 255], "filtered at ({x},{y})");
                        continue;
                    }
                    let local_x = if quarter_turn {
                        y as f32 + 0.5
                    } else {
                        x as f32 + 0.5 - 4.
                    };
                    let want = ((local_x / 8.).clamp(0., 1.) * 255.).round() as u8;
                    assert_eq!(actual[3], 255, "sample {sample}, ({x},{y})");
                    assert!(
                        actual[..3].iter().all(|v| v.abs_diff(want) <= 1),
                        "sample {sample}, ({x},{y}): {actual:?}, expected intensity {want}"
                    );
                } else {
                    assert_eq!(actual, [0, 32, 64, 255], "sample {sample}, ({x},{y})");
                }
            }
        }
    }
}

fn read(
    renderer: &mut WgpuRenderer,
    mode: BlendMode,
    destination: Color,
    soft_clip: bool,
) -> CapturedFrame {
    let mut canvas = Canvas::default();
    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(32., 32.));
    canvas.rect(bounds, destination);
    let paint = Paint::new()
        .brush(Color::rgba(240, 32, 128, 96))
        .blend_mode(mode);
    if soft_clip {
        canvas.save_clip_rrect(RRect::uniform(
            Rect::from_origin_size(Offset::new(8.5, 8.), Size::new(16., 16.)),
            0.,
        ));
        canvas.draw_rect(bounds, &paint);
        canvas.restore();
    } else {
        let mut path = Path::builder();
        path.move_to(Offset::new(8., 8.))
            .line_to(Offset::new(24., 8.))
            .line_to(Offset::new(8., 24.))
            .close();
        canvas.draw_path(Arc::new(path.build()), &paint, FillRule::NonZero);
    }
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let picture = tree.create_picture(canvas.finish(), bounds);
    tree.set_children(root, vec![picture]);
    tree.set_root(root);
    let scene = tree
        .record_offset_layer_for_image(root, bounds, 1.)
        .unwrap();
    renderer.capture_layer_image(&scene).unwrap()
}

fn premultiplied(frame: &CapturedFrame, x: u32, y: u32) -> [u8; 4] {
    let at = ((y * frame.width + x) * 4) as usize;
    let a = frame.rgba8[at + 3];
    let mul =
        |channel: usize| ((u32::from(frame.rgba8[at + channel]) * u32::from(a) + 127) / 255) as u8;
    [mul(0), mul(1), mul(2), a]
}

#[test]
fn covered_canvas_porter_duff_blends_keep_translucent_backdrop_geometry() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No WGPU renderer for Canvas covered blend readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    for (mode, inside, edge, opaque) in [
        (
            BlendMode::DstOver,
            [69, 54, 96, 176],
            [47, 51, 84, 152],
            [48, 96, 144, 255],
        ),
        (
            BlendMode::SrcAtop,
            [60, 36, 69, 128],
            [42, 42, 71, 128],
            [120, 72, 138, 255],
        ),
        (
            BlendMode::Xor,
            [60, 36, 69, 128],
            [42, 42, 70, 128],
            [30, 60, 90, 159],
        ),
    ] {
        let frame = read(&mut renderer, mode, Color::rgba(48, 96, 144, 128), false);
        let opaque_frame = read(&mut renderer, mode, Color::rgba(48, 96, 144, 255), false);
        assert_eq!(premultiplied(&frame, 22, 22), [24, 48, 72, 128]);
        assert_eq!(premultiplied(&opaque_frame, 22, 22), [48, 96, 144, 255]);
        let clipped = read(&mut renderer, mode, Color::rgba(48, 96, 144, 128), true);
        assert_eq!(premultiplied(&clipped, 7, 11), [24, 48, 72, 128]);
        for (actual, want) in [
            (premultiplied(&clipped, 8, 11), edge),
            (premultiplied(&frame, 11, 11), inside),
            (premultiplied(&frame, 15, 16), edge),
            (premultiplied(&opaque_frame, 11, 11), opaque),
        ] {
            assert!(
                actual
                    .into_iter()
                    .zip(want)
                    .all(|(a, b)| a.abs_diff(b) <= 1),
                "{mode:?}: {actual:?} vs {want:?}"
            );
        }
    }
}

#[test]
fn canvas_affine_methods_paint_at_the_queried_coordinates_without_leaking_after_restore() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No WGPU renderer for Canvas transform readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let rect = |x, y, w, h| Rect::from_origin_size(Offset::new(x, y), Size::new(w, h));
    let bounds = rect(0., 0., 28., 38.);
    let mut canvas = Canvas::default();
    canvas.save();
    canvas.translate(10., 20.);
    canvas.scale_non_uniform(2., 3.);
    canvas.rotate(std::f32::consts::FRAC_PI_2);
    canvas.skew(0.25, -0.5);
    let center = canvas
        .current_transform()
        .transform_point(Offset::new(2., 2.));
    assert!((center.x - 8.).abs() < 0.00001 && (center.y - 27.5).abs() < 0.00001);
    canvas.draw_rect(
        rect(0., 0., 4., 4.),
        &Paint::new().color(Color::rgba(255, 0, 0, 255)),
    );
    canvas.restore();
    canvas.draw_rect(
        rect(1., 1., 2., 2.),
        &Paint::new().color(Color::rgba(0, 255, 0, 255)),
    );

    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let layer = tree.create_picture(canvas.finish(), bounds);
    tree.set_children(root, vec![layer]);
    tree.set_root(root);
    let scene = tree
        .record_offset_layer_for_image(root, bounds, 1.)
        .unwrap();
    let frame = renderer.capture_layer_image(&scene).unwrap();
    assert_eq!(premultiplied(&frame, 8, 26), [255, 0, 0, 255]);
    assert_eq!(premultiplied(&frame, 1, 1), [0, 255, 0, 255]);
    for (x, y) in [(17, 26), (8, 19), (0, 26)] {
        assert_eq!(premultiplied(&frame, x, y), [0; 4]);
    }
}

#[test]
fn conservative_difference_clip_bounds_admit_the_wgpu_antialiased_edge() {
    use incular_rendering::ClipOp;

    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No WGPU renderer for Canvas clip bounds readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let rect = |x, y, w, h| Rect::from_origin_size(Offset::new(x, y), Size::new(w, h));
    let bounds = rect(0., 0., 20., 20.);
    for (edge, expected) in [(5.25, 191_u8), (5.75, 64_u8)] {
        let mut canvas = Canvas::with_cull_rect(bounds);
        canvas.clip_rect(rect(-2., -2., edge + 2., 24.), ClipOp::Difference, true);
        let admitted = canvas.destination_clip_bounds();
        assert_eq!(admitted, rect(5., 0., 15., 20.));
        canvas.draw_color(Color::WHITE, BlendMode::Src);

        let mut tree = LayerTree::new();
        let root = tree.create_transform(Transform::IDENTITY);
        let layer = tree.create_picture(canvas.finish(), bounds);
        tree.set_children(root, vec![layer]);
        tree.set_root(root);
        let scene = tree
            .record_offset_layer_for_image(root, bounds, 1.)
            .unwrap();
        let frame = renderer.capture_layer_image(&scene).unwrap();
        assert_eq!(premultiplied(&frame, 4, 10), [0; 4]);
        let fringe = premultiplied(&frame, 5, 10);
        assert!(fringe[3].abs_diff(expected) <= 1, "edge {edge}: {fringe:?}");
        assert_eq!(premultiplied(&frame, 6, 10), [255; 4]);
    }
}

#[test]
fn unfinished_canvas_scopes_composite_identically_to_explicit_restores() {
    use incular_rendering::ClipOp;

    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No WGPU renderer for Canvas auto-restore readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let rect = |x, y, w, h| Rect::from_origin_size(Offset::new(x, y), Size::new(w, h));
    let bounds = rect(0., 0., 12., 12.);
    for explicit in [false, true] {
        let mut canvas = Canvas::default();
        canvas.translate(2., 0.);
        canvas.restore();
        canvas.save_opacity_layer(Some(rect(0., 0., 8., 8.)), 128. / 255.);
        canvas.save();
        canvas.translate(1., 1.);
        canvas.clip_rect(rect(1., 1., 2., 2.), ClipOp::Intersect, false);
        canvas.draw_color(Color::rgba(255, 0, 0, 255), BlendMode::Src);
        if explicit {
            canvas.restore_to_count(1);
        }

        let mut tree = LayerTree::new();
        let root = tree.create_transform(Transform::IDENTITY);
        let layer = tree.create_picture(canvas.finish(), bounds);
        tree.set_children(root, vec![layer]);
        tree.set_root(root);
        let scene = tree
            .record_offset_layer_for_image(root, bounds, 1.)
            .unwrap();
        let frame = renderer.capture_layer_image(&scene).unwrap();
        for row in 0..12 {
            for column in 0..12 {
                let expected = if (4..6).contains(&column) && (2..4).contains(&row) {
                    [128, 0, 0, 128]
                } else {
                    [0; 4]
                };
                assert_eq!(
                    premultiplied(&frame, column, row),
                    expected,
                    "({column},{row}), explicit={explicit}"
                );
            }
        }
    }
}
