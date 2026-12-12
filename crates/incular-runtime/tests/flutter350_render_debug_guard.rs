use incular_config::Constraints;
use incular_core::{Color, Size};
use incular_runtime::{RenderDebugFlags, Runtime};
use incular_widgets::Widget;

fn scene() -> Runtime {
    Runtime::new(Widget::box_(Size::new(20., 20.), Color::BLACK)).unwrap()
}

#[test]
fn runtime_flags_are_checked_independently_and_restored() {
    type Setter = fn(&mut Runtime, bool);
    let flags: [(RenderDebugFlags, Setter); 6] = [
        (RenderDebugFlags::PAINT_SIZE, Runtime::set_debug_paint_size),
        (
            RenderDebugFlags::PAINT_BASELINES,
            Runtime::set_debug_paint_baselines,
        ),
        (
            RenderDebugFlags::DISABLE_CLIP_LAYERS,
            Runtime::set_debug_disable_clip_layers,
        ),
        (
            RenderDebugFlags::DISABLE_PHYSICAL_SHAPE_LAYERS,
            Runtime::set_debug_disable_physical_shape_layers,
        ),
        (
            RenderDebugFlags::DISABLE_OPACITY_LAYERS,
            Runtime::set_debug_disable_opacity_layers,
        ),
        (
            RenderDebugFlags::PROFILE_LAYOUTS,
            Runtime::set_debug_profile_layouts,
        ),
    ];
    let mut runtime = scene();
    let other = scene();
    let constraints = Constraints::tight(Size::new(20., 20.));
    const REASON: &str = "ERROR: debug rendering settings were not reset";
    for (flag, setter) in flags {
        assert!(runtime.debug_assert_all_render_vars_unset(REASON));
        setter(&mut runtime, true);
        runtime.run_frame(constraints).unwrap();
        assert!(!runtime.frame_requested());
        if cfg!(debug_assertions) {
            let error = runtime
                .try_assert_all_render_vars_unset(REASON)
                .unwrap_err();
            assert_eq!((error.reason, error.flags), (REASON, flag));
            assert_eq!(error.to_string(), REASON);
            let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                runtime.debug_assert_all_render_vars_unset(REASON)
            }))
            .unwrap_err();
            assert_eq!(
                panic.downcast_ref::<String>().map(String::as_str),
                Some(REASON)
            );
        } else {
            assert!(runtime.try_assert_all_render_vars_unset(REASON).is_ok());
            assert!(runtime.debug_assert_all_render_vars_unset(REASON));
        }
        assert!(!runtime.frame_requested());
        assert!(other.debug_assert_all_render_vars_unset(REASON));
        setter(&mut runtime, false);
        assert!(runtime.debug_assert_all_render_vars_unset(REASON));
    }
}

#[test]
fn resetting_one_switch_does_not_hide_another() {
    let mut runtime = scene();
    runtime.set_debug_disable_clip_layers(true);
    runtime.set_debug_disable_opacity_layers(true);
    let flags = runtime
        .try_assert_all_render_vars_unset("ERROR")
        .err()
        .map(|error| error.flags);
    if cfg!(debug_assertions) {
        assert_eq!(
            flags,
            Some(RenderDebugFlags::DISABLE_CLIP_LAYERS | RenderDebugFlags::DISABLE_OPACITY_LAYERS)
        );
    } else {
        assert_eq!(flags, None);
    }
    runtime.set_debug_disable_clip_layers(false);
    let flags = runtime
        .try_assert_all_render_vars_unset("ERROR")
        .err()
        .map(|error| error.flags);
    assert_eq!(
        flags,
        cfg!(debug_assertions).then_some(RenderDebugFlags::DISABLE_OPACITY_LAYERS)
    );
    runtime.set_debug_disable_opacity_layers(false);
    assert!(runtime.try_assert_all_render_vars_unset("ERROR").is_ok());
}
