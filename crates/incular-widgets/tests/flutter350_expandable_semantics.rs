//! Mounted semantic validation for expand/collapse actions.

use std::{cell::Cell, rc::Rc};

use incular_config::Constraints;
use incular_core::Size;
use incular_semantics::{SemanticAction, SemanticActionKind};
use incular_widgets::{Semantics, SizedBox, Widget, internal::WidgetTree};

type Actions = (bool, bool);

fn scene(expanded: bool, actions: Actions, calls: &Rc<Cell<usize>>) -> Widget {
    let mut widget = Semantics::new(SizedBox::shrink()).expanded(expanded);
    if actions.0 {
        let calls = calls.clone();
        widget = widget.on_expand(move || calls.set(calls.get() + 1));
    }
    if actions.1 {
        let calls = calls.clone();
        widget = widget.on_collapse(move || calls.set(calls.get() + 1));
    }
    Widget::from(widget).with_key("expandable")
}

fn layout(tree: &mut WidgetTree) {
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
}

fn check_valid(expanded: bool, actions: Actions) {
    let mut tree = WidgetTree::new();
    let calls = Rc::new(Cell::new(0));
    let element = tree.mount(scene(expanded, actions, &calls)).unwrap();
    layout(&mut tree);
    tree.try_update_semantics().unwrap();
    let id = tree.semantic_node_for_element(element).unwrap();
    let node = tree.semantics().node(id).unwrap();
    assert_eq!(node.state.expanded, Some(expanded));
    for (action, kind, expected) in [
        (
            SemanticAction::Expand,
            SemanticActionKind::Expand,
            actions.0,
        ),
        (
            SemanticAction::Collapse,
            SemanticActionKind::Collapse,
            actions.1,
        ),
    ] {
        assert_eq!(node.supports_action(kind), expected);
        let callback = tree.semantic_bound_callback(element, kind);
        assert_eq!(callback.is_some(), expected);
        if let Some(callback) = callback {
            callback(action);
        }
    }
    assert_eq!(calls.get(), usize::from(actions.0) + usize::from(actions.1));
}

#[test]
fn a_collapsed_node_need_not_offer_any_action() {
    check_valid(false, (false, false));
}

#[test]
fn a_collapsed_node_can_offer_expand() {
    check_valid(false, (true, false));
}

#[test]
fn an_expanded_node_can_offer_collapse() {
    check_valid(true, (false, true));
}

#[cfg(debug_assertions)]
fn check_rejection(expanded: bool, actions: Actions, message: &str) {
    let mut tree = WidgetTree::new();
    let calls = Rc::new(Cell::new(0));
    let element = tree.mount(scene(expanded, (false, false), &calls)).unwrap();
    layout(&mut tree);
    tree.try_update_semantics().unwrap();
    let published = tree.semantic_node_for_element(element).unwrap();
    tree.update(element, scene(expanded, actions, &calls))
        .unwrap();
    layout(&mut tree);
    for _ in 0..2 {
        let error = tree.try_update_semantics().unwrap_err();
        assert_eq!(error.to_string(), message);
        let node = tree.semantics().node(published).unwrap();
        assert!(
            node.actions.is_empty(),
            "keep the previous valid publication"
        );
    }
    tree.update(element, scene(expanded, (false, false), &calls))
        .unwrap();
    layout(&mut tree);
    tree.try_update_semantics().unwrap();
    assert_eq!(tree.semantic_node_for_element(element), Some(published));
}

#[cfg(debug_assertions)]
#[test]
fn opposing_actions_are_rejected_before_the_state_specific_error() {
    check_rejection(
        false,
        (true, true),
        "An expandable node cannot have both expand and collapse actions set at the same time.",
    );
}

#[cfg(debug_assertions)]
#[test]
fn an_expanded_node_cannot_offer_expand() {
    check_rejection(
        true,
        (true, false),
        "An expanded node cannot have an expand action.",
    );
}

#[cfg(debug_assertions)]
#[test]
fn a_collapsed_node_cannot_offer_collapse() {
    check_rejection(
        false,
        (false, true),
        "A collapsed node cannot have a collapse action.",
    );
}
