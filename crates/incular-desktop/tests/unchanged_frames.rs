//! A renderer asked to draw the scene its surface already shows settles the
//! frame as unchanged without drawing; anything that may have changed the
//! surface's pixels makes it present again.
#![cfg(target_os = "windows")]

use incular_config::TransparencyMode;
use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_platform::PhysicalSize;
use incular_rendering::{DisplayList, LayerTree, PaintCommand};
use incular_wgpu::{FrameOutcome, WgpuRenderer, WindowSurfaceTarget};
use std::sync::Arc;
use winit::{event_loop::EventLoop, platform::windows::EventLoopBuilderExtWindows, window::Window};

#[test]
#[ignore = "requires a native Windows GPU surface"]
#[allow(deprecated)]
fn identical_scenes_are_presented_once() {
    let events = EventLoop::builder().with_any_thread(true).build().unwrap();
    let window = events
        .create_window(
            Window::default_attributes()
                .with_visible(false)
                .with_inner_size(winit::dpi::PhysicalSize::new(64, 64)),
        )
        .unwrap();
    let mut renderer = pollster::block_on(WgpuRenderer::new(
        WindowSurfaceTarget::new(Arc::new(window)),
        PhysicalSize::new(64, 64),
        TransparencyMode::Opaque,
        Color::WHITE,
    ))
    .unwrap();
    let rect = Rect::from_origin_size(Offset::ZERO, Size::new(16., 16.));
    let mut content = DisplayList::new();
    content.push(PaintCommand::Rect {
        rect,
        color: Color::BLACK,
    });
    let mut tree = LayerTree::new();
    let picture = tree.create_picture(content, rect);
    let root = tree.create_transform(Transform::IDENTITY);
    tree.set_children(root, vec![picture]);
    tree.set_root(root);

    let presented = |outcome: FrameOutcome| matches!(outcome, FrameOutcome::Presented(_));
    let scene = tree.flatten();
    assert!(presented(renderer.render(&scene, 1.).unwrap()));
    // The same scene, re-flattened, at the same scale: nothing to draw.
    let again = tree.flatten();
    assert_eq!(
        renderer.render(&again, 1.).unwrap(),
        FrameOutcome::Unchanged
    );
    assert!(FrameOutcome::Unchanged.presented());
    assert_eq!(renderer.counters().frames, 1);
    // A different scale, a capture, a forgotten surface, a resize and a
    // changed scene each draw again.
    assert!(presented(renderer.render(&again, 2.).unwrap()));
    assert!(presented(renderer.render(&again, 1.).unwrap()));
    renderer.request_capture();
    assert!(presented(renderer.render(&again, 1.).unwrap()));
    assert!(renderer.take_capture().is_some());
    assert_eq!(
        renderer.render(&again, 1.).unwrap(),
        FrameOutcome::Unchanged
    );
    renderer.forget_presented_scene();
    assert!(presented(renderer.render(&again, 1.).unwrap()));
    renderer.resize(PhysicalSize::new(48, 48));
    assert!(presented(renderer.render(&again, 1.).unwrap()));
    tree.update_transform(root, Transform::translation(Offset::new(4., 0.)));
    assert!(presented(renderer.render(&tree.flatten(), 1.).unwrap()));
    // A scene edited after publication is never mistaken for the original.
    let mut edited = tree.flatten();
    edited.push(PaintCommand::Rect {
        rect,
        color: Color::WHITE,
    });
    assert!(presented(renderer.render(&edited, 1.).unwrap()));
    assert!(presented(renderer.render(&edited, 1.).unwrap()));
    assert_eq!(
        renderer.window_gpu_state().presentation().unchanged_frames,
        2
    );
}
