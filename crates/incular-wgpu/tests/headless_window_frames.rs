//! A headless renderer with a size draws full window frames into its own
//! target, through the same retained caches a window uses.
#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_platform::PhysicalSize;
use incular_rendering::{
    DisplayList, FollowerLayer, LayerAnchor, LayerLink, LayerTree, Morphology, MorphologyOp,
    PaintCommand,
};
use incular_wgpu::{CapturedFrame, FrameOutcome, FrameSkipReason, WgpuRenderer};

fn renderer(width: u32, height: u32) -> Option<WgpuRenderer> {
    match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(mut renderer) => {
            renderer.resize(PhysicalSize::new(width, height));
            Some(renderer)
        }
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No WGPU renderer for headless window frames: {error}");
            None
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    }
}

/// Renders `list` as the next window frame and reads it back.
fn frame(renderer: &mut WgpuRenderer, list: &DisplayList) -> CapturedFrame {
    renderer.request_capture();
    assert!(matches!(
        renderer.render(list, 1.).unwrap(),
        FrameOutcome::Presented(_)
    ));
    renderer.take_capture().expect("requested capture").unwrap()
}

fn pixel(frame: &CapturedFrame, x: u32, y: u32) -> [u8; 4] {
    let offset = ((y * frame.width + x) * 4) as usize;
    frame.rgba8[offset..offset + 4].try_into().unwrap()
}

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::from_origin_size(Offset::new(x, y), Size::new(width, height))
}

fn picture(tree: &mut LayerTree, rect: Rect, color: Color) -> incular_rendering::LayerId {
    let mut list = DisplayList::new();
    list.push(PaintCommand::Rect { rect, color });
    tree.create_picture(list, rect)
}

#[test]
fn a_sized_headless_renderer_presents_and_captures_frames() {
    let Some(mut renderer) = renderer(8, 4) else {
        return;
    };
    let mut list = DisplayList::new();
    list.push(PaintCommand::Rect {
        rect: rect(2., 0., 2., 4.),
        color: Color::WHITE,
    });
    let first = frame(&mut renderer, &list);
    assert_eq!((first.width, first.height), (8, 4));
    assert_eq!(pixel(&first, 1, 1), [0; 4]);
    assert_eq!(pixel(&first, 2, 1), [255; 4]);
    renderer.resize(PhysicalSize::new(0, 0));
    assert!(matches!(
        renderer.render(&list, 1.).unwrap(),
        FrameOutcome::Skipped(FrameSkipReason::UnconfiguredSurface)
    ));
}

#[test]
fn an_unchanged_effect_extent_does_not_reuse_a_follower_at_its_old_position() {
    let Some(mut renderer) = renderer(100, 60) else {
        return;
    };
    let area = rect(0., 0., 100., 60.);
    let tile = rect(0., 0., 10., 10.);
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let target_parent = tree.create_transform(Transform::translation(Offset::new(12., 17.)));
    let link = LayerLink::new();
    let target = tree.create_leader(link.clone(), tile.size);
    let group = tree.create_opacity(128. / 255.);
    let follower = tree.create_follower(FollowerLayer {
        link,
        show_when_unlinked: false,
        offset: Offset::ZERO,
        target_anchor: LayerAnchor::TOP_LEFT,
        follower_anchor: LayerAnchor::TOP_LEFT,
        size: tile.size,
    });
    let black = picture(&mut tree, area, Color::BLACK);
    let white = picture(&mut tree, tile, Color::WHITE);
    tree.set_children(target_parent, vec![target]);
    tree.set_children(follower, vec![white]);
    tree.set_children(group, vec![black, follower]);
    tree.set_children(root, vec![target_parent, group]);
    tree.set_root(root);

    let half_white = [255, 255, 255, 128];
    let half_black = [0, 0, 0, 128];
    let first = frame(&mut renderer, &tree.flatten());
    assert_eq!(
        (pixel(&first, 15, 20), pixel(&first, 65, 20)),
        (half_white, half_black)
    );
    let misses = renderer.counters().offscreen_group_cache_misses;
    let hits = renderer.counters().offscreen_group_cache_hits;
    assert_eq!(frame(&mut renderer, &tree.flatten()).rgba8, first.rgba8);
    assert_eq!(renderer.counters().offscreen_group_cache_misses, misses);
    assert_eq!(renderer.counters().offscreen_group_cache_hits, hits + 1);

    tree.update_transform(target_parent, Transform::translation(Offset::new(62., 17.)));
    let moved = frame(&mut renderer, &tree.flatten());
    assert_eq!(
        (pixel(&moved, 15, 20), pixel(&moved, 65, 20)),
        (half_black, half_white)
    );
    assert_eq!(renderer.counters().offscreen_group_cache_misses, misses + 1);
    assert_eq!(frame(&mut renderer, &tree.flatten()).rgba8, moved.rgba8);
    assert_eq!(renderer.counters().offscreen_group_cache_hits, hits + 2);
}

