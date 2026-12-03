//! WGPU capture of the solid-color counterparts to rendering/viewport_test.dart:2423,2452.
#![cfg(all(target_os = "linux", feature = "vulkan"))]

use std::time::Duration;

use incular_config::{Constraints, TextDirection};
use incular_core::{
    Color, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase, Size, time::Instant,
};
use incular_runtime::Runtime;
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    ColoredBox, Column, Directionality, ListView, Opacity, RawPointerEvent, RepaintBoundary,
    ScrollController, ScrollPhysics, SizedBox, Widget,
};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};
const BOUNDARY: &str = "shrink-wrap clip capture";

fn frame(runtime: &mut Runtime, time: Instant) -> bool {
    runtime
        .run_frame_at(Constraints::tight(VIEW), time)
        .unwrap()
        .1
        .requested_another_frame
}

fn check_pixels(renderer: &mut WgpuRenderer, runtime: &mut Runtime, upper: usize, bouncing: bool) {
    let tree = runtime.tree_mut();
    let boundary = tree.element_with_key(&BOUNDARY.into()).unwrap();
    let scene = tree
        .record_repaint_boundary_for_image(boundary, 1.)
        .unwrap();
    let image = renderer.capture_layer_image(&scene).unwrap();
    assert_eq!((image.width, image.height), (800, 600));
    for (index, rgba) in image.rgba8.chunks_exact(4).enumerate() {
        let (x, y) = (index % 800, index / 800);
        let tile_is_visible = if bouncing { y >= 200 } else { y < 240 };
        let expected = if y < 100 || (upper..upper + 100).contains(&y) {
            [0, 88, 128, 255]
        } else if y >= upper + 100 {
            [0, 0, 0, 255]
        } else if tile_is_visible {
            [28, 230, 71, 255]
        } else {
            [244, 67, 54, 255]
        };
        assert_eq!(
            rgba, &expected,
            "bottom={upper} bouncing={bouncing} ({x},{y})"
        );
    }
}

#[test]
fn the_shrink_wrap_clip_protects_both_translucent_siblings_at_every_pixel() {
    let executor = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = executor.block_on(WgpuRenderer::new_headless()).unwrap();
    for constrained in [false, true] {
        let controller = ScrollController::new();
        let view = ListView::new((0u64..10).map(|index| {
            Widget::box_(Size::new(800., 14.), Color::from_argb32(0xff1ce647)).with_key(index)
        }))
        .item_extent(14.)
        .shrink_wrap(true)
        .controller(controller.clone())
        .physics(ScrollPhysics::BOUNCING.always_scrollable());
        let view = Widget::from(ColoredBox::new(Color::from_argb32(0xfff44336), view));
        let viewport = if constrained {
            SizedBox::new().height(150.).child(view).into()
        } else {
            view
        };
        let sibling = || {
            Widget::from(Opacity::new(
                0.5,
                Widget::box_(Size::new(800., 100.), Color::from_argb32(0xff00b0ff)),
            ))
        };
        let boundary = Widget::from(RepaintBoundary::new(ColoredBox::new(
            Color::BLACK,
            Column::new([sibling(), viewport, sibling()]),
        )))
        .with_key(BOUNDARY);
        let mut runtime =
            Runtime::new(Directionality::new(TextDirection::Ltr, boundary).into()).unwrap();
        let now = Instant::now();
        let event = |runtime: &mut Runtime, phase, y, ms| {
            let _ = runtime.handle_raw_pointer_event(RawPointerEvent::new(
                1,
                0,
                PointerDeviceKind::Touch,
                if phase == PointerPhase::Up {
                    0
                } else {
                    PRIMARY_POINTER_BUTTON
                },
                Offset::new(400., y),
                phase,
                now + Duration::from_millis(ms),
            ));
        };
        let upper = if constrained { 250 } else { 240 };
        frame(&mut runtime, now);
        assert_eq!(controller.offset(), 0.);
        check_pixels(&mut renderer, &mut runtime, upper, false);
        event(&mut runtime, PointerPhase::Down, 107., 10);
        event(&mut runtime, PointerPhase::Move, 207., 26);
        frame(&mut runtime, now + Duration::from_millis(26));
        assert_eq!(controller.offset(), -100.);
        check_pixels(&mut renderer, &mut runtime, upper, true);
        event(&mut runtime, PointerPhase::Up, 207., 110);
        for tick in 0..150 {
            if !frame(&mut runtime, now + Duration::from_millis(110 + tick * 16))
                && controller.offset() == 0.
            {
                break;
            }
        }
        assert_eq!(controller.offset(), 0.);
        check_pixels(&mut renderer, &mut runtime, upper, false);
    }
}
