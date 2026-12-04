#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{BlendMode, Canvas, FillRule, LayerTree, Paint, Path, RRect};
use incular_wgpu::{CapturedFrame, WgpuRenderer};
use std::sync::Arc;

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
