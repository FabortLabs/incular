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
        oracle.trim_idle();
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

fn stack_scene(path: &Arc<Path>, value: u8, shift: f32, effect: bool, count: usize) -> DisplayList {
    use incular_rendering::{GaussianBlur, LayerId, RRect, TileMode};
    let mut list = DisplayList::new();
    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(128., 128.));
    let paint = |r, g| PaintCommand::Rect {
        rect: bounds,
        color: Color::rgba(r, g, 91, 140),
    };
    if effect {
        list.push(PaintCommand::PushBlur {
            layer: LayerId::canvas_group(3),
            blur: GaussianBlur::uniform(1.5),
            profile: Default::default(),
            tile_mode: TileMode::Decal,
            sample_bounds: None,
            placement: None,
            generation: u64::from(value),
            bounds,
        });
    }
    let push = |fill_rule| PaintCommand::PushClipPath {
        path: path.clone(),
        fill_rule,
        coverage: ClipCoverage::HardEdge,
        isolation: None,
    };
    list.push(push(FillRule::NonZero));
    list.push(paint(value, 10));
    list.push(PaintCommand::PushClipRRect {
        rrect: RRect::uniform(bounds, 58.),
        coverage: ClipCoverage::HardEdge,
        isolation: None,
    });
    list.push(PaintCommand::PushTransform {
        transform: Transform::translation(Offset::new(shift, 4.)),
    });
    list.push(push(FillRule::EvenOdd));
    list.push(PaintCommand::PushClipRRect {
        rrect: RRect::uniform(
            Rect::from_origin_size(Offset::new(21.3, 21.6), Size::new(84., 83.)),
            33.,
        ),
        coverage: ClipCoverage::AntiAlias,
        isolation: None,
    });
    list.push(paint(70, value));
    list.push(PaintCommand::PopClip);
    list.push(PaintCommand::PopClip);
    list.push(PaintCommand::PopTransform);
    list.push(PaintCommand::PopClip);
    list.push(paint(value, 160));
    list.push(PaintCommand::PopClip);
    for i in 0..count {
        list.push(PaintCommand::PushTransform {
            transform: Transform::translation(Offset::new(-17.5 + i as f32, 1.)),
        });
        list.push(push(FillRule::NonZero));
        list.push(paint(value, 250));
        list.push(PaintCommand::PopClip);
        list.push(PaintCommand::PopTransform);
    }
    if effect {
        list.push(PaintCommand::PopEffect);
    }
    list
}

#[test]
fn nested_and_independent_stacks_restore_in_order_on_window_and_blur_source() {
    let (Some(mut gpu), Some(mut oracle)) = (renderer(), renderer()) else {
        return;
    };
    let path = complex_path();
    for effect in [false, true] {
        gpu.trim_idle();
        let mut last = None;
        for (i, expected) in [8, 5, 0, 0, 3, 0].into_iter().enumerate() {
            let list = stack_scene(
                &path,
                (i + 1) as u8 * 30,
                if i == 4 { 12. } else { 5.5 },
                effect,
                1,
            );
            let (pixels, draws) = render(&mut gpu, &list);
            oracle.trim_idle();
            let (reference, cold) = render(&mut oracle, &list);
            assert_eq!(cold, 8);
            assert!(reference == pixels && last.as_ref() != Some(&pixels));
            assert_eq!(draws, expected, "effect={effect}, frame={i}");
            last = Some(pixels);
        }
        let (count, bytes) = retained(&gpu);
        assert_eq!(count, 3);
        assert!(bytes >= count * u64::from(SIDE).pow(2));
        assert!(gpu.view_cache_usage().1 >= bytes);
        assert!(gpu.shared_context().trim_memory_pressure([&mut gpu]));
        assert_eq!(retained(&gpu), (0, 0));
        let list = stack_scene(&path, 180, 5.5, effect, 1);
        let (fresh, draws) = render(&mut gpu, &list);
        assert!(Some(fresh) == last && draws == 8);
    }
}

fn retained(gpu: &WgpuRenderer) -> (u64, u64) {
    gpu.memory_usage()
        .into_iter()
        .find(|e| e.name == "Cached clip stacks")
        .map_or((0, 0), |e| (e.count, e.bytes))
}

