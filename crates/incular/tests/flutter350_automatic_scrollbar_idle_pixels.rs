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
    let mut runtime =
        Runtime::new(RepaintBoundary::new(Directionality::new(TextDirection::Ltr, desktop)).into())
            .unwrap();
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
            .chunks_exact(4)
            .filter(|&pixel| pixel != [255, 0, 0, 255])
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
    let active = sample(&mut runtime, 1117);
    for (i, pixel) in active.chunks_exact(4).enumerate() {
        let (x, y) = (i % 80, i / 80);
        let expected = match (x, y) {
            (74..=79, 4..=22) => [228, 75, 75, 255],
            (74..=79, 23) => [250, 15, 15, 255],
            _ => [255, 0, 0, 255],
        };
        assert_eq!(pixel, expected, "square thumb at ({x}, {y})");
    }
    assert_eq!(scroll.offset(), 20.);
    assert_eq!(changed(&sample(&mut runtime, 3517)), 0);
}
