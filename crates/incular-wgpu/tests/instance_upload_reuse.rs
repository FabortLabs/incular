//! Skipping an instance upload the buffer already holds never shows stale
//! instances: across captures that grow, shrink and recolor the same rows,
//! and within one capture where an offscreen group fills the same buffers
//! before the main pass.
#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_platform::PhysicalSize;
use incular_rendering::{DisplayList, LayerTree, PaintCommand};
use incular_wgpu::WgpuRenderer;

const ROW: f32 = 10.;
const ROWS: usize = 20;
const WIDTH: usize = 100;

fn frame() -> Rect {
    Rect::from_origin_size(Offset::ZERO, Size::new(WIDTH as f32, ROW * ROWS as f32))
}

fn palette(index: usize, shift: u8) -> Color {
    let step = index as u8;
    Color::rgba(
        step.wrapping_mul(37).wrapping_add(shift),
        step.wrapping_mul(71).wrapping_add(90),
        200u8.wrapping_sub(step.wrapping_mul(9)).wrapping_add(shift),
        255,
    )
}

/// `rows` solid rows on the left; on the right the same rows inside a
/// half-opacity group, over a backing rectangle so the opacity cannot fold
/// into the rows and the group renders offscreen.
fn capture(gpu: &mut WgpuRenderer, rows: usize, shift: u8) -> (Vec<u8>, u64) {
    let mut main = DisplayList::new();
    let mut group = DisplayList::new();
    group.push(PaintCommand::Rect {
        rect: Rect::from_origin_size(Offset::new(60., 0.), Size::new(40., ROW * rows as f32)),
        color: Color::rgba(0, 0, 0, 255),
    });
    for index in 0..rows {
        let y = ROW * index as f32;
        main.push(PaintCommand::Rect {
            rect: Rect::from_origin_size(Offset::new(0., y), Size::new(40., ROW)),
            color: palette(index, shift),
        });
        group.push(PaintCommand::Rect {
            rect: Rect::from_origin_size(Offset::new(60., y), Size::new(40., ROW)),
            color: palette(index, shift.wrapping_add(40)),
        });
    }
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let main = tree.create_picture(main, frame());
    let opacity = tree.create_opacity(0.5);
    let group = tree.create_picture(group, frame());
    tree.set_children(opacity, vec![group]);
    tree.set_children(root, vec![main, opacity]);
    tree.set_root(root);
    let scene = tree
        .record_offset_layer_for_image(root, frame(), 1.)
        .unwrap();
    let before = gpu.counters().offscreen_composite_draws;
    let pixels = gpu.capture_layer_image(&scene).unwrap().rgba8;
    (pixels, gpu.counters().offscreen_composite_draws - before)
}

fn pixel(pixels: &[u8], x: usize, y: usize) -> [u8; 4] {
    let start = 4 * (y * WIDTH + x);
    pixels[start..start + 4].try_into().unwrap()
}

fn assert_rows(name: &str, pixels: &[u8], rows: usize, shift: u8) {
    for index in 0..ROWS {
        let y = index * ROW as usize + ROW as usize / 2;
        let left = pixel(pixels, 20, y);
        let right = pixel(pixels, 80, y);
        if index >= rows {
            assert_eq!(left[3], 0, "{name}: row {index} must be empty on the left");
            assert_eq!(
                right[3], 0,
                "{name}: row {index} must be empty on the right"
            );
            continue;
        }
        let solid = palette(index, shift);
        assert_eq!(
            left,
            [solid.red, solid.green, solid.blue, 255],
            "{name}: solid row {index}"
        );
        let faded = palette(index, shift.wrapping_add(40));
        let close = |actual: u8, expected: u8| actual.abs_diff(expected) <= 2;
        assert!(
            close(right[0], faded.red)
                && close(right[1], faded.green)
                && close(right[2], faded.blue)
                && close(right[3], 128),
            "{name}: grouped row {index} is {right:?}, expected {faded:?} at half alpha"
        );
    }
}

fn renderer() -> Option<WgpuRenderer> {
    match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => Some(renderer),
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for instance upload reuse: {error}");
            None
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    }
}

