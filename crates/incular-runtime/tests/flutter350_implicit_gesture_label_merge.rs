use std::{cell::Cell, rc::Rc};

use incular_config::{Constraints, MainAxisSize, TextDirection};
use incular_core::Size;
use incular_runtime::Runtime;
use incular_semantics::{SemanticAction, SemanticActionKind};
use incular_widgets::{
    Center, Directionality, GestureDetector, HitTestBehavior, Row, Semantics, SizedBox, Widget,
};

#[test]
fn a_compatible_raw_gesture_action_follows_its_label_and_stays_separate_on_conflict() {
    let first = Rc::new(Cell::new(0));
    let second = Rc::new(Cell::new(0));
    let build = |explicit, conflict| -> Widget {
        let row = |counter: &Rc<Cell<usize>>| {
            let counter = Rc::clone(counter);
            GestureDetector::new(SizedBox::square(35.))
                .behavior(HitTestBehavior::Opaque)
                .on_tap(move || counter.set(counter.get() + 1))
        };
        let mut children = vec![row(&first)];
        if conflict {
            children.push(row(&second));
        }
        let parent = Semantics::new(Row::new(children).main_axis_size(MainAxisSize::Min))
            .container(true)
            .explicit_child_nodes(explicit)
            .label("Save changes");
        Directionality::new(TextDirection::Ltr, Center::new(parent)).into()
    };
    let bounds = Constraints::tight(Size::new(800., 600.));
    let mut runtime = Runtime::new(build(false, false)).unwrap();
    runtime.run_frame(bounds).unwrap();
    let widget = runtime.tree().root().unwrap();
    let id = runtime.tree().semantics().root().unwrap();
    for (explicit, conflict, expects) in [
        (false, false, (1, 0)),
        (true, false, (2, 0)),
        (false, true, (3, 1)),
        (false, false, (4, 1)),
    ] {
        runtime
            .schedule_update(widget, build(explicit, conflict))
            .unwrap();
        runtime.run_frame(bounds).unwrap();
        let tree = runtime.tree().semantics();
        assert_eq!(tree.roots(), [id]);
        let root = tree.node(id).unwrap();
        assert_eq!(root.label.as_deref(), Some("Save changes"));
        assert_eq!(root.state.text_direction, Some(TextDirection::Ltr));
        let merged = !explicit && !conflict;
        assert_eq!(root.actions.contains(&SemanticActionKind::Activate), merged);
        assert_eq!(
            root.children.len(),
            if conflict { 2 } else { usize::from(explicit) }
        );
        let children = root.children.clone();
        for child in &children {
            let node = tree.node(*child).unwrap();
            assert_eq!(node.actions.as_slice(), [SemanticActionKind::Activate]);
            assert!(node.children.is_empty());
        }
        assert_eq!(
            runtime.dispatch_semantic_action(id, SemanticAction::Activate),
            merged
        );
        for child in children {
            assert!(runtime.dispatch_semantic_action(child, SemanticAction::Activate));
        }
        assert_eq!((first.get(), second.get()), expects);
    }
}
