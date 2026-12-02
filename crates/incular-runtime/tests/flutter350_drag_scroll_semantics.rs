//! Dragging an item must not leave a phantom label in the scroll semantics.
use std::time::{Duration, Instant};

use incular_config::{Axis, Constraints, TextDirection};
use incular_core::{Color, InputEvent, Offset, PointerPhase, Size};
use incular_runtime::Runtime;
use incular_scroll::ScrollController;
use incular_semantics::{Role, SemanticActionKind};
use incular_widgets::{
    Directionality, DragDropContext, DragTarget, Draggable, ListView, Semantics, SizedBox,
    SliverChildListDelegate, Viewport, Widget,
};

fn label(name: &'static str, width: f32) -> Widget {
    Semantics::new(Widget::box_(Size::new(width, 14.), Color::BLACK))
        .container(true)
        .label(name)
        .text_direction(TextDirection::Ltr)
        .into()
}

fn exercise(trailing: f32) {
    let context = DragDropContext::<i32>::new();
    let target: Widget = DragTarget::new(context.clone(), label("Target", 84.)).into();
    let source = |id, name, axis: Option<Axis>| {
        let drag = Draggable::new(context.clone(), id, label(name, 14.))
            .feedback_widget(label(name, 14.))
            .child_when_dragging(SizedBox::shrink());
        let built: Widget = if let Some(axis) = axis {
            drag.axis(axis).ignoring_feedback_semantics(false).into()
        } else {
            drag.into()
        };
        built.with_key(name)
    };
    let children = vec![
        target,
        SizedBox::new().width(680.).into(),
        source(1, "H", Some(Axis::Horizontal)),
        source(2, "V", Some(Axis::Vertical)),
        source(3, "N", None),
        SizedBox::new().width(trailing).into(),
    ];
    let position = ScrollController::new();
    let root = Directionality::new(
        TextDirection::Ltr,
        ListView::custom(SliverChildListDelegate::new(children).add_semantic_indexes(false))
            .scroll_direction(Axis::Horizontal)
            .controller(position.clone()),
    );
    let mut runtime = Runtime::new(root.into()).unwrap();
    runtime.set_platform_semantics_enabled(true);
    let t = Instant::now();
    let viewport = Constraints::tight(Size::new(800., 600.));
    runtime.run_frame_at(viewport, t).unwrap();
    let state = |runtime: &Runtime| {
        let tree = runtime.tree().semantics();
        let (id, scroll) = tree
            .iter()
            .find(|(_, node)| node.role == Role::ScrollView)
            .unwrap();
        assert!(scroll.state.has_implicit_scrolling);
        let tags = Viewport::use_two_pane_semantics_tag();
        let names = ["Target", "H", "V", "N"]
            .into_iter()
            .map(|label| {
                let node = tree
                    .iter()
                    .find(|(_, node)| node.label.as_deref() == Some(label));
                if let Some((_, node)) = node {
                    assert!(
                        node.state.tags.contains(tags),
                        "{label} has no viewport tag"
                    );
                    assert_eq!(node.state.text_direction, Some(TextDirection::Ltr));
                }
                node.map(|(id, _)| id)
            })
            .collect::<Vec<_>>();
        (id, scroll.actions.clone(), names)
    };
    let before = state(&runtime);
    assert_eq!(position.max_offset(), 6. + trailing);
    assert!(before.2.iter().all(Option::is_some), "{:?}", before.2);
    assert!(before.1.contains(&SemanticActionKind::ScrollLeft));
    assert!(before.1.contains(&SemanticActionKind::ScrollToOffset));

    let node = runtime.tree().element_with_key(&"N".into()).unwrap();
    let source_bounds = runtime.tree().element_bounds(node).unwrap();
    let grip = source_bounds.origin + Offset::new(1., 1.);
    let destination = grip + Offset::new(300., 300.);
    for (phase, position, ms) in [
        (PointerPhase::Down, grip, 16),
        (PointerPhase::Move, destination, 32),
    ] {
        let now = t + Duration::from_millis(ms);
        let _ = runtime.handle_input_at(InputEvent::Pointer { phase, position }, now);
        runtime.run_frame_at(viewport, now).unwrap();
    }
    assert!(context.is_dragging());
    let during = state(&runtime);
    assert_eq!(during.0, before.0);
    assert_eq!(during.2[..3], before.2[..3]);
    assert_eq!(during.2[3], None);
    let expected_range = (trailing - 8.).max(0.);
    assert_eq!(position.max_offset(), expected_range);
    for action in [
        SemanticActionKind::ScrollLeft,
        SemanticActionKind::ScrollToOffset,
    ] {
        assert_eq!(
            during.1.contains(&action),
            expected_range > 0.,
            "{action:?}"
        );
    }

    let now = t + Duration::from_millis(48);
    let _ = runtime.handle_input_at(
        InputEvent::Pointer {
            phase: PointerPhase::Up,
            position: destination,
        },
        now,
    );
    runtime.run_frame_at(viewport, now).unwrap();
    assert!(!context.is_dragging());
    let after = state(&runtime);
    assert_eq!(position.max_offset(), 6. + trailing);
    assert!(after.2[3].is_some());
    assert!(after.1.contains(&SemanticActionKind::ScrollLeft));
}

#[test]
fn a_drag_that_removes_the_last_overflow_withdraws_both_scroll_actions() {
    exercise(0.);
}

#[test]
fn a_drag_with_remaining_overflow_preserves_both_scroll_actions() {
    exercise(20.);
}
