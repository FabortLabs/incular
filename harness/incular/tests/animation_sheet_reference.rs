//! The pinned Flutter animation sheet fixtures, using actual WGPU captures.

#![cfg(not(target_arch = "wasm32"))]

use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

use incular_animation::{AnimationController, TweenValue};
use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{DisplayList, LayerId, LayerTree, PaintCommand};
use incular_wgpu::{LayerGpuImage, WgpuRenderer};

fn renderer() -> Option<WgpuRenderer> {
    match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => Some(renderer),
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No WGPU renderer for animation recording: {error}");
            None
        }
        Err(error) => panic!("Required WGPU renderer unavailable: {error}"),
    }
}

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::from_origin_size(Offset::new(x, y), Size::new(width, height))
}

fn picture(controller: &AnimationController) -> DisplayList {
    let yellow =
        TweenValue::new(rect(1., 1., 1., 1.), rect(11., 1., 1., 1.)).evaluate(controller.value());
    let mut display = DisplayList::new();
    display.push(PaintCommand::Rect {
        rect: yellow,
        color: Color::rgba(255, 235, 59, 255),
    });
    for border in [
        rect(0., 0., 12., 1.),
        rect(0., 2., 12., 1.),
        rect(0., 0., 1., 3.),
        rect(11., 0., 1., 3.),
    ] {
        display.push(PaintCommand::Rect {
            rect: border,
            color: Color::BLACK,
        });
    }
    display
}

fn record(
    tree: &mut LayerTree,
    renderer: &mut WgpuRenderer,
    layer: LayerId,
    bounds: Rect,
) -> LayerGpuImage {
    let scene = tree
        .record_offset_layer_for_image(layer, bounds, 1.)
        .unwrap();
    renderer.submit_layer_image(&scene).unwrap()
}

fn collate(frames: &[LayerGpuImage], columns: u32) -> (u32, u32, Vec<u8>) {
    let (w, h) = frames[0].physical_size();
    let width = w * columns;
    let height = h * (frames.len() as u32).div_ceil(columns);
    let mut sheet = vec![0; (4 * width * height) as usize];
    for (index, frame) in frames.iter().enumerate() {
        assert_eq!(frame.physical_size(), (w, h));
        let pixels = frame.read_rgba8().unwrap().rgba8;
        let left = w * (index as u32 % columns);
        let top = h * (index as u32 / columns);
        for row in 0..h {
            let from = (4 * row * w) as usize;
            let to = (4 * ((top + row) * width + left)) as usize;
            let bytes = (4 * w) as usize;
            sheet[to..to + bytes].copy_from_slice(&pixels[from..from + bytes]);
        }
    }
    (width, height, sheet)
}

fn compare_reference(name: &str, width: u32, height: u32, bytes: &[u8]) {
    let Some(root) = std::env::var_os("INCULAR_ANIMATION_SHEET_REFERENCE_DIR").map(PathBuf::from)
    else {
        return;
    };
    let reference = image::open(root.join("test").join(name))
        .unwrap()
        .to_rgba8();
    assert_eq!(reference.dimensions(), (width, height));
    assert_eq!(reference.as_raw(), bytes);
}

fn verify_cells(sheet: &(u32, u32, Vec<u8>), w: u32, h: u32, yellow_x: &[u32]) {
    let (width, height, bytes) = sheet;
    assert_eq!((*width, *height), (5 * w, 2 * h));
    let pixel = |x, y| {
        let start = (4 * (y * width + x)) as usize;
        <[u8; 4]>::try_from(&bytes[start..start + 4]).unwrap()
    };
    for tile in 0..10 {
        let left = w * (tile % 5);
        let top = h * (tile / 5);
        for y in 0..h {
            for x in 0..w {
                let expected = match yellow_x.get(tile as usize) {
                    None => [0; 4],
                    Some(_) if y == 0 || y == 2 || x == 0 || x == 11 => [0, 0, 0, 255],
                    Some(at) if x == *at => [255, 235, 59, 255],
                    Some(_) => [0; 4],
                };
                assert_eq!(
                    pixel(left + x, top + y),
                    expected,
                    "tile {tile}, pixel ({x}, {y})"
                );
            }
        }
    }
}

