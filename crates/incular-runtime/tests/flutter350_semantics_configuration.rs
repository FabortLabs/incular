use std::{cell::RefCell, rc::Rc};

use incular_config::Constraints;
use incular_core::Size;
use incular_runtime::Runtime;
use incular_semantics::{
    CheckedState, SemanticAction, SemanticActionKind, SemanticAnnotationFlag, SemanticState,
};
use incular_widgets::{Semantics, SizedBox, Widget};

#[test]
fn explicit_scroll_to_offset_preserves_both_doubles_and_retires_with_its_annotation() {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let scene = |handler| {
        let semantics = Semantics::new(SizedBox::expand())
            .label("semantic controller")
            .container(true);
        if handler {
            let calls = calls.clone();
            Widget::from(semantics.on_scroll_to_offset(move |x, y| {
                calls.borrow_mut().push((x, y));
            }))
        } else {
            semantics.into()
        }
    };
    let constraints = Constraints::tight(Size::new(140., 120.));
    let mut runtime = Runtime::new(scene(false)).unwrap();
    runtime.run_frame(constraints).unwrap();
    let root = runtime.tree().root().unwrap();
    let node = runtime.tree().semantic_node_for_element(root).unwrap();
    let advertised = |runtime: &Runtime| {
        runtime
            .tree()
            .semantics()
            .node(node)
            .unwrap()
            .actions
            .contains(&SemanticActionKind::ScrollToOffset)
    };
    assert!(!advertised(&runtime));
    assert!(
        !runtime.dispatch_semantic_action(node, SemanticAction::ScrollToOffset { x: 1., y: 2. })
    );

    runtime.schedule_update(root, scene(true)).unwrap();
    runtime.run_frame(constraints).unwrap();
    assert!(advertised(&runtime));
    assert_eq!(runtime.tree().semantic_node_for_element(root), Some(node));
    assert!(
        !runtime
            .dispatch_semantic_action(node, SemanticAction::ScrollToOffset { x: f64::NAN, y: 1. })
    );
    let position = (123.000000001, -37.123456789);
    assert!(runtime.dispatch_semantic_action(
        node,
        SemanticAction::ScrollToOffset {
            x: position.0,
            y: position.1
        }
    ));
    assert_eq!(calls.borrow().as_slice(), &[position]);

    runtime.schedule_update(root, scene(false)).unwrap();
    runtime.run_frame(constraints).unwrap();
    assert!(!advertised(&runtime));
    assert!(
        !runtime.dispatch_semantic_action(node, SemanticAction::ScrollToOffset { x: 3., y: 4. })
    );
    assert_eq!(calls.borrow().as_slice(), &[position]);
}

#[test]
fn independent_role_flags_and_tristate_properties_reach_the_same_native_node() {
    let default = SemanticState::default();
    assert!(!default.container);
    assert_eq!(default.enabled_state(), None);
    assert_eq!(default.checked, None);
    assert_eq!(default.declared_focused, None);
    assert!(!default.selected);
    for flag in [
        SemanticAnnotationFlag::Button,
        SemanticAnnotationFlag::Link,
        SemanticAnnotationFlag::TextField,
    ] {
        assert_eq!(default.annotation_flags.get(flag), None);
    }

    let scene = Semantics::new(SizedBox::expand())
        .container(true)
        .label("configured")
        .button(true)
        .link(true)
        .text_field(true)
        .enabled(true)
        .checked(true)
        .focused(true)
        .selected(true);
    let mut runtime = Runtime::new(scene.into()).unwrap();
    runtime
        .run_frame(Constraints::tight(Size::new(140., 120.)))
        .unwrap();
    let tree = runtime.tree();
    let node = tree
        .semantic_node_for_element(tree.root().unwrap())
        .unwrap();
    let state = &tree.semantics().node(node).unwrap().state;
    assert!(state.container);
    assert_eq!(state.enabled_state(), Some(true));
    assert_eq!(state.checked, Some(CheckedState::Checked));
    assert_eq!(state.declared_focused, Some(true));
    assert!(state.selected && state.has_selected_state);
    for flag in [
        SemanticAnnotationFlag::Button,
        SemanticAnnotationFlag::Link,
        SemanticAnnotationFlag::TextField,
    ] {
        assert_eq!(state.annotation_flags.get(flag), Some(true));
    }
}

#[test]
fn translated_and_scaled_semantics_publish_world_bounds_and_the_configured_state() {
    use incular_config::TextDirection;
    use incular_core::{Offset, Rect, Transform as Affine};
    use incular_semantics::OrdinalSortKey;
    use incular_widgets::{Positioned, Stack, Transform, internal::Key};

    let key = Key::Value(208_501);
    let scene = |transform| {
        let node = Semantics::new(SizedBox::expand())
            .label("Use all the properties")
            .container(true)
            .checked(false)
            .selected(true)
            .button(true)
            .text_direction(TextDirection::Rtl)
            .sort_key(OrdinalSortKey::new(1.))
            .on_scroll_up(|| {})
            .on_long_press(|| {})
            .on_show_on_screen(|| {});
        let positioned = Positioned::new(Widget::from(node).with_key(key.clone()))
            .left(50.)
            .top(10.)
            .width(20.)
            .height(30.);
        Widget::from(Transform::new(transform, Stack::new([positioned])))
    };
    let mut runtime = Runtime::new(scene(Affine::translation(Offset::new(10., 10.)))).unwrap();
    let constraints = Constraints::tight(Size::new(800., 600.));
    runtime.run_frame(constraints).unwrap();
    let root = runtime.tree().root().unwrap();
    let element = runtime.tree().element_with_key(&key).unwrap();
    let id = runtime.tree().semantic_node_for_element(element).unwrap();
    let node = runtime.tree().semantics().node(id).unwrap();
    assert_eq!(
        node.bounds,
        Rect::from_origin_size(Offset::new(60., 20.), Size::new(20., 30.))
    );
    assert_eq!(node.state.checked, Some(CheckedState::Unchecked));
    assert!(node.state.selected && node.state.has_selected_state);
    assert_eq!(
        node.state
            .annotation_flags
            .get(SemanticAnnotationFlag::Button),
        Some(true)
    );
    assert_eq!(node.state.text_direction, Some(TextDirection::Rtl));
    assert_eq!(node.state.sort_key, Some(OrdinalSortKey::new(1.)));
    for action in [
        SemanticActionKind::LongPress,
        SemanticActionKind::ScrollUp,
        SemanticActionKind::ShowOnScreen,
    ] {
        assert!(node.actions.contains(&action));
    }
    let diagnostics = runtime.tree().semantics_debug_dump();
    assert!(
        diagnostics.contains("Use all the properties"),
        "{diagnostics}"
    );

    runtime
        .schedule_update(root, scene(Affine::scale(10.)))
        .unwrap();
    runtime.run_frame(constraints).unwrap();
    assert_eq!(runtime.tree().semantic_node_for_element(element), Some(id));
    assert_eq!(
        runtime.tree().semantics().node(id).unwrap().bounds,
        Rect::from_origin_size(Offset::new(500., 100.), Size::new(200., 300.))
    );
}