#[test]
fn morphology_caches_follow_the_content_of_a_same_size_crop() {
    let Some(mut renderer) = renderer(16, 16) else {
        return;
    };
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let shift = tree.create_transform(Transform::IDENTITY);
    let morphology = tree.create_morphology(Morphology::new(MorphologyOp::Dilate, 2., 2.));
    let square = picture(&mut tree, rect(3., 3., 4., 4.), Color::WHITE);
    tree.set_children(morphology, vec![square]);
    tree.set_children(shift, vec![morphology]);
    tree.set_children(root, vec![shift]);
    tree.set_root(root);

    let first = frame(&mut renderer, &tree.flatten());
    // The 4 px square dilates by 2 px on every side.
    assert_eq!(pixel(&first, 1, 5)[3], 255);
    assert_eq!(pixel(&first, 0, 5)[3], 0);
    let rendered = renderer.counters().effect_source_rerenders
        + renderer.counters().effect_source_cache_misses;
    assert_eq!(frame(&mut renderer, &tree.flatten()).rgba8, first.rgba8);
    assert_eq!(
        renderer.counters().effect_source_rerenders
            + renderer.counters().effect_source_cache_misses,
        rendered
    );

    // The same-size crop now holds content two pixels to the right.
    tree.update_transform(shift, Transform::translation(Offset::new(2., 0.)));
    let moved = frame(&mut renderer, &tree.flatten());
    assert_eq!(pixel(&moved, 1, 5)[3], 0);
    assert_eq!(pixel(&moved, 3, 5)[3], 255);
    assert_eq!(pixel(&moved, 10, 5)[3], 255);
    assert_eq!(pixel(&moved, 11, 5)[3], 0);
    assert_eq!(frame(&mut renderer, &tree.flatten()).rgba8, moved.rgba8);
}

#[test]
fn withdrawn_opacity_sources_leave_the_live_window_cache_on_the_next_render() {
    let Some(mut renderer) = renderer(16, 16) else {
        return;
    };
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let retiring = tree.create_opacity(128. / 255.);
    let other = tree.create_opacity(128. / 255.);
    let first = picture(&mut tree, rect(0., 0., 4., 4.), Color::WHITE);
    let second = picture(&mut tree, rect(8., 0., 4., 4.), Color::WHITE);
    // Overdraw forces actual source textures: single fills now bypass them.
    let under_first = picture(&mut tree, rect(0., 0., 4., 4.), Color::BLACK);
    let under_second = picture(&mut tree, rect(8., 0., 4., 4.), Color::BLACK);
    tree.set_children(retiring, vec![under_first, first]);
    tree.set_children(other, vec![under_second, second]);
    tree.set_children(root, vec![retiring, other]);
    tree.set_root(root);

    frame(&mut renderer, &tree.flatten());
    let both_bytes = renderer.counters().offscreen_cached_bytes;
    assert!(both_bytes > 0);
    let misses = renderer.counters().offscreen_group_cache_misses;

    // A new fractional opacity reuses the cached source.
    tree.update_opacity(retiring, 200. / 255.);
    let fractional = tree.flatten();
    assert!(fractional.retired_opacity_sources().is_empty());
    frame(&mut renderer, &fractional);
    assert_eq!(renderer.counters().offscreen_group_cache_misses, misses);
    assert_eq!(renderer.counters().offscreen_cached_bytes, both_bytes);

    // Fully opaque draws directly and retires the source.
    tree.update_opacity(retiring, 1.);
    frame(&mut renderer, &tree.flatten());
    let other_bytes = renderer.counters().offscreen_cached_bytes;
    assert!(other_bytes < both_bytes);

    tree.update_opacity(retiring, 200. / 255.);
    frame(&mut renderer, &tree.flatten());
    assert_eq!(renderer.counters().offscreen_group_cache_misses, misses + 1);
    assert_eq!(renderer.counters().offscreen_cached_bytes, both_bytes);

    tree.set_children(retiring, vec![]);
    let empty = tree.flatten();
    frame(&mut renderer, &empty);
    assert_eq!(renderer.counters().offscreen_cached_bytes, other_bytes);
    let evictions = renderer.counters().offscreen_texture_evictions;
    frame(&mut renderer, &empty);
    assert_eq!(renderer.counters().offscreen_texture_evictions, evictions);
}

