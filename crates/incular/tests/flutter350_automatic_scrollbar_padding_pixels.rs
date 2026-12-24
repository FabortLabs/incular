//! Verify default desktop scrollbars honor the nearest live media padding.
#![cfg(all(target_os = "linux", feature = "vulkan"))]

use incular_config::{Constraints, EdgeInsets, TargetPlatform, TextDirection};
use incular_core::{Color, Size, time::Instant};
use incular_runtime::Runtime;
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    CustomScrollView, Directionality, MediaQuery, MediaQueryData, RepaintBoundary, ScrollBehavior,
    ScrollConfiguration, ScrollController, Sliver, SliverToBoxAdapter, Widget,
};
use std::time::Duration;

#[test]
fn automatic_scrollbar_respects_nearest_media_padding() {
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = match io.block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for padded scrollbar readback: {error}");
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
    let size = Size::new(80., 96.);
    let padding = EdgeInsets {
        left: 4.,
        top: 8.,
        right: 6.,
        bottom: 12.,
    };
    let build = |padding, direction| {
        let media = MediaQueryData {
            viewport: size,
            safe_insets: padding,
            view_padding: padding,
            ..MediaQueryData::default()
        };
        Widget::from(RepaintBoundary::new(Directionality::new(
            direction,
            MediaQuery::new(media, desktop.clone()),
        )))
    };
    let mut runtime = Runtime::new(build(padding, TextDirection::Ltr)).unwrap();
    let origin = Instant::now();
    runtime
        .run_frame_at(Constraints::tight(size), origin)
        .unwrap();
    assert!(scroll.jump_to(192.));
    for elapsed in [1, 401] {
        runtime
            .run_frame_at(
                Constraints::tight(size),
                origin + Duration::from_millis(elapsed),
            )
            .unwrap();
    }
    assert_eq!(scroll.offset(), 192.);
    let mut expect_thumb = |runtime: &mut Runtime, left, top| {
        let root = runtime.tree().root().unwrap();
        let scene = runtime
            .tree_mut()
            .record_repaint_boundary_for_image(root, 1.)
            .unwrap();
        let frame = renderer.capture_layer_image(&scene).unwrap();
        for (i, actual) in frame.rgba8.as_chunks::<4>().0.iter().enumerate() {
            let (x, y) = (i % 80, i / 80);
            let expected = if (left..left + 6).contains(&x) && (top..top + 18).contains(&y) {
                [228, 75, 75, 255]
            } else {
                [255, 0, 0, 255]
            };
            assert_eq!(*actual, expected, "pixel ({x}, {y})");
        }
    };
    expect_thumb(&mut runtime, 68, 37);

    let root = runtime.tree().root().unwrap();
    let next = EdgeInsets {
        left: 7.,
        top: 12.,
        right: 2.,
        bottom: 8.,
    };
    runtime
        .schedule_update(root, build(next, TextDirection::Rtl))
        .unwrap();
    runtime
        .run_frame_at(
            Constraints::tight(size),
            origin + Duration::from_millis(402),
        )
        .unwrap();
    assert_eq!(scroll.offset(), 192.);
    expect_thumb(&mut runtime, 7, 41);
}
