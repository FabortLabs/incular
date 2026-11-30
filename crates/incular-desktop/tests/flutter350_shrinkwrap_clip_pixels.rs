//! Paint the mounted shrink-wrapping viewport with wgpu in every scroll phase.
#![cfg(target_os = "linux")]

use std::{path::Path, time::Duration};

use incular_config::Constraints;
use incular_core::{
    Color, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase, Size, time::Instant,
};
use incular_runtime::Runtime;
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    ColoredBox, Column, Directionality, ListView, Opacity, RawPointerEvent, RepaintBoundary,
    ScrollController, ScrollPhysics, SizedBox, TextDirection, Widget,
};

const FRAME: Size = Size {
    width: 800.,
    height: 600.,
};
const BOUNDARY: &str = "shrinkwrap-raster";
const CYAN: Color = Color::from_argb32(0xff00b0ff);
const RED: Color = Color::from_argb32(0xfff44336);
const YELLOW: Color = Color::from_argb32(0xffffcc00);
const PURPLE: Color = Color::from_argb32(0xff6600cc);

fn capture(renderer: &mut WgpuRenderer, runtime: &mut Runtime) -> Vec<u8> {
    let boundary = runtime.tree().element_with_key(&BOUNDARY.into()).unwrap();
    let command = runtime
        .tree_mut()
        .record_repaint_boundary_for_image(boundary, 1.)
        .unwrap();
    let capture = renderer.capture_layer_image(&command).unwrap();
    assert_eq!((capture.width, capture.height), (800, 600));
    capture.rgba8
}

fn compare(reference_dir: Option<&Path>, name: &str, stage: &str, pixels: &[u8]) {
    let Some(reference_dir) = reference_dir else {
        return;
    };
    let reference = std::fs::read(reference_dir.join(format!("{name}-{stage}.rgba"))).unwrap();
    assert_eq!(reference.len(), pixels.len());
    for (index, (want, have)) in reference
        .chunks_exact(4)
        .zip(pixels.chunks_exact(4))
        .enumerate()
    {
        assert_eq!(
            have,
            want,
            "{name}/{stage} ({}, {}): Flutter {want:?}, wgpu {have:?}",
            index % 800,
            index / 800
        );
    }
}

#[test]
fn clipped_overscrolled_content_does_not_paint_through_translucent_siblings() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No wgpu adapter for shrink-wrap clip: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu adapter unavailable: {error}"),
    };
    let reference_dir =
        std::env::var_os("INCULAR_VIEWPORT_CAPTURE_DIR").map(std::path::PathBuf::from);
    for constrained in [false, true] {
        let name = if constrained {
            "constrained"
        } else {
            "unbounded"
        };
        let controller = ScrollController::new();
        let viewport = ListView::new((0..10).map(|index| {
            Widget::box_(
                Size::new(800., 14.),
                if index % 2 == 0 { YELLOW } else { PURPLE },
            )
        }))
        .shrink_wrap(true)
        .item_extent(14.)
        .physics(ScrollPhysics::BOUNCING.always_scrollable())
        .controller(controller.clone());
        let background = ColoredBox::new(RED, viewport);
        let view = if constrained {
            SizedBox::new().height(150.).child(background).into()
        } else {
            Widget::from(background)
        };
        let sibling = || Widget::from(Opacity::new(0.5, Widget::box_(Size::new(800., 100.), CYAN)));
        let root = Widget::from(RepaintBoundary::new(ColoredBox::new(
            Color::BLACK,
            Directionality::new(
                TextDirection::Ltr,
                Column::new([sibling(), view, sibling()]),
            ),
        )))
        .with_key(BOUNDARY);
        let mut runtime = Runtime::new(root).unwrap();
        let extent = Constraints::tight(FRAME);
        let now = Instant::now();
        runtime.run_frame_at(extent, now).unwrap();
        assert_eq!(controller.offset(), 0.);
        let initial = capture(&mut renderer, &mut runtime);
        compare(reference_dir.as_deref(), name, "initial", &initial);

        let send = |runtime: &mut Runtime, phase, y, ms| {
            let buttons = if phase == PointerPhase::Up {
                0
            } else {
                PRIMARY_POINTER_BUTTON
            };
            let _ = runtime.handle_raw_pointer_event(RawPointerEvent::new(
                1,
                0,
                PointerDeviceKind::Touch,
                buttons,
                Offset::new(400., y),
                phase,
                now + Duration::from_millis(ms),
            ));
        };
        send(&mut runtime, PointerPhase::Down, 107., 10);
        send(&mut runtime, PointerPhase::Move, 207., 26);
        runtime
            .run_frame_at(extent, now + Duration::from_millis(26))
            .unwrap();
        assert_eq!(controller.offset(), -100.);
        let held = capture(&mut renderer, &mut runtime);
        compare(reference_dir.as_deref(), name, "held", &held);
        let pixel = |y: usize| {
            let i = (y * 800 + 500) * 4;
            <[u8; 4]>::try_from(&held[i..i + 4]).unwrap()
        };
        let edge = if constrained { 250 } else { 240 };
        assert_eq!(pixel(199), [244, 67, 54, 255]);
        assert_eq!(pixel(200), [255, 204, 0, 255]);
        for y in [99, edge, edge + 99] {
            assert_eq!(pixel(y), [0, 88, 128, 255], "{name}/{y}");
        }
        assert_eq!(pixel(edge + 100), [0, 0, 0, 255]);

        send(&mut runtime, PointerPhase::Up, 207., 110);
        for step in 0..150 {
            let _ = runtime
                .run_frame_at(extent, now + Duration::from_millis(110 + step * 16))
                .unwrap();
        }
        assert_eq!(controller.offset(), 0.);
        let settled = capture(&mut renderer, &mut runtime);
        assert_eq!(
            initial, settled,
            "{name} settles back to its original pixels"
        );
        compare(reference_dir.as_deref(), name, "settled", &settled);
    }
}