/// A popup window shows one part of its owner's scene. Effect layers record
/// their bounds in scene coordinates, so moving the scene inside the window
/// must move them as well.
#[test]
fn a_window_onto_part_of_a_scene_shows_the_same_pixels_as_the_whole_scene() {
    use incular_rendering::{BlendMode, ColorFilter, DropShadowEffect, GaussianBlur};
    let (Some(mut whole), Some(mut part)) = (renderer(64, 64), renderer(40, 32)) else {
        return;
    };
    let corner = Offset::new(10., 24.);
    part.set_scene_origin(corner);
    let red = Color::rgba(200, 40, 30, 255);
    let blue = Color::rgba(20, 60, 220, 180);
    type Effect = fn(&mut LayerTree) -> incular_rendering::LayerId;
    let effects: [(&str, Effect); 9] = [
        ("none", |tree| tree.create_transform(Transform::IDENTITY)),
        ("opacity", |tree| tree.create_opacity(0.5)),
        ("blur", |tree| tree.create_blur(GaussianBlur::uniform(1.5))),
        ("shadow", |tree| {
            tree.create_drop_shadow(DropShadowEffect::asymmetric(
                Offset::new(0., 1.),
                1.5,
                1.5,
                Color::BLACK,
            ))
        }),
        ("morphology", |tree| {
            tree.create_morphology(Morphology::new(MorphologyOp::Dilate, 2., 1.))
        }),
        ("color filter", |tree| {
            tree.create_color_filter(ColorFilter::invert(1.))
        }),
        ("blend", |tree| tree.create_blend(BlendMode::Difference)),
        ("backdrop", |tree| {
            tree.create_backdrop_filter(GaussianBlur::uniform(1.5), BlendMode::SrcOver, true)
        }),
        ("rounded clip", |tree| {
            tree.create_clip_rrect(incular_rendering::RRect::uniform(
                rect(24., 34., 14., 9.),
                4.,
            ))
        }),
    ];
    for (name, effect) in effects {
        let mut tree = LayerTree::new();
        let root = tree.create_transform(Transform::IDENTITY);
        let base = picture(&mut tree, rect(18., 32., 16., 8.), red);
        let effect = effect(&mut tree);
        let placed = tree.create_transform(Transform::translation(Offset::new(4., 2.)));
        let content = picture(&mut tree, rect(18., 32., 18., 10.), blue);
        tree.set_children(placed, vec![content]);
        tree.set_children(effect, vec![placed]);
        tree.set_children(root, vec![base, effect]);
        tree.set_root(root);
        let list = tree.flatten();
        let scene = frame(&mut whole, &list);
        let window = frame(&mut part, &list);
        assert_ne!(pixel(&window, 20, 12), [0; 4], "{name}: nothing drawn");
        for y in 0..32 {
            for x in 0..40 {
                let (shown, wanted) = (pixel(&window, x, y), pixel(&scene, x + 10, y + 24));
                assert!(
                    shown.iter().zip(wanted).all(|(a, b)| a.abs_diff(b) <= 1),
                    "{name} at ({x}, {y}): {shown:?}, in the whole scene {wanted:?}"
                );
            }
        }
    }

    // The same scene from another corner is a new frame, not an unchanged one.
    let mut tree = LayerTree::new();
    let only = picture(&mut tree, rect(18., 32., 16., 8.), red);
    tree.set_root(only);
    let list = tree.flatten();
    assert_eq!(pixel(&frame(&mut part, &list), 8, 8), [200, 40, 30, 255]);
    part.set_scene_origin(Offset::ZERO);
    assert!(matches!(
        part.render(&list, 1.).unwrap(),
        FrameOutcome::Presented(_)
    ));
}
