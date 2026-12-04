use std::{cell::RefCell, rc::Rc, time::Duration};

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
        assert!(runtime.dispatch_semantic_action(id, SemanticAction::ScrollUp));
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
        assert!(!runtime.dispatch_semantic_action(id, SemanticAction::ScrollUp));
        assert_eq!(scroll.offset(), 280.);
    }
}
