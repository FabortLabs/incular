//! Mounted desktop horizontal scrollbar pixels and pointer ownership.
#![cfg(all(target_os = "linux", feature = "vulkan"))]

use incular_config::{Axis, Constraints, EdgeInsets, TargetPlatform, TextDirection};
use incular_core::{Color, Offset, PointerPhase, Size, time::Instant};
use incular_runtime::Runtime;
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    CustomScrollView, Directionality, MediaQuery, MediaQueryData, PointerDeviceKind,
    RawPointerEvent, RepaintBoundary, ScrollBehavior, ScrollConfiguration, ScrollController,
    Sliver, SliverToBoxAdapter, Widget,
};
use std::time::Duration;

#[test]
fn horizontal_desktop_thumb_follows_direction_and_live_padding() {
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = match io.block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for horizontal scrollbar readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let controller = ScrollController::new();
    let viewport = Size::new(96., 80.);
    let constraints = Constraints::tight(viewport);
    let red = Widget::box_(Size::new(480., 80.), Color::rgba(255, 0, 0, 255));
    let sliver = Box::new(SliverToBoxAdapter::new(red)) as Box<dyn Sliver>;
    let view = CustomScrollView::new([sliver])
        .scroll_direction(Axis::Horizontal)
        .controller(controller.clone());
    let desktop = ScrollConfiguration::new(view)
        .behavior(ScrollBehavior::new().platform(TargetPlatform::Linux));
    let initial_padding = EdgeInsets {
        left: 8.,
        top: 4.,
        right: 12.,
        bottom: 6.,
    };
    let updated_padding = EdgeInsets {
        left: 12.,
        top: 7.,
        right: 8.,
        bottom: 9.,
    };
    let build = |padding, direction| {
        let media = MediaQueryData {
            viewport,
            safe_insets: padding,
            view_padding: padding,
            ..Default::default()
        };
        Widget::from(RepaintBoundary::new(Directionality::new(
            direction,
            MediaQuery::new(media, desktop.clone()),
        )))
    };
    let mut runtime = Runtime::new(build(initial_padding, TextDirection::Ltr)).unwrap();
    let origin = Instant::now();
    let time = |ms| origin + Duration::from_millis(ms);
    runtime.run_frame_at(constraints, time(0)).unwrap();
    assert!(controller.jump_to(96.));
    runtime.run_frame_at(constraints, time(1)).unwrap();
    runtime.run_frame_at(constraints, time(401)).unwrap();
    let root = runtime.tree().root().unwrap();

    let mut expect_thumb = |runtime: &mut Runtime, edge: usize, top: usize| {
        let scene = runtime
            .tree_mut()
            .record_repaint_boundary_for_image(root, 1.)
            .unwrap();
        let frame = renderer.capture_layer_image(&scene).unwrap();
        assert_eq!(frame.rgba8.len(), 96 * 80 * 4);
        for (i, actual) in frame.rgba8.as_chunks::<4>().0.iter().enumerate() {
            let (x, y) = (i % 96, i / 96);
            let expected = if (top..top + 6).contains(&y) {
                if x == edge || x == edge + 18 {
                    [242, 38, 38, 255]
                } else if x > edge && x < edge + 18 {
                    [228, 75, 75, 255]
                } else {
                    [255, 0, 0, 255]
                }
            } else {
                [255, 0, 0, 255]
            };
            assert_eq!(*actual, expected, "pixel ({x}, {y})");
        }
    };

    assert_eq!(controller.offset(), 96.);
    expect_thumb(&mut runtime, 22, 68);
    runtime
        .schedule_update(root, build(initial_padding, TextDirection::Rtl))
        .unwrap();
    runtime.run_frame_at(constraints, time(402)).unwrap();
    assert_eq!(controller.offset(), 96.);
    expect_thumb(&mut runtime, 51, 68);
    runtime
        .schedule_update(root, build(updated_padding, TextDirection::Rtl))
        .unwrap();
    runtime.run_frame_at(constraints, time(403)).unwrap();
    assert_eq!(controller.offset(), 96.);
    expect_thumb(&mut runtime, 55, 65);

    let drag_at = |runtime: &mut Runtime, y, active, start: u64| {
        for (phase, x, buttons, age) in [
            (PointerPhase::Down, 62., 1, 0),
            (PointerPhase::Move, 47.5, 1, 15),
            (PointerPhase::Up, 47.5, 0, 30),
        ] {
            let button = matches!(phase, PointerPhase::Down | PointerPhase::Up)
                .then_some(incular_core::PRIMARY_POINTER_BUTTON);
            runtime.handle_raw_pointer_event(
                RawPointerEvent::new(
                    7,
                    0,
                    PointerDeviceKind::Mouse,
                    buttons,
                    Offset::new(x, y),
                    phase,
                    time(start + age),
                )
                .with_button(button),
            );
            if phase == PointerPhase::Down {
                assert_eq!(runtime.tree().scrollbar_drag_diagnostics().active, active);
            }
            runtime
                .run_frame_at(constraints, time(start + age))
                .unwrap();
        }
    };
    drag_at(&mut runtime, 79., false, 420);
    assert_eq!(controller.offset(), 96.);
    drag_at(&mut runtime, 68., true, 470);
    assert!((controller.offset() - 192.).abs() < 0.0001);
    assert!(!runtime.tree().scrollbar_drag_diagnostics().active);
}
