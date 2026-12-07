//! Sibling path clips of one shape share their stencil mask draws. A grid
//! of translated star clips must draw exactly the pixels it draws when every
//! path is already placed in world space, where no two clips share a mesh
//! and every mask is drawn on its own.
#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_platform::PhysicalSize;
use incular_rendering::{ClipCoverage, DisplayList, FillRule, LayerTree, PaintCommand, Path};
use incular_wgpu::{FrameOutcome, WgpuRenderer};
use std::sync::Arc;

const COLUMNS: usize = 8;
const ROWS: usize = 6;
const CELL: f32 = 15.7;
const SIDE: u32 = 128;

fn renderer() -> Option<WgpuRenderer> {
    match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(mut renderer) => {
            renderer.resize(PhysicalSize::new(SIDE, SIDE));
            Some(renderer)
        }
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for sibling path clips: {error}");
            None
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    }
}

fn star(origin: Offset) -> Path {
    let mut builder = Path::builder();
    let center = CELL / 2.;
    for point in 0..10_u8 {
        let radius = if point.is_multiple_of(2) {
            CELL * 0.4
        } else {
            CELL / 6.
        };
        let angle = std::f32::consts::PI * point as f32 / 5. - std::f32::consts::FRAC_PI_2;
        let at = origin + Offset::new(center + radius * angle.cos(), center + radius * angle.sin());
        if point == 0 {
            builder.move_to(at);
        } else {
            builder.line_to(at);
        }
    }
    builder.close();
    builder.build()
}

#[derive(Clone, Copy, PartialEq)]
enum Clips {
    /// One shared path, each clip placed by its own translation.
    Shared,
    /// Each path built at its world position under no transform.
    World,
}

fn scene(clips: Clips) -> DisplayList {
    let shared = Arc::new(star(Offset::ZERO));
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let mut children = Vec::new();
    for row in 0..ROWS {
        for column in 0..COLUMNS {
            let origin = Offset::new(column as f32 * CELL + 1.7, row as f32 * CELL + 0.6);
            let (offset, path) = match clips {
                Clips::Shared => (origin, shared.clone()),
                Clips::World => (Offset::ZERO, Arc::new(star(origin))),
            };
            let placed = tree.create_transform(Transform::translation(offset));
            let clip = tree.create_clip_path_with_coverage(
                path,
                FillRule::NonZero,
                ClipCoverage::HardEdge,
            );
            let at = if clips == Clips::World {
                origin
            } else {
                Offset::ZERO
            };
            // Wider than its cell, so a mask that leaked into a neighbour
            // would let this colour through there.
            let bounds = Rect::from_origin_size(
                at - Offset::new(CELL, CELL),
                Size::new(CELL * 3., CELL * 3.),
            );
            let mut content = DisplayList::new();
            content.push(PaintCommand::Rect {
                rect: bounds,
                color: Color::rgba((column * 30) as u8, (row * 40) as u8, 200, 255),
            });
            let picture = tree.create_picture(content, bounds);
            tree.set_children(clip, vec![picture]);
            tree.set_children(placed, vec![clip]);
            children.push(placed);
        }
    }
    tree.set_children(root, children);
    tree.set_root(root);
    tree.flatten()
}

fn render(gpu: &mut WgpuRenderer, list: &DisplayList) -> (Vec<u8>, u64) {
    let before = gpu.counters().stencil_mask_draws;
    gpu.request_capture();
    assert!(matches!(
        gpu.render(list, 1.).unwrap(),
        FrameOutcome::Presented(_)
    ));
    let pixels = gpu
        .take_capture()
        .expect("requested capture")
        .unwrap()
        .rgba8;
    (pixels, gpu.counters().stencil_mask_draws - before)
}

#[test]
fn sibling_clips_of_one_shape_share_mask_draws_and_keep_their_pixels() {
    let Some(mut gpu) = renderer() else {
        return;
    };
    let (shared, shared_masks) = render(&mut gpu, &scene(Clips::Shared));
    let (world, world_masks) = render(&mut gpu, &scene(Clips::World));
    let clips = (ROWS * COLUMNS) as u64;
    assert_eq!(world_masks, 2 * clips, "world-space paths draw every mask");
    assert_eq!(shared_masks, 2, "one increment and one decrement");
    assert!(shared == world, "shared masks changed pixels");
}
