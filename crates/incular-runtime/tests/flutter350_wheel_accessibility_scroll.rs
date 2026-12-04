use std::{cell::RefCell, rc::Rc, time::Duration};

use accesskit::{Action, ActionRequest, NodeId, TreeId};
use incular_accessibility::AccessKitProjection;
use incular_config::{Constraints, RuntimeEnvironment};
use incular_core::{Color, Size, time::Instant};
use incular_runtime::Runtime;
use incular_scroll::ScrollPhysics;
use incular_semantics::{SemanticAction, SemanticActionKind};
use incular_widgets::{
    ChangeReportingBehavior, FixedExtentScrollController, ListWheelScrollView, Semantics, Widget,
};

#[test]
fn mounted_wheels_expose_live_accessible_scroll_actions() {
    for snap in [false, true] {
        let fixed = FixedExtentScrollController::new(2);
        let scroll = fixed.controller();
        let selections = Rc::new(RefCell::new(Vec::new()));
        let mut wheel = ListWheelScrollView::from_children(
            scroll.clone(),
            40.,
            (0..8).map(|i| {
                Widget::from(
                    Semantics::new(Widget::box_(Size::new(80., 40.), Color::WHITE))
                        .label(format!("item {i}")),
                )
            }),
        );
        let physics = ScrollPhysics::clamping();
        wheel.viewport_mut().set_physics(if snap {
            physics.fixed_extent_snapping(40.)
        } else {
            physics
        });
        let selections_for_wheel = selections.clone();
        wheel.viewport_mut().set_selection_callback(
            ChangeReportingBehavior::OnScrollUpdate,
            Some(move |index| selections_for_wheel.borrow_mut().push(index)),
        );
        let mut runtime = Runtime::new(wheel.into()).unwrap();
        runtime.set_platform_semantics_enabled(true);
        runtime.set_environment(RuntimeEnvironment {
            viewport: Size::new(120., 120.),
            scale_factor: 3.,
            ..RuntimeEnvironment::default()
        });
        let viewport = Constraints::tight(Size::new(120., 120.));
        let t = Instant::now();
        runtime.run_frame_at(viewport, t).unwrap();
        let (id, node) = runtime
            .tree()
            .semantics()
            .iter()
            .find(|(_, node)| node.actions.contains(&SemanticActionKind::ScrollUp))
            .expect("mounted wheel exposes an upward swipe");
        let metrics = node.state.scroll_metrics.unwrap();
        assert_eq!(
            (metrics.offset, metrics.minimum, metrics.maximum),
            (80., 0., 280.)
        );
        assert!(node.actions.contains(&SemanticActionKind::ScrollDown));
        assert!(!node.actions.contains(&SemanticActionKind::ScrollRight));
        let mut host = AccessKitProjection::new();
        host.activate();
        host.sync(runtime.tree().semantics(), 1.).unwrap();
        let target = NodeId(host.native_node_id(id).unwrap());
        let request = ActionRequest {
            action: Action::ScrollDown,
            target_node: target,
            target_tree: TreeId::ROOT,
            data: None,
        };
        let down = host
            .translate_action(&request)
            .expect("native host can scroll the wheel down");
        assert_eq!(down.node, id);
        assert_eq!(down.action, SemanticAction::ScrollUp);
        assert!(runtime.dispatch_semantic_action(down.node, down.action.clone()));
        for frame in 1..=64 {
            runtime
                .run_frame_at(viewport, t + Duration::from_millis(frame * 16))
                .unwrap();
        }
        let expected = if snap { 160. } else { 176. };
        assert!(
            (scroll.offset() - expected).abs() <= if snap { 1. / 3. } else { 0.001 },
            "snap {snap}: wanted {expected}, got {} (pending {})",
            scroll.offset(),
            scroll.has_pending_ballistic()
        );
        assert_eq!(selections.borrow().as_slice(), &[4]);
        assert!(fixed.jump_to_item(7, 40.));
        runtime
            .run_frame_at(viewport, t + Duration::from_millis(1080))
            .unwrap();
        let node = runtime.tree().semantics().node(id).unwrap();
        assert_eq!(node.state.scroll_metrics.unwrap().offset, 280.);
        assert!(node.actions.contains(&SemanticActionKind::ScrollDown));
        assert!(!node.actions.contains(&SemanticActionKind::ScrollUp));
        host.sync(runtime.tree().semantics(), 1.).unwrap();
        assert_eq!(host.native_node_id(id), Some(target.0));
        assert!(
            host.translate_action(&request).is_none(),
            "past the last item is not available"
        );
        assert!(!runtime.dispatch_semantic_action(down.node, down.action));
        assert_eq!(scroll.offset(), 280.);
        assert!(
            runtime
                .dispatch_semantic_action(id, SemanticAction::ScrollToOffset { x: 199., y: 96. })
        );
        for frame in 1..=64 {
            runtime
                .run_frame_at(viewport, t + Duration::from_millis(1080 + frame * 16))
                .unwrap();
        }
        let expected = if snap { 80. } else { 96. };
        assert!((scroll.offset() - expected).abs() < if snap { 1. / 3. } else { 0.001 });
    }
}

