//! The offscreen cache budget grows while a scene keeps re-rendering what it
//! just evicted, so the scene stops thrashing with its pixels unchanged, and
//! it steps back down once the screen has been calm for a while.
#![cfg(target_os = "windows")]

use incular_config::TransparencyMode;
use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_platform::PhysicalSize;
use incular_rendering::{DisplayList, LayerTree, PaintCommand};
use incular_wgpu::{WgpuRenderer, WindowSurfaceTarget};
use std::sync::Arc;
use winit::{event_loop::EventLoop, platform::windows::EventLoopBuilderExtWindows, window::Window};

const WIDTH: u32 = 1024;
const HEIGHT: u32 = 768;
/// Each group caches about 2.8 MB, so the whole scene needs about 84 MB:
/// more than the 64 MB the budget starts with.
const GROUPS: usize = 30;

/// Opacity groups whose overlapping children keep them from folding into
/// their content, so every group renders into a retained offscreen texture.
fn busy_scene() -> DisplayList {
    let bounds = Rect::from_origin_size(Offset::new(8., 8.), Size::new(1000., 700.));
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let mut groups = Vec::with_capacity(GROUPS);
    for index in 0..GROUPS {
        let mut content = DisplayList::new();
        content.push(PaintCommand::Rect {
            rect: bounds,
            color: Color::rgba(index as u8 * 8, 40, 200, 255),
        });
        content.push(PaintCommand::Rect {
            rect: Rect::from_origin_size(
                bounds.origin + Offset::new(index as f32 * 20., 0.),
                Size::new(200., 700.),
            ),
            color: Color::rgba(250, 200, index as u8 * 8, 255),
        });
        let opacity = tree.create_opacity(0.9);
        let picture = tree.create_picture(content, bounds);
        tree.set_children(opacity, vec![picture]);
        groups.push(opacity);
    }
    tree.set_children(root, groups);
    tree.set_root(root);
    tree.flatten()
}

fn calm_scene() -> DisplayList {
    let mut list = DisplayList::new();
    list.push(PaintCommand::Rect {
        rect: Rect::from_origin_size(Offset::ZERO, Size::new(16., 16.)),
        color: Color::BLACK,
    });
    list
}

#[test]
#[ignore = "requires a native Windows GPU surface"]
#[allow(deprecated)]
fn a_thrashing_scene_grows_the_budget_until_it_fits_then_calm_shrinks_it() {
    let events = EventLoop::builder().with_any_thread(true).build().unwrap();
    let window = events
        .create_window(
            Window::default_attributes()
                .with_visible(false)
                .with_inner_size(winit::dpi::PhysicalSize::new(WIDTH, HEIGHT)),
        )
        .unwrap();
    let mut renderer = pollster::block_on(WgpuRenderer::new(
        WindowSurfaceTarget::new(Arc::new(window)),
        PhysicalSize::new(WIDTH, HEIGHT),
        TransparencyMode::Opaque,
        Color::WHITE,
    ))
    .unwrap();
    // The documented starting budget; the counter reports it after a frame.
    let base = 64 * 1024 * 1024;

    let busy = busy_scene();
    let frame = |renderer: &mut WgpuRenderer, list: &DisplayList| {
        // The same scene again would settle as unchanged without drawing.
        renderer.forget_presented_scene();
        renderer.render(list, 1.).unwrap();
    };
    renderer.request_capture();
    frame(&mut renderer, &busy);
    let first = renderer.take_capture().unwrap().unwrap();
    for _ in 0..20 {
        frame(&mut renderer, &busy);
    }
    let settled = renderer.counters();
    for _ in 0..10 {
        frame(&mut renderer, &busy);
    }
    renderer.request_capture();
    frame(&mut renderer, &busy);
    let last = renderer.take_capture().unwrap().unwrap();
    let busy_end = renderer.counters();

    assert!(
        busy_end.offscreen_budget_growths > 0,
        "re-rendering just-evicted groups must grow the budget"
    );
    assert!(busy_end.offscreen_cache_budget_bytes > base);
    assert!(busy_end.offscreen_cache_budget_bytes <= 4 * base);
    assert_eq!(
        busy_end.offscreen_texture_evictions, settled.offscreen_texture_evictions,
        "once the budget fits the scene, nothing is evicted"
    );
    assert!(
        busy_end.offscreen_group_cache_hits - settled.offscreen_group_cache_hits
            >= 11 * GROUPS as u64,
        "the settled scene reuses every cached group"
    );
    assert!(first.rgba8 == last.rgba8, "eviction never changes pixels");

    let calm = calm_scene();
    for _ in 0..610 {
        frame(&mut renderer, &calm);
    }
    let calmed = renderer.counters().offscreen_cache_budget_bytes;
    assert!(
        calmed < busy_end.offscreen_cache_budget_bytes && calmed >= base,
        "a calm screen steps the budget back toward the base: {calmed} of {}",
        busy_end.offscreen_cache_budget_bytes
    );
}
