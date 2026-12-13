//! A morphology over a compound stroke rasterizes the stroke's outline
//! directly: overlapping contours merge into one opaque span per row, and a
//! contour that leaves the target closes at the target's edge.
#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use std::sync::Arc;

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{
    Brush, DisplayList, LayerTree, Morphology, MorphologyOp, PaintCommand, Path, Stroke,
};
use incular_wgpu::{CapturedFrame, WgpuRenderer};

const WIDTH: u32 = 64;
const HEIGHT: u32 = 16;

fn renderer() -> Option<WgpuRenderer> {
    match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => Some(renderer),
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No WGPU renderer for compound stroke readback: {error}");
            None
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    }
}

/// Two butt-capped horizontal contours 4 px wide on rows 4..8, dilated by
/// one pixel.
fn dilated_stroke(renderer: &mut WgpuRenderer, contours: [(f32, f32); 2]) -> CapturedFrame {
    let mut path = Path::builder();
    for (start, end) in contours {
        path.move_to(Offset::new(start, 6.))
            .line_to(Offset::new(end, 6.));
    }
    let mut list = DisplayList::new();
    list.push(PaintCommand::StrokePath {
        path: Arc::new(path.build()),
        brush: Brush::Solid(Color::WHITE),
        stroke: Stroke {
            width: 4.,
            ..Stroke::default()
        },
    });
    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(WIDTH as f32, HEIGHT as f32));
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let morphology = tree.create_morphology(Morphology::new(MorphologyOp::Dilate, 1., 1.));
    let picture = tree.create_picture(list, bounds);
    tree.set_children(morphology, vec![picture]);
    tree.set_children(root, vec![morphology]);
    tree.set_root(root);
    let scene = tree
        .record_offset_layer_for_image(root, bounds, 1.)
        .unwrap();
    renderer.capture_layer_image(&scene).unwrap()
}

fn alpha(frame: &CapturedFrame, x: u32, y: u32) -> u8 {
    frame.rgba8[((y * frame.width + x) * 4 + 3) as usize]
}

fn assert_span(frame: &CapturedFrame, left: u32, right: u32) {
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let inside = (3..9).contains(&y) && (left..right).contains(&x);
            assert_eq!(
                alpha(frame, x, y),
                if inside { 255 } else { 0 },
                "({x}, {y}) spans {left}..{right}"
            );
        }
    }
}

#[test]
fn overlapping_contours_emit_one_opaque_span_per_row() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let frame = dilated_stroke(&mut renderer, [(6., 40.), (24., 52.)]);
    assert_span(&frame, 5, 53);
}

#[test]
fn a_contour_crossing_the_right_edge_closes_at_the_target() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let frame = dilated_stroke(&mut renderer, [(6., 40.), (24., 400.)]);
    assert_span(&frame, 5, WIDTH);
}
