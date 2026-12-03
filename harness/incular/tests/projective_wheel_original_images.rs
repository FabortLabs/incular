//! Captures actual mounted graphics for the pinned upstream wheel goldens.

#![cfg(not(target_arch = "wasm32"))]

use std::{path::PathBuf, time::Instant};

use incular_config::{Constraints, TextDirection};
use incular_core::Size;
use incular_runtime::Runtime;
use incular_scroll::ScrollController;
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    Directionality, ListWheelScrollView, Placeholder, RepaintBoundary, WheelChildDelegate,
    WheelProjection, Widget, internal::Key,
};

#[test]
fn mounted_wheel_capture_replays_the_two_original_image_fixtures() {
    let Some(dir) = std::env::var_os("INCULAR_WHEEL_CAPTURE_DIR").map(PathBuf::from) else {
        return;
    };
    let mut renderer = pollster::block_on(WgpuRenderer::new_headless()).unwrap();
    for (file, child_count, offset, off_axis, magnification) in [
        ("native-magnified.png", 10, 0., 0., Some(2.)),
        ("native-curved.png", 32, 300., 0.5, None),
    ] {
        let controller = ScrollController::new().with_initial_scroll_offset(offset);
        let mut wheel = ListWheelScrollView::new(
            controller.clone(),
            50.,
            WheelChildDelegate::children(
                (0..child_count)
                    .map(|_| Widget::from(Placeholder::new()))
                    .collect(),
            ),
        );
        if let Some(scale) = magnification {
            wheel.viewport_mut().set_magnifier(true, scale);
        }
        wheel.viewport_mut().set_projection(WheelProjection {
            off_axis_fraction: off_axis,
            ..WheelProjection::default()
        });
        let key = Key::Value(88_091);
        let boundary = Widget::from(RepaintBoundary::new(wheel)).with_key(key.clone());
        let scene = Widget::from(Directionality::new(TextDirection::Ltr, boundary));
        let mut runtime = Runtime::new(scene).unwrap();
        runtime
            .run_frame_at(Constraints::tight(Size::new(800., 600.)), Instant::now())
            .unwrap();
        assert_eq!(controller.offset(), offset);
        let boundary = runtime.tree().element_with_key(&key).unwrap();
        let direct_before = renderer.counters().projective_stroke_direct_passes;
        let captured = renderer
            .capture_layer_image(
                &runtime
                    .tree_mut()
                    .record_repaint_boundary_for_image(boundary, 1.)
                    .unwrap(),
            )
            .unwrap();
        assert_eq!((captured.width, captured.height), (800, 600));
        eprintln!(
            "{file}: {} directly projected stroke groups",
            renderer.counters().projective_stroke_direct_passes - direct_before,
        );
        image::save_buffer(
            dir.join(file),
            &captured.rgba8,
            captured.width,
            captured.height,
            image::ColorType::Rgba8,
        )
        .unwrap();
    }
}
