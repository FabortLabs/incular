//! RawTooltip's anchor and hover lifetimes are independent of its overlay.

use std::{cell::Cell, rc::Rc, time::Duration};

use incular_config::Constraints;
use incular_core::{
    InputEvent, Offset, PointerDeviceKind, PointerPhase, PointerSampleMetadata, Size, time::Instant,
};
use incular_runtime::Runtime;
use incular_widgets::{
    Builder, Center, FadeTransition, RawTooltip, RawTooltipController, SizedBox, Text, Widget,
    WidgetsApp, internal::Key,
};

fn frame(runtime: &mut Runtime, start: Instant, millis: u64) {
    runtime
        .run_frame_at(
            Constraints::tight(Size::new(800., 600.)),
            start + Duration::from_millis(millis),
        )
        .unwrap();
}

fn mouse(
    runtime: &mut Runtime,
    start: Instant,
    phase: PointerPhase,
    position: Offset,
    millis: u64,
) {
    runtime.handle_input_at(
        InputEvent::PointerWithMetadata {
            pointer: 1,
            device: 1,
            kind: PointerDeviceKind::Mouse,
            buttons: 0,
            button: None,
            sample: PointerSampleMetadata::EMPTY,
            phase,
            position,
        },
        start + Duration::from_millis(millis),
    );
}

fn counted_anchor(builds: Rc<Cell<u32>>, size: Option<f32>) -> Builder {
    Builder::new(move |_| {
        builds.set(builds.get() + 1);
        size.map_or_else(SizedBox::expand, SizedBox::square).into()
    })
}

#[test]
fn connecting_and_disconnecting_a_mouse_does_not_rebuild_the_anchored_child() {
    let builds = Rc::new(Cell::new(0));
    let tooltip =
        RawTooltip::with_animated_builder(counted_anchor(builds.clone(), None), |animation| {
            FadeTransition::from_animation(animation, Text::new("TIP"))
        })
        .semantics_tooltip("TIP");
    let mut runtime = Runtime::new(WidgetsApp::new(tooltip).into()).unwrap();
    let start = Instant::now();
    frame(&mut runtime, start, 0);
    assert_eq!(builds.get(), 1);

    mouse(&mut runtime, start, PointerPhase::Enter, Offset::ZERO, 10);
    frame(&mut runtime, start, 20);
    mouse(&mut runtime, start, PointerPhase::Exit, Offset::ZERO, 30);
    frame(&mut runtime, start, 40);
    assert_eq!(builds.get(), 1);
}

#[test]
fn showing_and_hiding_only_animates_the_overlay_and_keeps_the_anchor_clean() {
    let anchor_builds = Rc::new(Cell::new(0));
    let popup_builds = Rc::new(Cell::new(0));
    let controller = RawTooltipController::new();
    let tooltip =
        RawTooltip::with_animated_builder(counted_anchor(anchor_builds.clone(), Some(10.)), {
            let popup_builds = popup_builds.clone();
            move |animation| {
                popup_builds.set(popup_builds.get() + 1);
                FadeTransition::from_animation(animation, Text::new("TIP"))
            }
        })
        .hover_delay(Duration::from_secs(1))
        .controller(controller.clone());
    let mut runtime = Runtime::new(WidgetsApp::new(Center::new(tooltip)).into()).unwrap();
    let start = Instant::now();
    frame(&mut runtime, start, 0);
    assert_eq!(anchor_builds.get(), 1);
    assert_eq!(popup_builds.get(), 0);

    assert!(controller.ensure_visible_at(start + Duration::from_millis(10)));
    for millis in [10, 40, 90, 160, 1010] {
        frame(&mut runtime, start, millis);
        assert_eq!(anchor_builds.get(), 1, "show must not dirty the anchor");
    }
    assert_eq!(runtime.tree().transient_surfaces().len(), 1);
    let builds = popup_builds.get();
    assert!(builds > 0);

    assert!(RawTooltipController::dismiss_all_at(
        start + Duration::from_millis(1020)
    ));
    for millis in [1020, 1040, 1080, 2020] {
        frame(&mut runtime, start, millis);
        assert_eq!(anchor_builds.get(), 1, "hide must not dirty the anchor");
        assert_eq!(
            popup_builds.get(),
            builds,
            "opacity changes do not rebuild popup content"
        );
    }
    assert!(runtime.tree().transient_surfaces().is_empty());
}

