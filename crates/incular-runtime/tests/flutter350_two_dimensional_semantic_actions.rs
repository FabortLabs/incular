use incular_config::Constraints;
use incular_core::{Color, Size};
use incular_runtime::Runtime;
use incular_semantics::{SemanticAction, SemanticNodeId, SemanticScrollAxis};
use incular_widgets::{
    ScrollController, TwoDimensionalChildDelegate, TwoDimensionalScrollView, Widget,
};

#[test]
fn accessibility_requests_change_only_the_targeted_grid_axis() {
    let cells = TwoDimensionalChildDelegate::new(6, 6, |_| {
        Some(Widget::box_(Size::new(200., 200.), Color::TRANSPARENT))
    });
    let x = ScrollController::new();
    let y = ScrollController::new();
    let build = |exclude| {
        let mut view = TwoDimensionalScrollView::with_controllers(
            cells.clone(),
            x.clone(),
            y.clone(),
            200.,
            200.,
        );
        view.scrollable_mut().set_exclude_from_semantics(exclude);
        Widget::from(view)
    };
    let frame = Constraints::tight(Size::new(800., 600.));
    let mut runtime = Runtime::new(build(false)).unwrap();
    let _semantics = runtime.ensure_semantics();
    runtime.run_frame(frame).unwrap();

    let find = |runtime: &Runtime, axis| -> SemanticNodeId {
        runtime
            .tree()
            .semantics()
            .iter()
            .find(|(_, node)| node.state.scroll_metrics.is_some_and(|m| m.axis == axis))
            .expect("separate node for each accessibility axis")
            .0
    };
    let h = find(&runtime, SemanticScrollAxis::Horizontal);
    let v = find(&runtime, SemanticScrollAxis::Vertical);
    assert_ne!(h, v);
    assert!(!runtime.dispatch_semantic_action(v, SemanticAction::ScrollLeft));
    assert!(!runtime.dispatch_semantic_action(h, SemanticAction::ScrollUp));
    assert_eq!((x.offset(), y.offset()), (0., 0.));
    assert!(runtime.dispatch_semantic_action(h, SemanticAction::ScrollLeft));
    runtime.run_frame(frame).unwrap();
    assert_eq!((x.offset(), y.offset()), (400., 0.));
    assert_eq!(find(&runtime, SemanticScrollAxis::Vertical), v);
    assert!(runtime.dispatch_semantic_action(v, SemanticAction::ScrollUp));
    runtime.run_frame(frame).unwrap();
    assert_eq!(x.offset(), 400.);
    assert!((y.offset() - 480.).abs() < 0.001, "{}", y.offset());
    assert!(y.jump_to(0.));
    runtime.run_frame(frame).unwrap();
    assert!(
        runtime.dispatch_semantic_action(h, SemanticAction::ScrollToOffset { x: 20., y: 100. })
    );
    runtime.run_frame(frame).unwrap();
    assert_eq!((x.offset(), y.offset()), (20., 0.));
    assert!(
        runtime.dispatch_semantic_action(v, SemanticAction::ScrollToOffset { x: 150., y: 30. })
    );
    runtime.run_frame(frame).unwrap();
    assert_eq!((x.offset(), y.offset()), (20., 30.));
    assert_eq!(find(&runtime, SemanticScrollAxis::Horizontal), h);
    assert_eq!(find(&runtime, SemanticScrollAxis::Vertical), v);

    let root = runtime.tree().root().unwrap();
    let attachments = (x.attachment_id(), y.attachment_id());
    runtime.tree_mut().update(root, build(true)).unwrap();
    runtime.run_frame(frame).unwrap();
    assert!(runtime.tree().semantics().node(h).is_none());
    assert!(runtime.tree().semantics().node(v).is_none());
    assert!(!runtime.dispatch_semantic_action(h, SemanticAction::ScrollLeft));
    assert!(!runtime.dispatch_semantic_action(v, SemanticAction::ScrollUp));
    // Opting out of accessibility scroll actions is not an input lock.
    assert!(x.jump_to(35.));
    assert!(y.jump_to(45.));
    runtime.run_frame(frame).unwrap();
    runtime.tree_mut().update(root, build(false)).unwrap();
    runtime.run_frame(frame).unwrap();
    let horizontal = find(&runtime, SemanticScrollAxis::Horizontal);
    let vertical = find(&runtime, SemanticScrollAxis::Vertical);
    assert_ne!(h, horizontal);
    assert_ne!(v, vertical);
    assert_eq!((x.attachment_id(), y.attachment_id()), attachments);
    assert_eq!((x.offset(), y.offset()), (35., 45.));
    for (node, expected) in [(horizontal, 35.), (vertical, 45.)] {
        let node = runtime.tree().semantics().node(node).unwrap();
        assert_eq!(node.state.scroll_metrics.unwrap().offset, expected);
    }
}
