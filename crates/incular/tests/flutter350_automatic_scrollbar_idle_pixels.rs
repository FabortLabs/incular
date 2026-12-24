//! Verify the desktop scrollbar adds no idle border before user movement.
#![cfg(all(target_os = "linux", feature = "vulkan"))]

use std::time::Duration;

use incular_config::{Constraints, TargetPlatform, TextDirection};
use incular_core::{Color, Size, time::Instant};
use incular_runtime::Runtime;
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    CustomScrollView, Directionality, RepaintBoundary, ScrollBehavior, ScrollConfiguration,
    ScrollController, Sliver, SliverToBoxAdapter, Widget,
};

#[test]
fn desktop_automatic_scrollbar_paints_no_ink_before_scrolling() {
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = match io.block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for desktop scrollbar readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let scroll = ScrollController::new();
    let red = Widget::box_(Size::new(80., 480.), Color::rgba(255, 0, 0, 255));
    let sliver = Box::new(SliverToBoxAdapter::new(red)) as Box<dyn Sliver>;
    let view = CustomScrollView::new([sliver]).controller(scroll.clone());
    let desktop = ScrollConfiguration::new(view)
        .behavior(ScrollBehavior::new().platform(TargetPlatform::Linux));
    let build = |direction| {
        Widget::from(RepaintBoundary::new(Directionality::new(
            direction,
            desktop.clone(),
        )))
    };
    let mut runtime = Runtime::new(build(TextDirection::Ltr)).unwrap();
    let origin = Instant::now();
    let mut sample = |runtime: &mut Runtime, ms| {
        runtime
            .run_frame_at(
                Constraints::tight(Size::new(80., 96.)),
                origin + Duration::from_millis(ms),
            )
            .unwrap();
        let root = runtime.tree().root().unwrap();
        let scene = runtime
            .tree_mut()
            .record_repaint_boundary_for_image(root, 1.)
            .unwrap();
        let frame = renderer.capture_layer_image(&scene).unwrap();
        frame.rgba8
    };
    let changed = |bytes: &[u8]| {
        bytes
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|&pixel| *pixel != [255, 0, 0, 255])
            .count()
    };
    for ms in [0, 16, 216, 716] {
        assert_eq!(
            changed(&sample(&mut runtime, ms)),
            0,
            "idle frame at {ms}ms"
        );
        assert_eq!(scroll.offset(), 0.);
    }
    assert!(scroll.jump_to(20.));
    sample(&mut runtime, 717);
    let assert_thumb = |active: Vec<u8>, left| {
        for (i, pixel) in active.as_chunks::<4>().0.iter().enumerate() {
            let (x, y) = (i % 80, i / 80);
            let in_thumb = if left { x < 6 } else { x >= 74 };
            let expected = match (in_thumb, y) {
                (true, 4..=22) => [228, 75, 75, 255],
                (true, 23) => [250, 15, 15, 255],
                _ => [255, 0, 0, 255],
            };
            assert_eq!(*pixel, expected, "square thumb left={left} at ({x}, {y})");
        }
    };
    assert_thumb(sample(&mut runtime, 1117), false);
    let root = runtime.tree().root().unwrap();
    runtime
        .schedule_update(root, build(TextDirection::Rtl))
        .unwrap();
    assert_thumb(sample(&mut runtime, 1118), true);
    assert_eq!(scroll.offset(), 20.);
    assert_eq!(changed(&sample(&mut runtime, 3517)), 0);
}
