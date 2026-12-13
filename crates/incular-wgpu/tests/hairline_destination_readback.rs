//! A zero-width stroke keeps the same single-device-pixel coverage under
//! scale, whether or not a destination-reading blend group elsewhere in the
//! scene shrinks the composition target around it.
#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use std::sync::Arc;

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{BlendMode, Brush, DisplayList, LayerTree, PaintCommand, Path, Stroke};
use incular_wgpu::{CapturedFrame, WgpuRenderer};

const SIDE: u32 = 64;

/// A hairline from (6, 0) to (40, 0) under `transform`, beside a 4 px
/// multiply group at (4, 4) that reads the destination.
fn capture(renderer: &mut WgpuRenderer, transform: Transform, scale: f32) -> CapturedFrame {
    let mut path = Path::builder();
    path.move_to(Offset::new(6., 0.))
        .line_to(Offset::new(40., 0.));
    let path = Arc::new(path.build());
    let mut line = DisplayList::new();
    let line_bounds = path.tight_bounds().expect("line bounds");
    line.push(PaintCommand::StrokePath {
        path,
        brush: Brush::Solid(Color::WHITE),
        stroke: Stroke {
            width: 0.,
            ..Stroke::default()
        },
    });
    let blend_rect = Rect::from_origin_size(Offset::new(4., 4.), Size::new(4., 4.));
    let mut square = DisplayList::new();
    square.push(PaintCommand::Rect {
        rect: blend_rect,
        color: Color::WHITE,
    });
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let transformed = tree.create_transform(transform);
    let line_picture = tree.create_picture(line, line_bounds);
    let blend = tree.create_blend(BlendMode::Multiply);
    let blend_picture = tree.create_picture(square, blend_rect);
    tree.set_children(transformed, vec![line_picture]);
    tree.set_children(blend, vec![blend_picture]);
    tree.set_children(root, vec![transformed, blend]);
    tree.set_root(root);
    let side = SIDE as f32 / scale;
    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(side, side));
    let scene = tree
        .record_offset_layer_for_image(root, bounds, f64::from(scale))
        .unwrap();
    renderer.capture_layer_image(&scene).unwrap()
}

#[test]
fn a_scaled_hairline_beside_a_blend_group_keeps_single_pixel_coverage() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No WGPU renderer for hairline readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    // Both place the line at device y = 32.25.
    for (transform, scale) in [
        (Transform::translation(Offset::new(0., 32.25)), 1.),
        (
            Transform::translation(Offset::new(0., 16.125))
                .then(Transform::scale_non_uniform(2., 8.)),
            2.,
        ),
    ] {
        let frame = capture(&mut renderer, transform, scale);
        assert_eq!((frame.width, frame.height), (SIDE, SIDE));
        let alpha = [30, 31, 32, 33].map(|y| frame.rgba8[((y * SIDE + 32) * 4 + 3) as usize]);
        for (actual, expected) in alpha.into_iter().zip([0, 64, 191, 0]) {
            assert!(
                actual.abs_diff(expected) <= 1,
                "{transform:?} at {scale}: {alpha:?}"
            );
        }
    }
}