#[test]
fn removing_the_hovered_tooltip_clears_its_overlay_and_annotation() {
    let controller = RawTooltipController::new();
    let tooltip = RawTooltip::with_animated_builder(SizedBox::square(100.), |animation| {
        FadeTransition::from_animation(
            animation,
            Widget::from(Text::new("TIP")).with_key(Key::from("popup")),
        )
    })
    .controller(controller.clone())
    .semantics_tooltip("TIP");
    let mut runtime = Runtime::new(WidgetsApp::new(Center::new(tooltip)).into()).unwrap();
    let start = Instant::now();
    frame(&mut runtime, start, 0);
    mouse(&mut runtime, start, PointerPhase::Enter, Offset::ZERO, 2);
    mouse(
        &mut runtime,
        start,
        PointerPhase::Move,
        Offset::new(400., 300.),
        10,
    );
    frame(&mut runtime, start, 10);
    frame(&mut runtime, start, 200);
    assert_eq!(runtime.tree().transient_surfaces().len(), 1);
    assert!(
        runtime
            .tree()
            .element_with_key(&Key::from("popup"))
            .is_some()
    );

    let root = runtime.tree().root().unwrap();
    runtime
        .schedule_update(
            root,
            WidgetsApp::new(Center::new(SizedBox::shrink())).into(),
        )
        .unwrap();
    // Do not move the pointer between hiding and detaching the old view.
    frame(&mut runtime, start, 210);
    assert!(runtime.tree().transient_surfaces().is_empty());
    assert!(
        runtime
            .tree()
            .element_with_key(&Key::from("popup"))
            .is_none()
    );
    assert!(
        runtime
            .tree()
            .semantics()
            .iter()
            .all(|(_, node)| node.state.tooltip.is_none())
    );
    assert!(!controller.ensure_visible_at(start + Duration::from_millis(220)));
}

fn assert_debug_configuration(
    hover: Duration,
    touch: Duration,
    mode: incular_widgets::TooltipTriggerMode,
    customized: bool,
) {
    use incular_widgets::TooltipTriggerMode;

    let tooltip = RawTooltip::with_animated_builder(SizedBox::shrink(), |animation| {
        FadeTransition::from_animation(animation, Text::new("message"))
    })
    .semantics_tooltip("message");
    let tooltip = if customized {
        assert_eq!(mode, TooltipTriggerMode::Manual);
        tooltip
            .hover_delay(hover)
            .touch_delay(touch)
            .trigger_mode(mode)
    } else {
        tooltip
    };
    let delays = tooltip.durations_value();
    assert_eq!(
        (delays.wait(), delays.show(), delays.exit()),
        (hover, touch, Duration::from_millis(100))
    );
    assert_eq!(tooltip.trigger_mode_value(), mode);
    assert!(tooltip.feedback_enabled());

    let debug = format!("{tooltip:?}");
    for field in [
        format!("trigger_mode: {mode:?}"),
        "enable_feedback: true".into(),
        "semantics_tooltip: Set(\"message\")".into(),
        format!("wait_duration: {hover:?}"),
        format!("show_duration: {touch:?}"),
        "exit_duration: 100ms".into(),
    ] {
        assert!(debug.contains(&field), "missing {field:?} from {debug}");
    }
}

#[test]
fn default_debug_properties_show_feedback_and_the_three_default_timers() {
    assert_debug_configuration(
        Duration::ZERO,
        Duration::from_millis(1500),
        incular_widgets::TooltipTriggerMode::LongPress,
        false,
    );
}

#[test]
fn overridden_debug_properties_keep_the_default_exit_delay() {
    assert_debug_configuration(
        Duration::from_secs(1),
        Duration::from_secs(2),
        incular_widgets::TooltipTriggerMode::Manual,
        true,
    );
}
