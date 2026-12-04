//! The analytic clip table holds 256 nodes per texture row. A frame with
//! more clips than that spans several rows, and every draw must still read
//! its own clip: the wrong node would cut away the wrong cell.
#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{DisplayList, LayerTree, PaintCommand, RRect};
use incular_wgpu::WgpuRenderer;

const CELL: usize = 10;
const COLUMNS: usize = 20;
/// 20 × 16 = 320 clipped cells: more than one 256-node table row.
const ROWS: usize = 16;

fn color(index: usize) -> Color {
    Color::rgba((index * 7 % 256) as u8, (index * 13 % 256) as u8, 200, 255)
}

#[test]
fn clips_past_the_first_table_row_cut_their_own_cells() {
    let mut gpu = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for the soft clip table: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let frame = Rect::from_origin_size(
        Offset::ZERO,
        Size::new((COLUMNS * CELL) as f32, (ROWS * CELL) as f32),
    );
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let mut cells = Vec::with_capacity(COLUMNS * ROWS);
    for index in 0..COLUMNS * ROWS {
        let origin = Offset::new(
            (index % COLUMNS * CELL) as f32,
            (index / COLUMNS * CELL) as f32,
        );
        let cell = Rect::from_origin_size(origin, Size::new(CELL as f32, CELL as f32));
        // Each clip covers only its own cell, inset by two pixels.
        let clip = tree.create_clip_rrect(RRect::uniform(
            Rect::from_origin_size(origin + Offset::new(2., 2.), Size::new(6., 6.)),
            2.,
        ));
        let mut content = DisplayList::new();
        content.push(PaintCommand::Rect {
            rect: cell,
            color: color(index),
        });
        let picture = tree.create_picture(content, cell);
        tree.set_children(clip, vec![picture]);
        cells.push(clip);
    }
    tree.set_children(root, cells);
    tree.set_root(root);
    let scene = tree.record_offset_layer_for_image(root, frame, 1.).unwrap();
    let pixels = gpu.capture_layer_image(&scene).unwrap().rgba8;

    let width = COLUMNS * CELL;
    let pixel = |x: usize, y: usize| -> [u8; 4] {
        let start = 4 * (y * width + x);
        pixels[start..start + 4].try_into().unwrap()
    };
    for index in 0..COLUMNS * ROWS {
        let (x, y) = (index % COLUMNS * CELL, index / COLUMNS * CELL);
        let expected = color(index);
        assert_eq!(
            pixel(x + 5, y + 5),
            [expected.red, expected.green, expected.blue, 255],
            "cell {index} must show its color inside its clip"
        );
        assert_eq!(
            pixel(x, y)[3],
            0,
            "cell {index} must be clipped outside its rounded rectangle"
        );
    }
}
