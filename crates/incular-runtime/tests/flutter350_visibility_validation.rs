use incular_core::Size;
use incular_platform::{PhysicalSize, PlatformEvent, WindowMetrics};
use incular_runtime::Runtime;
use incular_widgets::{Center, Placeholder, Visibility, Widget, internal::Key};

#[cfg(debug_assertions)]
#[test]
fn preserving_focusability_requires_preserving_the_child_state() {
    for visible in [true, false] {
        let invalid = std::panic::catch_unwind(|| {
            Widget::from(
                Visibility::new(Placeholder::new())
                    .visible(visible)
                    .maintain_focusability(true),
            )
        });
        assert!(invalid.is_err());
        let valid = Widget::from(
            Visibility::new(Placeholder::new())
                .visible(visible)
                .maintain_focusability(true)
                .maintain_state(true),
        );
        assert!(Runtime::new(valid).is_ok());
    }
}

#[test]
fn a_zero_physical_view_lays_out_the_visible_centered_placeholder_at_zero_size() {
    let key = Key::from("visible neutral placeholder");
    let visible = Widget::from(Visibility::new(Placeholder::new())).with_key(key.clone());
    let mut runtime = Runtime::new(Center::new(visible).into()).unwrap();
    let zero = WindowMetrics::new(PhysicalSize::new(0, 0), 1.);
    let _ = runtime.handle_platform_event(PlatformEvent::Metrics(zero));
    let layout = |runtime: &mut Runtime, metrics: WindowMetrics| {
        runtime
            .run_frame(metrics.view_configuration().unwrap().logical_constraints())
            .unwrap()
    };
    let _ = layout(&mut runtime, zero);
    assert_eq!(runtime.environment().viewport, Size::ZERO);
    let tree = runtime.tree();
    let id = tree.element_with_key(&key).unwrap();
    assert_eq!(tree.element_layout_size(id), Some(Size::ZERO));

    let nonzero = WindowMetrics::new(PhysicalSize::new(360, 270), 1.5);
    let _ = runtime.handle_platform_event(PlatformEvent::Metrics(nonzero));
    let _ = layout(&mut runtime, nonzero);
    assert_eq!(runtime.environment().viewport, Size::new(240., 180.));
    assert_eq!(runtime.tree().element_with_key(&key), Some(id));
    assert!(runtime.tree().element_layout_size(id).unwrap().width > 0.);
}
