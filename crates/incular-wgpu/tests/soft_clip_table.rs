//! The analytic clip table holds 256 nodes per texture row and persists
//! across passes and frames. A frame with more clips than one row spans
//! several rows, and every draw must still read its own clip; a table
//! updated in place must never show a previous frame's clips.
#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{DisplayList, LayerTree, PaintCommand, RRect};
use incular_wgpu::WgpuRenderer;

const CELL: usize = 10;
const COLUMNS: usize = 20;
/// 20 × 16 = 320 clipped cells: more than one 256-node table row.
const ROWS: usize = 16;

fn renderer() -> Option<WgpuRenderer> {
    match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => Some(renderer),
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for the soft clip table: {error}");
            None
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    }
}

fn color(index: usize, shift: usize) -> Color {
    let step = index + shift;
    Color::rgba((step * 7 % 256) as u8, (step * 13 % 256) as u8, 200, 255)
}

/// The first `cells` cells, each filled with its color and clipped to a
/// rounded rectangle `inset` pixels inside the cell.
fn capture(gpu: &mut WgpuRenderer, cells: usize, inset: usize, shift: usize) -> Vec<u8> {
    let frame = Rect::from_origin_size(
        Offset::ZERO,
        Size::new((COLUMNS * CELL) as f32, (ROWS * CELL) as f32),
    );
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let mut clips = Vec::with_capacity(cells);
    for index in 0..cells {
        let origin = Offset::new(
            (index % COLUMNS * CELL) as f32,
            (index / COLUMNS * CELL) as f32,
        );
        let cell = Rect::from_origin_size(origin, Size::new(CELL as f32, CELL as f32));
        let inner = (CELL - 2 * inset) as f32;
        let clip = tree.create_clip_rrect(RRect::uniform(
            Rect::from_origin_size(
                origin + Offset::new(inset as f32, inset as f32),
                Size::new(inner, inner),
            ),
            1.,
        ));
        let mut content = DisplayList::new();
        content.push(PaintCommand::Rect {
            rect: cell,
            color: color(index, shift),
        });
        let picture = tree.create_picture(content, cell);
        tree.set_children(clip, vec![picture]);
        clips.push(clip);
    }
    tree.set_children(root, clips);
    tree.set_root(root);
    let scene = tree.record_offset_layer_for_image(root, frame, 1.).unwrap();
    gpu.capture_layer_image(&scene).unwrap().rgba8
}

fn assert_cells(name: &str, pixels: &[u8], cells: usize, inset: usize, shift: usize) {
    let width = COLUMNS * CELL;
    let pixel = |x: usize, y: usize| -> [u8; 4] {
        let start = 4 * (y * width + x);
        pixels[start..start + 4].try_into().unwrap()
    };
    for index in 0..COLUMNS * ROWS {
        let (x, y) = (index % COLUMNS * CELL, index / COLUMNS * CELL);
        if index >= cells {
            assert_eq!(pixel(x + 5, y + 5)[3], 0, "{name}: cell {index} is empty");
            continue;
        }
        let expected = color(index, shift);
        assert_eq!(
            pixel(x + 5, y + 5),
            [expected.red, expected.green, expected.blue, 255],
            "{name}: cell {index} must show its color inside its clip"
        );
        // The column just left of this frame's clip: a stale, wider clip
        // from an earlier frame would paint it.
        assert_eq!(
            pixel(x + inset - 1, y + 5)[3],
            0,
            "{name}: cell {index} must be clipped {inset} px in"
        );
    }
}

#[test]
fn clips_past_the_first_table_row_cut_their_own_cells() {
    let Some(mut gpu) = renderer() else {
        return;
    };
    let cells = COLUMNS * ROWS;
    let pixels = capture(&mut gpu, cells, 2, 0);
    assert_cells("multi-row", &pixels, cells, 2, 0);
}

#[test]
fn an_updated_table_never_shows_earlier_clips_and_is_allocated_once() {
    let Some(mut gpu) = renderer() else {
        return;
    };
    let all = COLUMNS * ROWS;
    for (name, cells, inset, shift) in [
        ("full", all, 1, 0),
        ("same scene again", all, 1, 0),
        ("narrower clips", all, 3, 0),
        ("fewer cells", 100, 2, 5),
        ("full again, recolored", all, 1, 9),
        ("recolored scene again", all, 1, 9),
    ] {
        let pixels = capture(&mut gpu, cells, inset, shift);
        assert_cells(name, &pixels, cells, inset, shift);
    }
    assert_eq!(
        gpu.counters().soft_clip_table_allocations,
        1,
        "every frame fits the first table, so it is updated in place"
    );
}
