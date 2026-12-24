//! A high-position viewport must retain every fixed row's true pixel edge.
#![cfg(all(target_os = "linux", feature = "vulkan"))]

use incular_config::{Axis, Constraints, TextDirection};
use incular_core::{Color, Size};
use incular_runtime::Runtime;
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    CustomScrollView, Directionality, RepaintBoundary, ScrollBehavior, ScrollConfiguration,
    ScrollController, Sliver, SliverFixedExtentList, Widget,
};

#[test]
fn deep_fixed_sliver_rows_paint_without_one_pixel_gaps_or_overlap() {
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = match io.block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for fixed-sliver seek: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let colors = [[255, 0, 0, 255], [0, 0, 255, 255]];
    for (axis, direction) in [
        (Axis::Vertical, TextDirection::Ltr),
        (Axis::Horizontal, TextDirection::Rtl),
    ] {
        let scroll = ScrollController::new();
        let rows = SliverFixedExtentList::new(4_000_000, 9., move |index| {
            let [r, g, b, a] = colors[index % 2];
            Widget::box_(axis.size(9., 80.), Color::rgba(r, g, b, a))
        });
        let view = CustomScrollView::new([Box::new(rows) as Box<dyn Sliver>])
            .scroll_direction(axis)
            .cache_extent(0.)
            .controller(scroll.clone());
        let neutral = ScrollConfiguration::new(view)
            .behavior(ScrollBehavior::new().scrollbars(false).overscroll(false));
        let mut runtime =
            Runtime::new(RepaintBoundary::new(Directionality::new(direction, neutral)).into())
                .unwrap();
        for (index, (main, position)) in [
            (96., 0_u32),
            (96., 16_777_214),
            (96., 16_777_216),
            (96., 30_000_012),
            (96., 30_000_014),
            (96., 0),
            (93., 30_000_004),
        ]
        .into_iter()
        .enumerate()
        {
            let viewport = axis.size(main, 80.);
            if index != 0 {
                assert!(scroll.jump_to(position as f32));
            }
            runtime.run_frame(Constraints::tight(viewport)).unwrap();
            let root = runtime.tree().root().unwrap();
            let scene = runtime
                .tree_mut()
                .record_repaint_boundary_for_image(root, 1.)
                .unwrap();
            let frame = renderer.capture_layer_image(&scene).unwrap();
            assert_eq!(Size::new(frame.width as f32, frame.height as f32), viewport);
            for (i, pixel) in frame.rgba8.as_chunks::<4>().0.iter().enumerate() {
                let (x, y) = (i as u32 % frame.width, i as u32 / frame.width);
                let local_scroll = if axis.is_horizontal() {
                    frame.width - 1 - x
                } else {
                    y
                };
                let expected = colors[(((position + local_scroll) / 9) % 2) as usize];
                assert_eq!(*pixel, expected, "{axis:?} at {position}: ({x}, {y})");
            }
        }
    }
}
