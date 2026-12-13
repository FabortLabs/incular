use std::{cell::Cell, rc::Rc};

use incular_accessibility::AccessKitProjection;
use incular_config::{Constraints, TextDirection};
use incular_core::Size;
use incular_runtime::Runtime;
use incular_semantics::{SemanticAction, SemanticActionKind, SemanticAnnotationFlag, SemanticRole};
use incular_widgets::{Center, Directionality, Semantics, Text, Widget};

#[test]
fn raw_button_absorbs_compatible_text_but_preserves_explicit_children() {
    let calls = Rc::new(Cell::new(0));
    let scene = |label: &str, explicit| -> Widget {
        let calls = calls.clone();
        Directionality::new(
            TextDirection::Ltr,
            Center::new(
                Semantics::new(Text::new(label))
                    .container(true)
                    .explicit_child_nodes(explicit)
                    .button(true)
                    .on_tap(move || calls.set(calls.get() + 1)),
            ),
        )
        .into()
    };
    let bounds = Constraints::tight(Size::new(800., 600.));
    let mut runtime = Runtime::new(scene("Save draft", false)).unwrap();
    runtime.run_frame(bounds).unwrap();
    let root = runtime.tree().root().unwrap();
    let id = runtime.tree().semantics().root().unwrap();
    let mut native_bridge = AccessKitProjection::new();
    for label in ["Save draft", "Save changes"] {
        runtime.schedule_update(root, scene(label, false)).unwrap();
        runtime.run_frame(bounds).unwrap();
        let tree = runtime.tree().semantics();
        assert_eq!(tree.roots(), [id]);
        let button = tree.node(id).unwrap();
        assert_eq!(button.role, SemanticRole::Button);
        assert_eq!(
            button
                .state
                .annotation_flags
                .get(SemanticAnnotationFlag::Button),
            Some(true),
        );
        assert_eq!(button.label.as_deref(), Some(label));
        assert_eq!(button.state.text_direction, Some(TextDirection::Ltr));
        assert!(button.children.is_empty());
        assert_eq!(button.actions.as_slice(), [SemanticActionKind::Activate]);
        assert_eq!(tree.iter().count(), 1);
        let update = native_bridge.sync(tree, 1.).unwrap().into_accesskit();
        let native_id = accesskit::NodeId(native_bridge.native_node_id(id).unwrap());
        let (_, native) = update
            .nodes
            .iter()
            .find(|(node_id, _)| *node_id == native_id)
            .unwrap();
        assert_eq!(native.role(), accesskit::Role::Button);
        assert_eq!(native.label(), Some(label));
        assert!(native.supports_action(accesskit::Action::Click));
        assert!(runtime.dispatch_semantic_action(id, SemanticAction::Activate));
    }
    assert_eq!(calls.get(), 2);

    runtime
        .schedule_update(root, scene("Save changes", true))
        .unwrap();
    runtime.run_frame(bounds).unwrap();
    let tree = runtime.tree().semantics();
    assert_eq!(tree.roots(), [id]);
    let button = tree.node(id).unwrap();
    assert!(button.label.is_none());
    let [label] = button.children.as_slice() else {
        panic!("expected separate explicit text child")
    };
    let label = tree.node(*label).unwrap();
    assert_eq!(label.label.as_deref(), Some("Save changes"));
    assert!(label.actions.is_empty());
    assert!(runtime.dispatch_semantic_action(id, SemanticAction::Activate));
    assert_eq!(calls.get(), 3);
}
