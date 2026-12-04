//! Compare the original Flutter BoxDecoration shadows before and after a debug toggle.
#![cfg(all(debug_assertions, not(target_arch = "wasm32")))]

use incular_config::{Constraints, EdgeInsets};
use incular_core::{Color, Offset, Size};
use incular_rendering::PaintCommand;
use incular_runtime::Runtime;
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    BoxDecoration, BoxShadow, Center, DecoratedBox, Padding, RepaintBoundary, SizedBox, Widget,
    internal::Key,
};

#[test]
fn debug_toggle_repaints_only_the_box_shadow_mask_in_an_existing_runtime() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for BoxDecoration shadow readback: {error}");
            return;
        }
        Err(error) => panic!("Required WGPU renderer unavailable: {error}"),
    };
    let shadow = |alpha, dy, blur, spread| {
        BoxShadow::new(
            Color::rgba(0, 0, 0, alpha),
            Offset::new(0., dy),
            blur,
            spread,
        )
    };
    let child = Widget::from(SizedBox::square(100.)).with_key("retained shadow child");
    let box_ = DecoratedBox::empty()
        .decoration(BoxDecoration::new().box_shadow([
            shadow(51, 5., 6., -3.),
            shadow(36, 9., 12., 1.),
            shadow(31, 3., 16., 2.),
        ]))
        .child(child);
    let key = Key::from("box shadow boundary");
    let boundary = Widget::from(RepaintBoundary::new(Padding::new(
        EdgeInsets::all(50.),
        box_,
    )))
    .with_key(key.clone());
    let mut runtime = Runtime::new(Center::new(boundary).into()).unwrap();
    let mut capture = |runtime: &mut Runtime, disabled: bool| {
        runtime.set_debug_disable_box_shadow_blur(disabled);
        assert_eq!(runtime.debug_disable_box_shadow_blur(), disabled);
        let (paint, _) = runtime
            .run_frame(Constraints::tight(Size::new(800., 600.)))
            .unwrap();
        let blur = paint
            .commands()
            .iter()
            .filter(|op| matches!(op, PaintCommand::PushBlur { .. }))
            .count();
        assert_eq!(blur, if disabled { 0 } else { 3 });
        let boundary = runtime.tree().element_with_key(&key).unwrap();
        let scene = runtime
            .tree_mut()
            .record_repaint_boundary_for_image(boundary, 1.)
            .unwrap();
        let result = renderer.capture_layer_image(&scene).unwrap();
        assert_eq!((result.width, result.height), (200, 200));
        result.rgba8
    };

    let disabled = capture(&mut runtime, true);
    let child = runtime
        .tree()
        .element_with_key(&"retained shadow child".into())
        .unwrap();
    let child_bounds = runtime.tree().element_bounds(child);
    let enabled = capture(&mut runtime, false);
    assert_eq!(
        runtime
            .tree()
            .element_with_key(&"retained shadow child".into()),
        Some(child)
    );
    assert_eq!(runtime.tree().element_bounds(child), child_bounds);
    let disabled_again = capture(&mut runtime, true);
    assert!(
        disabled == disabled_again,
        "reapplying debug mode must restore the hard mask"
    );
    assert_eq!(
        runtime
            .tree()
            .element_with_key(&"retained shadow child".into()),
        Some(child)
    );
    assert_eq!(runtime.tree().element_bounds(child), child_bounds);
    assert!(
        disabled != enabled,
        "enabling blur must change the readback"
    );

    for (name, actual, expected) in [
        (
            "disabled",
            &disabled,
            &include_bytes!(
                "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/box-shadow/shadow.BoxDecoration.disabled.png"
            )[..],
        ),
        (
            "enabled",
            &enabled,
            &include_bytes!(
                "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/box-shadow/shadow.BoxDecoration.enabled.png"
            )[..],
        ),
    ] {
        let expected = image::load_from_memory(expected).unwrap().into_rgba8();
        assert_eq!(expected.dimensions(), (200, 200));
        assert!(
            actual
                .as_chunks::<4>()
                .0
                .iter()
                .all(|pixel| pixel[..3] == [0, 0, 0])
        );
        if let Some(dir) = std::env::var_os("INCULAR_BOX_SHADOW_CAPTURE_DIR") {
            image::save_buffer(
                std::path::Path::new(&dir).join(format!("native-{name}.png")),
                actual,
                200,
                200,
                image::ColorType::Rgba8,
            )
            .unwrap();
        }
        let mut changed = 0;
        let mut max_alpha_delta = 0;
        let mut coverage_delta = 0;
        for (left, right) in actual
            .as_chunks::<4>()
            .0
            .iter()
            .zip(expected.as_raw().as_chunks::<4>().0)
        {
            changed += usize::from(left != right);
            max_alpha_delta = max_alpha_delta.max(left[3].abs_diff(right[3]));
            coverage_delta += usize::from((left[3] == 0) != (right[3] == 0));
        }
        assert_eq!(
            coverage_delta, 0,
            "{name}: the visible shadow footprint changed"
        );
        if name == "disabled" {
            assert_eq!(changed, 0, "the hard masks must match the pinned golden");
        } else {
            assert!(
                max_alpha_delta <= 2,
                "{changed} blurred pixels differ; largest alpha difference {max_alpha_delta}",
            );
        }
    }
}
