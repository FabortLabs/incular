//! `OpacityController::fade_on_gpu`: a fade the renderer evaluates from
//! the slot table, so the tree neither ticks nor re-records it per frame.

mod common;

use common::*;
use incular_animation::Curve;
use incular_config::{Constraints, TextDirection};
use incular_core::time::{Duration, Instant};
use incular_core::{Color, Size};
use incular_rendering::{PaintCommand, SlotCurve, SlotKind};
use incular_widgets::internal::*;
use incular_widgets::{
    Column, Directionality, RawTooltip, RawTooltipController, TooltipTriggerMode,
};

fn fading(controller: &OpacityController) -> WidgetTree {
    let mut tree = WidgetTree::new();
    tree.mount(Widget::from(FadeTransition::new(
        controller.clone(),
        action(Size::new(40., 40.), Color::WHITE, ActionId(1)),
    )))
    .unwrap();
    tree.layout(Constraints::tight(Size::new(200., 200.)))
        .expect("layout");
    let _ = tree.paint();
    tree
}

#[test]
fn a_gpu_fade_is_handed_to_the_compositor_once() {
    let controller = OpacityController::new();
    controller.set_opacity(0.25);
    let mut tree = fading(&controller);
    let now = Instant::now();
    tree.update_compositor(now).expect("compositor");
    let _ = tree.paint();

    controller.fade_on_gpu(0.75, Duration::from_millis(200), Curve::Ease, now);
    tree.update_compositor(now).expect("compositor");
    // The controller reports where the fade ends and does not tick.
    assert_eq!(controller.opacity(), 0.75);
    assert!(!controller.animation().is_active());
    let scene = tree.paint();
    assert!(scene.commands().iter().any(|command| matches!(
        command,
        PaintCommand::PushSlot {
            kind: SlotKind::Opacity,
            ..
        }
    )));
    let table = scene.slot_table().expect("slot table");
    let animation = table.animation(1).expect("a GPU fade");
    assert!((table.entry(1).opacity - 64. / 255.).abs() < 1e-6);
    assert!((animation.end.opacity - 191. / 255.).abs() < 1e-6);
    assert_eq!(animation.timing.duration, Duration::from_millis(200));
    assert_eq!(
        animation.timing.curve,
        SlotCurve::Cubic {
            x1: 0.25,
            y1: 0.1,
            x2: 0.25,
            y2: 1.
        }
    );
    assert!(tree.has_running_slot_animations(now));
    assert!(!tree.has_running_slot_animations(now + Duration::from_millis(200)));

    // Later frames change nothing while the renderer fades.
    let revision = scene.revision();
    tree.update_compositor(now + Duration::from_millis(16))
        .expect("compositor");
    let later = tree.paint();
    assert_eq!(later.revision(), revision);
    assert_eq!(
        later.slot_table().map(|table| table.revision()),
        Some(table.revision())
    );
}

#[test]
fn a_fade_to_fully_opaque_runs_on_the_cpu() {
    let controller = OpacityController::new();
    controller.set_opacity(0.25);
    let mut tree = fading(&controller);
    let now = Instant::now();
    controller.fade_on_gpu(1., Duration::from_millis(200), Curve::Linear, now);
    assert!(controller.animation().is_active());
    tree.update_compositor(now + Duration::from_millis(100))
        .expect("compositor");
    assert!(
        (controller.opacity() - 0.625).abs() < 1e-3,
        "{}",
        controller.opacity()
    );
    assert!(!tree.has_running_slot_animations(now));
}

#[test]
fn a_fade_inside_an_isolated_group_runs_on_the_cpu() {
    // The outer group renders into a texture of its own, so a recording
    // cannot fade the inner one in place: the fade must not jump.
    let controller = OpacityController::new();
    controller.set_opacity(0.25);
    let outer = OpacityController::new();
    outer.set_opacity(0.5);
    let mut tree = WidgetTree::new();
    tree.mount(Widget::from(FadeTransition::new(
        outer,
        Widget::from(FadeTransition::new(
            controller.clone(),
            action(Size::new(40., 40.), Color::WHITE, ActionId(1)),
        )),
    )))
    .unwrap();
    tree.layout(Constraints::tight(Size::new(200., 200.)))
        .expect("layout");
    let _ = tree.paint();
    let now = Instant::now();
    tree.update_compositor(now).expect("compositor");

    controller.fade_on_gpu(0.75, Duration::from_millis(200), Curve::Linear, now);
    tree.update_compositor(now).expect("compositor");
    assert!(controller.animation().is_active());
    assert!(!tree.has_running_slot_animations(now));
    tree.update_compositor(now + Duration::from_millis(100))
        .expect("compositor");
    assert!(
        (controller.opacity() - 0.5).abs() < 1e-3,
        "{}",
        controller.opacity()
    );
}

#[test]
fn a_fade_beside_a_tooltip_is_handed_to_the_compositor() {
    // A tooltip nothing follows by link must not mark the scene as linked:
    // that would take the in-place fades and moves of the whole page away.
    let controller = OpacityController::new();
    controller.set_opacity(0.25);
    let tooltip = RawTooltipController::new();
    let page = Column::new([
        Widget::from(FadeTransition::new(
            controller.clone(),
            action(Size::new(40., 40.), Color::WHITE, ActionId(1)),
        )),
        RawTooltip::new(
            "Hint",
            action(Size::new(40., 40.), Color::WHITE, ActionId(2)),
        )
        .controller(tooltip.clone())
        .trigger_mode(TooltipTriggerMode::Manual)
        .into(),
    ]);
    let mut tree = WidgetTree::new();
    tree.mount(Directionality::new(TextDirection::Ltr, page).into())
        .unwrap();
    let view = Constraints::tight(Size::new(200., 200.));
    tree.layout(view).expect("layout");
    let _ = tree.paint();
    let now = Instant::now();
    tree.update_compositor(now).expect("compositor");
    let _ = tree.paint();

    controller.fade_on_gpu(0.75, Duration::from_millis(200), Curve::Linear, now);
    tree.update_compositor(now).expect("compositor");
    assert!(!controller.animation().is_active());
    let _ = tree.paint();
    assert!(tree.has_running_slot_animations(now));

    // The popup still opens at its anchor.
    let closed = tree.element_count();
    tooltip.show();
    tree.layout(view).expect("layout");
    assert!(tree.element_count() > closed);
}