#[test]
fn a_layer_capture_between_slot_frames_cannot_replace_window_instances() {
    let Some(mut gpu) = renderer() else { return };
    gpu.resize(PhysicalSize::new(WIDTH as u32, (ROW * ROWS as f32) as u32));
    let mut tree = LayerTree::new();
    let mut list = DisplayList::new();
    list.push(PaintCommand::Rect {
        rect: Rect::from_origin_size(Offset::ZERO, Size::new(30., 20.)),
        color: Color::WHITE,
    });
    let picture = tree.create_picture(list, frame());
    let pan = tree.create_transform(Transform::IDENTITY);
    tree.set_children(pan, vec![picture]);
    tree.set_root(pan);
    let mut place = |x| {
        tree.update_transform(pan, Transform::translation(Offset::new(x, 0.)));
        tree.flatten()
    };
    let _ = place(1.);
    let scenes = [place(2.), place(3.)];
    let draw = |gpu: &mut WgpuRenderer, scene: &DisplayList| {
        gpu.request_capture();
        gpu.render(scene, 1.).unwrap();
        gpu.take_capture().unwrap().unwrap().rgba8
    };
    let original = draw(&mut gpu, &scenes[0]);
    let shifted = draw(&mut gpu, &scenes[1]);
    assert_ne!(pixel(&original, 2, 5), pixel(&shifted, 2, 5));
    let replays = gpu.counters().slot_table_frames;
    assert!(replays > 0);
    let _ = capture(&mut gpu, ROWS, 73);
    assert!(draw(&mut gpu, &scenes[0]) == original);
    assert!(draw(&mut gpu, &scenes[1]) == shifted);
    assert_eq!(gpu.counters().slot_table_frames, replays + 2);
}

#[test]
fn reused_instance_uploads_never_show_stale_rows() {
    let Some(mut gpu) = renderer() else { return };
    let reused_before = gpu.counters().instance_uploads_reused;
    for (name, rows, shift) in [
        ("full", ROWS, 0),
        ("prefix of the previous rows", ROWS / 2, 0),
        ("recolored", ROWS, 17),
        ("first scene again", ROWS, 0),
        ("prefix again", ROWS / 2, 0),
    ] {
        let (pixels, composites) = capture(&mut gpu, rows, shift);
        assert!(composites > 0, "{name}: the group must render offscreen");
        assert_rows(name, &pixels, rows, shift);
    }
    assert!(
        gpu.counters().instance_uploads_reused > reused_before,
        "a prefix of the uploaded rows should reuse the buffer"
    );
}

// Drive real stream updates independently of the wall-clock deadline that
// determines whether the renderer submits between two offscreen passes.
#[path = "../src/renderer/instance_stream.rs"]
mod instance_stream;

#[test]
fn appended_passes_patch_their_own_bytes_across_changed_pass_boundaries() {
    let mut known = Vec::new();
    let mut buffer = [0_u8; 32];
    let mut pass = |offset: usize, words: &[u8], expected| {
        let mut bytes: Vec<u8> = words.iter().flat_map(|&word| [word; 4]).collect();
        let dirty = instance_stream::update(&mut known, offset, &mut bytes);
        assert_eq!(dirty, expected);
        buffer[dirty.clone()].copy_from_slice(&known[dirty]);
        assert_eq!(known, buffer[..known.len()]);
        for (index, &word) in words.iter().enumerate() {
            let start = offset + 4 * index;
            assert_eq!(buffer[start..start + 4], [word; 4]);
        }
    };
    pass(0, &[], 0..0);
    pass(0, &[1, 2], 0..8);
    pass(8, &[3, 4, 5, 6], 8..24);
    // Same first pass and sparse append.
    pass(0, &[1, 2], 0..0);
    pass(8, &[3, 9, 5, 6], 12..16);
    // Shorter changed first pass, unchanged append, then an unknown tail.
    pass(0, &[7], 0..4);
    pass(4, &[2, 3, 9], 0..0);
    pass(16, &[5, 6, 7, 8], 24..32);
    // The first pass now ends inside the old second pass. Change the
    // entire remaining suffix and then reuse it in one larger pass.
    pass(0, &[7, 2, 3], 0..0);
    pass(12, &[1, 2, 3, 4, 5], 12..32);
    pass(0, &[7, 2, 3, 1, 2, 3, 4, 5], 0..0);
}
