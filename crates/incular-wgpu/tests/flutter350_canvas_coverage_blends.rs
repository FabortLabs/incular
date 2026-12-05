#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{BlendMode, Canvas, FillRule, LayerTree, Paint, Path, RRect};
use incular_wgpu::{CapturedFrame, WgpuRenderer};
use std::sync::Arc;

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