#[test]
fn a_raw_wheel_viewport_keeps_its_children_but_has_no_scroll_actions() {
    use incular_scroll::ScrollController;
    use incular_widgets::{ListWheelViewport, WheelChildDelegate};

    let scroll = ScrollController::new().with_initial_scroll_offset(40.);
    let rows = (0..5)
        .map(|i| {
            Widget::from(
                Semantics::new(Widget::box_(Size::new(80., 40.), Color::WHITE))
                    .label(format!("raw item {i}")),
            )
        })
        .collect();
    let wheel = ListWheelViewport::new(scroll, 40., WheelChildDelegate::children(rows));
    let mut runtime = Runtime::new(wheel.into()).unwrap();
    runtime.set_platform_semantics_enabled(true);
    runtime
        .run_frame(Constraints::tight(Size::new(120., 120.)))
        .unwrap();
    let snapshots = runtime.tree().semantics();
    assert!(
        snapshots
            .iter()
            .any(|(_, node)| node.label.as_deref() == Some("raw item 1"))
    );
    assert!(!snapshots.iter().any(|(_, node)| {
        node.actions.contains(&SemanticActionKind::ScrollUp)
            || node.actions.contains(&SemanticActionKind::ScrollDown)
            || node.state.scroll_metrics.is_some()
    }));
}

#[test]
fn looping_wheel_accessibility_crosses_zero_and_reports_wrapped_selection() {
    use incular_widgets::SignedWheelViewport;

    let selections = Rc::new(RefCell::new(Vec::new()));
    let mut wheel = SignedWheelViewport::looping(
        0,
        40.,
        (0..5)
            .map(|i| {
                Widget::from(
                    Semantics::new(Widget::box_(Size::new(80., 40.), Color::WHITE))
                        .label(format!("loop item {i}")),
                )
            })
            .collect(),
    );
    let scroll = wheel.controller();
    let observe = selections.clone();
    wheel.set_selection_callback(
        ChangeReportingBehavior::OnScrollUpdate,
        Some(move |i| observe.borrow_mut().push(i)),
    );
    let mut runtime = Runtime::new(wheel.into()).unwrap();
    runtime.set_platform_semantics_enabled(true);
    runtime.set_environment(RuntimeEnvironment {
        viewport: Size::new(120., 120.),
        scale_factor: 3.,
        ..RuntimeEnvironment::default()
    });
    let viewport = Constraints::tight(Size::new(120., 120.));
    let time = Instant::now();
    runtime.run_frame_at(viewport, time).unwrap();
    let (id, node) = runtime
        .tree()
        .semantics()
        .iter()
        .find(|(_, node)| node.actions.contains(&SemanticActionKind::ScrollDown))
        .unwrap();
    assert!(node.actions.contains(&SemanticActionKind::ScrollUp));
    let metrics = node.state.scroll_metrics.unwrap();
    assert_eq!(
        (metrics.minimum, metrics.maximum),
        (f64::NEG_INFINITY, f64::INFINITY)
    );
    assert_eq!(scroll.offset(), 0.);
    for (offset, action, selected, expected) in [
        (0, SemanticAction::ScrollDown, -2, -80.),
        (1000, SemanticAction::ScrollUp, 0, 0.),
    ] {
        assert!(runtime.dispatch_semantic_action(id, action));
        for frame in 1..=60 {
            runtime
                .run_frame_at(viewport, time + Duration::from_millis(offset + frame * 16))
                .unwrap();
        }
        assert_eq!(scroll.signed_fixed_selected_item(), Some(selected));
        assert!((scroll.offset() - expected).abs() < 1. / 3.);
        let node = runtime.tree().semantics().node(id).unwrap();
        assert!(node.actions.contains(&SemanticActionKind::ScrollUp));
        assert!(node.actions.contains(&SemanticActionKind::ScrollDown));
    }
    assert_eq!(selections.borrow().as_slice(), &[3, 0]);
}