#[test]
fn frame_sheet_skips_paused_samples_and_keeps_five_cells_per_row() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let start = Instant::now();
    let controller = AnimationController::new(Duration::from_secs(1));
    let _ = controller.repeat_forever(start, false);
    let bounds = rect(0., 0., 12., 3.);
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let child = tree.create_picture(picture(&controller), bounds);
    tree.set_root(root);
    tree.set_children(root, vec![child]);
    let mut frames = Vec::new();
    for step in 0..8 {
        controller.tick(start + Duration::from_millis(step * 100));
        tree.update_picture(child, picture(&controller), bounds);
        if step != 2 && step != 3 {
            frames.push(record(&mut tree, &mut renderer, root, bounds));
        }
    }
    assert_eq!(frames.len(), 6);
    let sheet = collate(&frames, 5);
    verify_cells(&sheet, 12, 3, &[1, 2, 5, 6, 7, 8]);
    compare_reference(
        "test.animation_sheet_builder.collate.png",
        sheet.0,
        sheet.1,
        &sheet.2,
    );
    // The owned handles in frames release their captures when this session ends.
    drop(frames);
}

#[test]
fn full_scene_crop_captures_a_painted_sibling_of_the_recording_boundary() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let start = Instant::now();
    let controller = AnimationController::new(Duration::from_secs(1));
    let _ = controller.repeat_forever(start, false);
    let bounds = rect(0., 0., 12., 3.);
    let crop = rect(0., 0., 8., 2.);
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let sibling = tree.create_picture(picture(&controller), bounds);
    let recorder = tree.create_transform(Transform::IDENTITY);
    tree.set_root(root);
    tree.set_children(root, vec![sibling, recorder]);
    let same_bounds_without_sibling = record(&mut tree, &mut renderer, recorder, crop)
        .read_rgba8()
        .unwrap();
    assert!(
        same_bounds_without_sibling
            .rgba8
            .iter()
            .all(|&byte| byte == 0)
    );

    let mut frames = Vec::new();
    for step in 0..6 {
        controller.tick(start + Duration::from_millis(step * 100));
        tree.update_picture(sibling, picture(&controller), bounds);
        frames.push(record(&mut tree, &mut renderer, root, crop));
    }
    let sheet = collate(&frames, 5);
    verify_cells(&sheet, 8, 2, &[1, 2, 3, 4, 5, 6]);
    compare_reference(
        "test.animation_sheet_builder.out_of_tree.png",
        sheet.0,
        sheet.1,
        &sheet.2,
    );
}

#[test]
fn dropping_an_uncollated_animation_recording_releases_each_owned_capture() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let start = Instant::now();
    let controller = AnimationController::new(Duration::from_secs(1));
    let _ = controller.repeat_forever(start, false);
    let bounds = rect(0., 0., 12., 3.);
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let child = tree.create_picture(picture(&controller), bounds);
    tree.set_root(root);
    tree.set_children(root, vec![child]);
    let baseline = renderer.owned_layer_image_count();

    for _ in 0..2 {
        let mut recording = Vec::new();
        for step in 0..3 {
            controller.tick(start + Duration::from_millis(step * 100));
            tree.update_picture(child, picture(&controller), bounds);
            let frame = record(&mut tree, &mut renderer, root, bounds);
            assert_eq!(frame.physical_size(), (12, 3));
            recording.push(frame);
            assert_eq!(
                renderer.owned_layer_image_count(),
                baseline + recording.len()
            );
        }
        // No collate or readback: teardown owns the only handles.
        drop(recording);
        assert_eq!(renderer.owned_layer_image_count(), baseline);
    }
    let last = record(&mut tree, &mut renderer, root, bounds);
    assert_eq!(renderer.owned_layer_image_count(), baseline + 1);
    assert_eq!(last.read_rgba8().unwrap().rgba8.len(), 12 * 3 * 4);
    drop(last);
    assert_eq!(renderer.owned_layer_image_count(), baseline);
}