#[test]
fn cheap_and_highly_alternating_masks_keep_one_pass() {
    let Some(mut gpu) = renderer() else {
        return;
    };
    for (path, count, expected) in [
        (Arc::new(star(Offset::new(50., 50.))), 1, 8),
        (complex_path(), 16, 38),
    ] {
        for i in 1..=3 {
            let (_, draws) = render(&mut gpu, &stack_scene(&path, i * 10, 5.5, false, count));
            assert_eq!(draws, expected);
        }
    }
    assert_eq!(gpu.counters().clip_stack_extra_passes, 0);
    assert_eq!(gpu.counters().clip_stack_allocations, 0);
}

#[test]
fn scissor_resize_and_eviction_never_restore_other_coverage() {
    let (Some(mut gpu), Some(mut oracle)) = (renderer(), renderer()) else {
        return;
    };
    let path = complex_path();
    for x in 0..20 {
        let mut list = DisplayList::new();
        list.push(PaintCommand::PushClip {
            rect: Rect::from_origin_size(Offset::ZERO, Size::new(64. + x as f32, 128.)),
        });
        list.extend_from(&clipped(&path, 0., 100, true));
        list.push(PaintCommand::PopClip);
        let (expected, _) = render(&mut oracle, &list);
        for masks in [2, 1, 0] {
            let (pixels, draws) = render(&mut gpu, &list);
            assert!(pixels == expected);
            assert_eq!(draws, masks);
        }
    }
    assert_eq!(retained(&gpu).0, 16);
    gpu.resize(PhysicalSize::new(115, 109));
    assert_eq!(retained(&gpu), (0, 0));
    oracle.resize(PhysicalSize::new(115, 109));
    let list = clipped(&path, 0., 100, true);
    let (expected, _) = render(&mut oracle, &list);
    for masks in [2, 1, 0] {
        let (pixels, draws) = render(&mut gpu, &list);
        assert!(pixels == expected);
        assert_eq!(draws, masks);
    }
}

#[test]
fn destination_segments_load_the_same_open_mask() {
    use incular_rendering::{BlendMode, LayerId};
    let (Some(mut gpu), Some(mut oracle)) = (renderer(), renderer()) else {
        return;
    };
    let path = complex_path();
    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(128., 128.));
    for i in 1..=4u8 {
        let mut list = DisplayList::new();
        list.push(PaintCommand::PushClipPath {
            path: path.clone(),
            fill_rule: FillRule::EvenOdd,
            coverage: ClipCoverage::HardEdge,
            isolation: None,
        });
        list.push(PaintCommand::Rect {
            rect: bounds,
            color: Color::rgba(200, 180, i * 60, 255),
        });
        list.push(PaintCommand::PushBlend {
            layer: LayerId::canvas_group(1),
            mode: BlendMode::Multiply,
            generation: u64::from(i),
            bounds,
        });
        list.push(PaintCommand::Rect {
            rect: bounds,
            color: Color::rgba(190, i * 50, 255, 200),
        });
        list.push(PaintCommand::PopEffect);
        list.push(PaintCommand::Rect {
            rect: bounds,
            color: Color::rgba(90, 70, i * 40, 100),
        });
        list.push(PaintCommand::PopClip);
        let (pixels, draws) = render(&mut gpu, &list);
        oracle.trim_idle();
        let (expected, cold) = render(&mut oracle, &list);
        assert!(pixels == expected && cold > 0);
        if i > 1 {
            assert_eq!(draws, 0);
        }
    }
    assert!(gpu.counters().clip_stack_hits >= 3);
}

#[test]
fn capture_only_stacks_survive_another_tree_and_crop_without_sharing_color() {
    let (Some(mut gpu), Some(mut oracle)) = (renderer(), renderer()) else {
        return;
    };
    let path = complex_path();
    for (i, left) in [0., 0., 0., 3.25, 0.].into_iter().enumerate() {
        let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(128., 128.));
        let crop = Rect::from_origin_size(Offset::new(left, 0.), Size::new(119., 119.));
        let mut tree = LayerTree::new();
        let root = tree.create_transform(Transform::IDENTITY);
        let picture = tree.create_picture(stack_scene(&path, i as u8 * 50, 5.5, false, 1), bounds);
        tree.set_children(root, vec![picture]);
        tree.set_root(root);
        let scene = tree.record_offset_layer_for_image(root, crop, 1.).unwrap();
        let before = gpu.counters().stencil_mask_draws;
        let pixels = gpu.capture_layer_image(&scene).unwrap();
        oracle.trim_idle();
        let reference = oracle.capture_layer_image(&scene).unwrap();
        assert!(reference.rgba8 == pixels.rgba8);
        let warm = gpu.counters().stencil_mask_draws == before;
        assert_eq!(warm, i == 2 || i == 4);
    }
}