#[test]
fn disabling_live_wheel_physics_withdraws_and_reenabling_restores_actions() {
    let controller = FixedExtentScrollController::new(2);
    let scroll = controller.controller();
    let scene = |enabled| {
        let mut wheel = ListWheelScrollView::from_children(
            scroll.clone(),
            40.,
            (0..8).map(|i| {
                Widget::from(
                    Semantics::new(Widget::box_(Size::new(80., 40.), Color::WHITE))
                        .label(format!("wheel item {i}")),
                )
            }),
        );
        let physics = ScrollPhysics::clamping();
        wheel.viewport_mut().set_physics(if enabled {
            physics
        } else {
            physics.never_scrollable()
        });
        wheel.into()
    };
    let mut runtime = Runtime::new(scene(true)).unwrap();
    runtime.set_platform_semantics_enabled(true);
    let view = Constraints::tight(Size::new(120., 120.));
    runtime.run_frame(view).unwrap();
    let root = runtime.tree().root().unwrap();
    let (id, _) = runtime
        .tree()
        .semantics()
        .iter()
        .find(|(_, node)| node.actions.contains(&SemanticActionKind::ScrollUp))
        .unwrap();
    runtime.schedule_update(root, scene(false)).unwrap();
    runtime.run_frame(view).unwrap();
    let disabled = runtime.tree().semantics().node(id).unwrap();
    assert!(!disabled.actions.contains(&SemanticActionKind::ScrollUp));
    assert!(!disabled.actions.contains(&SemanticActionKind::ScrollDown));
    assert!(!runtime.dispatch_semantic_action(id, SemanticAction::ScrollUp));
    assert_eq!(scroll.offset(), 80.);
    assert!(controller.jump_to_item(3, 40.));
    runtime.run_frame(view).unwrap();
    assert_eq!(scroll.offset(), 120.);
    runtime.schedule_update(root, scene(true)).unwrap();
    runtime.run_frame(view).unwrap();
    let enabled = runtime.tree().semantics().node(id).unwrap();
    assert!(enabled.actions.contains(&SemanticActionKind::ScrollUp));
    assert!(enabled.actions.contains(&SemanticActionKind::ScrollDown));
    assert!(runtime.dispatch_semantic_action(id, SemanticAction::ScrollUp));
    runtime.run_frame(view).unwrap();
    assert_eq!(scroll.offset(), 216.);
}

#[test]
fn a_stale_end_of_wheel_action_does_not_wake_or_relayout_an_idle_view() {
    let fixed = FixedExtentScrollController::new(7);
    let position = fixed.controller();
    let wheel = ListWheelScrollView::from_children(
        position.clone(),
        40.,
        (0..8).map(|_| Widget::box_(Size::new(80., 40.), Color::WHITE)),
    );
    let mut runtime = Runtime::new(wheel.into()).unwrap();
    runtime.set_platform_semantics_enabled(true);
    let view = Constraints::tight(Size::new(120., 120.));
    let start = Instant::now();
    runtime.run_frame_at(view, start).unwrap();
    runtime
        .run_frame_at(view, start + Duration::from_millis(16))
        .unwrap();
    let (node, _) = runtime
        .tree()
        .semantics()
        .iter()
        .find(|(_, entry)| entry.actions.contains(&SemanticActionKind::ScrollDown))
        .unwrap();
    assert_eq!(position.offset(), 280.);
    assert!(!runtime.frame_requested());
    let diagnostics = runtime.tree().diagnostics();
    let work = (
        diagnostics.layouts,
        diagnostics.paints,
        runtime.tree().semantics().revision(),
    );
    for frame in 2..=5 {
        assert!(!runtime.dispatch_semantic_action(node, SemanticAction::ScrollUp));
        assert!(
            !runtime.frame_requested(),
            "a rejected request must not schedule a frame"
        );
        runtime
            .run_frame_at(view, start + Duration::from_millis(frame * 16))
            .unwrap();
        let diagnostics = runtime.tree().diagnostics();
        assert_eq!(
            (
                diagnostics.layouts,
                diagnostics.paints,
                runtime.tree().semantics().revision()
            ),
            work
        );
        assert_eq!(position.offset(), 280.);
    }
}
