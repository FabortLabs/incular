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

fn scene(clips: Clips, shared: &Arc<Path>, last_shift: f32) -> DisplayList {
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let mut children = Vec::new();
    for row in 0..ROWS {
        for column in 0..COLUMNS {
            let shift = if column == COLUMNS - 1 && row == ROWS - 1 {
                last_shift
            } else {
                0.
            };
            let origin = Offset::new(column as f32 * CELL + 1.7 + shift, row as f32 * CELL + 0.6);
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
    let path = Arc::new(star(Offset::ZERO));
    let (shared, shared_masks) = render(&mut gpu, &scene(Clips::Shared, &path, 0.));
    assert_eq!(
        shared_masks, 1,
        "store the combined mask without decrementing"
    );
    let (warm, warm_masks) = render(&mut gpu, &scene(Clips::Shared, &path, 0.));
    assert!(shared == warm && warm_masks == 0);
    // Moving only the last instance must invalidate the combined mask.
    let (moved, moved_masks) = render(&mut gpu, &scene(Clips::Shared, &path, 1.));
    assert!(moved != shared && moved_masks == 1);
    for (pixels, shift) in [(shared, 0.), (moved, 1.)] {
        let (world, world_masks) = render(&mut gpu, &scene(Clips::World, &path, shift));
        let clips = (ROWS * COLUMNS) as u64;
        assert_eq!(world_masks, 2 * clips, "world-space paths draw every mask");
        assert!(pixels == world, "shared masks changed pixels");
    }
}

fn complex_path() -> Arc<Path> {
    let mut path = Path::builder();
    for i in 0..512 {
        let angle = std::f32::consts::TAU * i as f32 / 512.;
        let radius = if i % 2 == 0 { 55. } else { 30. };
        let p = Offset::new(64. + radius * angle.cos(), 64. + radius * angle.sin());
        if i == 0 {
            path.move_to(p);
        } else {
            path.line_to(p);
        }
    }
    path.close();
    Arc::new(path.build())
}

fn clipped(path: &Arc<Path>, x: f32, value: u8, trailing: bool) -> DisplayList {
    let mut list = DisplayList::new();
    list.push(PaintCommand::PushTransform {
        transform: Transform::translation(Offset::new(x, 0.)),
    });
    list.push(PaintCommand::PushClipPath {
        path: path.clone(),
        fill_rule: FillRule::NonZero,
        coverage: ClipCoverage::HardEdge,
        isolation: None,
    });
    list.push(PaintCommand::Rect {
        rect: Rect::from_origin_size(Offset::ZERO, Size::new(128., 128.)),
        color: Color::rgba(value, 40, 120, 255),
    });
    list.push(PaintCommand::PopClip);
    list.push(PaintCommand::PopTransform);
    if trailing {
        list.push(PaintCommand::Rect {
            rect: Rect::from_origin_size(Offset::new(52., 52.), Size::new(24., 24.)),
            color: Color::rgba(value, 40, 120, 255),
        });
    }
    list
}

#[test]
fn unchanged_complex_mask_keeps_coverage_but_not_content() {
    let (Some(mut gpu), Some(mut oracle)) = (renderer(), renderer()) else {
        return;
    };
    let path = complex_path();
    let (initial, cold) = render(&mut gpu, &clipped(&path, 0., 0, false));
    let mut warm = 0;
    for i in 1..=16 {
        let list = clipped(&path, 0., i * 12, false);
        let (pixels, draws) = render(&mut gpu, &list);
        warm += draws;
        // An opaque repaint inside the solid center forces the ordinary
        // increment/decrement path without changing a pixel.
        let (expected, reference_draws) = render(&mut oracle, &clipped(&path, 0., i * 12, true));
        assert_eq!(reference_draws, 2);
        assert!(pixels != initial && pixels == expected);
    }
    eprintln!("mask draws: cold {cold}, 16 warm frames {warm}");
    assert_eq!((cold, warm), (1, 0));
    for (x, trailing, expected_draws) in [
        (5.25, false, 1),
        (5.25, true, 2),
        (5.25, false, 1),
        (5.25, false, 0),
    ] {
        let list = clipped(&path, x, 200, trailing);
        let (pixels, draws) = render(&mut gpu, &list);
        oracle.trim_idle();
        assert!(pixels == render(&mut oracle, &list).0);
        assert_eq!(draws, expected_draws);
    }
    gpu.resize(PhysicalSize::new(112, 112));
    oracle.resize(PhysicalSize::new(112, 112));
    let list = clipped(&path, 5.25, 200, false);
    let (pixels, draws) = render(&mut gpu, &list);
    assert_eq!(draws, 1);
    assert!(pixels == render(&mut oracle, &list).0);
}

#[test]
fn coverage_follows_the_window_attachment_and_parent_scissor() {
    let Some(mut a) = renderer() else { return };
    let mut b =
        pollster::block_on(WgpuRenderer::new_headless_with_shared(a.shared_context())).unwrap();
    b.resize(PhysicalSize::new(SIDE, SIDE));
    let path = complex_path();
    let full = clipped(&path, 0., 180, false);
    let mut left = DisplayList::new();
    left.push(PaintCommand::PushClip {
        rect: Rect::from_origin_size(Offset::ZERO, Size::new(64., 128.)),
    });
    left.extend_from(&full);
    left.push(PaintCommand::PopClip);
    let (half, draws) = render(&mut a, &left);
    assert_eq!(draws, 1);
    let (whole, draws) = render(&mut b, &full);
    assert!(whole != half && draws == 1);
    let (repainted, draws) = render(&mut a, &full);
    assert!(
        repainted == whole && draws == 1,
        "expanded scissor must fill the right half"
    );
    a.trim_idle();
    let (empty, draws) = render(&mut b, &DisplayList::new());
    assert!(empty != whole && draws == 0);
    let (warm, draws) = render(&mut b, &full);
    assert!(warm == whole && draws == 0);
    let (fresh, draws) = render(&mut a, &full);
    assert!(fresh == whole && draws == 1);
}
