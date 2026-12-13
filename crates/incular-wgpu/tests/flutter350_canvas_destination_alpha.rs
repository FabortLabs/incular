#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{BlendMode, Canvas, ColorFilter, FillRule, LayerTree, Paint, Path, RRect};
use incular_wgpu::{CapturedFrame, WgpuRenderer};
use std::sync::Arc;

fn read(
    renderer: &mut WgpuRenderer,
    mode: BlendMode,
    source: Color,
    filter: Option<ColorFilter>,
    soft_clip: bool,
) -> CapturedFrame {
    let mut canvas = Canvas::default();
    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(32., 32.));
    canvas.rect(bounds, Color::rgba(48, 96, 144, 128));
    let paint = Paint::new()
        .brush(source)
        .color_filter(filter)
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
fn canvas_src_in_reads_original_destination_alpha_at_covered_pixels() {
    check(BlendMode::SrcIn, [45, 6, 24, 48], [35, 27, 48, 88]);
}

#[test]
fn canvas_dst_atop_keeps_the_weighted_destination_color_and_replaces_alpha() {
    check(BlendMode::DstAtop, [54, 24, 51, 96], [39, 36, 62, 112]);
}

fn check(mode: BlendMode, source_interior: [u8; 4], source_edge: [u8; 4]) {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No WGPU renderer for Canvas {mode:?} readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let zero = ColorFilter::matrix([
        1., 0., 0., 0., 0., 0., 1., 0., 0., 0., 0., 0., 1., 0., 0., 0., 0., 0., 0., 0.,
    ]);
    for (source, filter, inside, edge) in [
        (
            Color::rgba(240, 32, 128, 96),
            None,
            source_interior,
            source_edge,
        ),
        (
            Color::rgba(255, 0, 0, 255),
            Some(zero),
            [0; 4],
            [12, 24, 36, 64],
        ),
    ] {
        let triangle = read(&mut renderer, mode, source, filter, false);
        let clipped = read(&mut renderer, mode, source, filter, true);
        assert_eq!(premultiplied(&triangle, 22, 22), [24, 48, 72, 128]);
        assert_eq!(premultiplied(&clipped, 7, 11), [24, 48, 72, 128]);
        for (actual, want) in [
            (premultiplied(&clipped, 8, 11), edge),
            (premultiplied(&triangle, 11, 11), inside),
            (premultiplied(&triangle, 15, 16), edge),
        ] {
            assert!(
                actual
                    .into_iter()
                    .zip(want)
                    .all(|(a, b)| a.abs_diff(b) <= 1),
                "{mode:?} {source:?}: {actual:?} vs {want:?}"
            );
        }
    }
}
