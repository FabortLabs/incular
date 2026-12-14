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

/// Run on a desktop with DX12 and DWM, with WGPU_BACKEND=dx12. This
/// exercises the public host entry and requires a real native delegation:
/// returning the portable animation is not a passing test.
#[test]
#[ignore = "requires a Windows desktop with DX12 and DirectComposition"]
#[allow(deprecated)]
fn native_animation_host_delegates_and_restores_primary() {
    use incular_core::time::{Duration, Instant};
    use incular_host::{HostSurface, PresentOutcome, create_renderer};
    use incular_platform::WindowMetrics;
    use incular_rendering::SlotTiming;
    use incular_runtime::Application;
    use incular_widgets::Widget;
    use winit::platform::windows::WindowAttributesExtWindows;

    let events = EventLoop::builder().with_any_thread(true).build().unwrap();
    let size = PhysicalSize::new(64, 64);
    let mut app =
        Application::new(|_| Widget::box_(Size::new(64., 64.), Color::TRANSPARENT)).unwrap();
    let id = app.primary_window();
    let make_surface = |shared, opt_in: bool, alpha: TransparencyMode, clear: Color| {
        let window = events
            .create_window(
                Window::default_attributes()
                    .with_visible(false)
                    .with_no_redirection_bitmap(alpha == TransparencyMode::Transparent)
                    .with_transparent(alpha == TransparencyMode::Transparent)
                    .with_inner_size(winit::dpi::PhysicalSize::new(64, 64)),
            )
            .unwrap();
        let target = WindowSurfaceTarget::new(Arc::new(window));
        let target = if opt_in {
            target.with_native_animation()
        } else {
            target
        };
        let (renderer, _) =
            pollster::block_on(create_renderer(shared, target, size, alpha, clear)).unwrap();
        HostSurface::new(id, renderer, WindowMetrics::new(size, 1.))
    };
    let mut surface = make_surface(
        None,
        true,
        TransparencyMode::Transparent,
        Color::TRANSPARENT,
    );
    let rect = Rect::from_origin_size(Offset::new(4., 4.), Size::new(8., 8.));
    let mut source = DisplayList::new();
    source.push(PaintCommand::Rect {
        rect,
        color: Color::BLACK,
    });
    let mut tree = LayerTree::new();
    let picture = tree.create_picture(source, rect);
    let movement = tree.create_transform(Transform::IDENTITY);
    tree.set_children(movement, vec![picture]);
    tree.set_root(movement);
    assert!(matches!(
        surface.present(&mut app, tree.flatten()),
        PresentOutcome::Presented { .. }
    ));

    // Future start keeps the authoritative capture deterministic even if
    // the machine is busy compiling pipelines.
    let timing = SlotTiming::linear(
        Instant::now() + Duration::from_secs(60),
        Duration::from_secs(2),
    );
    assert!(tree.animate_transform(
        movement,
        Transform::translation(Offset::new(16., 0.)),
        timing
    ));
    let scene = tree.flatten();
    assert!(matches!(
        surface.present(&mut app, scene.clone()),
        PresentOutcome::Presented { .. }
    ));
    assert!(surface.renderer().native_animation_delegated());
    let frames = surface.renderer().counters().frames;
    for _ in 0..32 {
        assert!(matches!(
            surface.present(&mut app, scene.clone()),
            PresentOutcome::Unchanged
        ));
    }
    assert_eq!(surface.renderer().counters().frames, frames);
    {
        let mut gpu = surface.renderer();
        gpu.request_capture();
        gpu.render(&scene, 1.).unwrap();
        assert!(!gpu.native_animation_delegated());
        let capture = gpu.take_capture().unwrap().unwrap();
        assert_eq!(capture.rgba8[(64 * 6 + 6) * 4 + 3], 255);
        assert_eq!(capture.rgba8[(64 * 6 + 22) * 4 + 3], 0);
    }

    let fade = tree.create_opacity(0.25);
    tree.set_children(movement, Vec::new());
    tree.set_children(fade, vec![picture]);
    tree.set_root(fade);
    let _ = tree.flatten();
    assert!(tree.animate_opacity(
        fade,
        0.75,
        SlotTiming::linear(Instant::now(), Duration::from_secs(5))
    ));
    assert!(matches!(
        surface.present(&mut app, tree.flatten()),
        PresentOutcome::Presented { .. }
    ));
    assert!(surface.renderer().native_animation_delegated());
    surface.resize(PhysicalSize::new(48, 48), 1.);
    assert!(matches!(
        surface.present(&mut app, DisplayList::new()),
        PresentOutcome::Presented { .. }
    ));
    assert!(!surface.renderer().native_animation_delegated());

    let shared = surface.renderer().shared_context();
    for (opt_in, alpha, clear) in [
        (false, TransparencyMode::Transparent, Color::TRANSPARENT),
        (true, TransparencyMode::Opaque, Color::TRANSPARENT),
        (true, TransparencyMode::Transparent, Color::WHITE),
    ] {
        let mut fallback = make_surface(Some(shared.clone()), opt_in, alpha, clear);
        assert!(matches!(
            fallback.present(&mut app, scene.clone()),
            PresentOutcome::Presented { .. }
        ));
        assert!(!fallback.renderer().native_animation_delegated());
    }
}
