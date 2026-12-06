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

#[test]
fn compare_shallow_placeholder_strokes_before_a_wheel_projects_them() {
    use incular_config::Alignment;
    use incular_core::Transform as Affine;
    use incular_widgets::{Positioned, Stack, Transform};

    let dir = std::env::var_os("INCULAR_WHEEL_FLAT_DIR").map(PathBuf::from);
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for flat stroke readback: {error}");
            return;
        }
        Err(error) => panic!("Required WGPU renderer unavailable: {error}"),
    };
    let bounds = Size::new(800., 110.);
    for (scale, samples) in [
        (1., [(57, 32, 104), (150, 38, 152), (200, 68, 120)]),
        (2., [(150, 37, 151), (200, 69, 119), (341, 53, 88)]),
    ] {
        let child =
            Transform::new(Affine::scale(scale), Placeholder::new()).alignment(Alignment::CENTER);
        let content = Stack::new([Positioned::new(child)
            .top(30.)
            .left(0.)
            .width(800.)
            .height(50.)]);
        let boundary_key = Key::Value(88_092);
        let boundary = Widget::from(RepaintBoundary::new(content)).with_key(boundary_key.clone());
        let mut runtime =
            Runtime::new(Directionality::new(TextDirection::Ltr, boundary).into()).unwrap();
        runtime
            .run_frame_at(Constraints::tight(bounds), Instant::now())
            .unwrap();
        let boundary = runtime.tree().element_with_key(&boundary_key).unwrap();
        let picture = runtime
            .tree_mut()
            .record_repaint_boundary_for_image(boundary, 1.)
            .unwrap();
        let captured = renderer.capture_layer_image(&picture).unwrap();
        assert_eq!((captured.width, captured.height), (800, 110));
        assert_eq!(captured.rgba8[3], 0);
        assert_eq!(captured.rgba8[(55 * 800 + 400) * 4 + 3], 255);
        for (x, y, expected) in samples {
            let alpha = captured.rgba8[(y * 800 + x) * 4 + 3];
            assert!(
                alpha.abs_diff(expected) <= 1,
                "{scale}x at ({x},{y}) should match pinned alpha {expected}, got {alpha}",
            );
        }
        if let Some(dir) = &dir {
            let reference = std::fs::read(dir.join(format!("flutter_flat_{scale}.rgba"))).unwrap();
            assert_eq!(reference.len(), captured.rgba8.len());
            let support_differences = reference
                .as_chunks::<4>()
                .0
                .iter()
                .zip(captured.rgba8.as_chunks::<4>().0.iter())
                .filter(|(a, b)| (a[3] > 0) != (b[3] > 0))
                .count();
            assert_eq!(support_differences, 0, "{scale}x stroke support");
            std::fs::write(
                dir.join(format!("incular_flat_{scale}.rgba")),
                captured.rgba8,
            )
            .unwrap();
        }
    }
}
