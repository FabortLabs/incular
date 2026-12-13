use std::{cell::RefCell, rc::Rc};

use incular_config::{Axis, Constraints, TextDirection};
use incular_core::Size;
use incular_runtime::Runtime;
use incular_semantics::{CustomSemanticsAction, SemanticAction, SemanticNode, SemanticNodeId};
use incular_widgets::{
    CustomScrollView, Directionality, ReorderableDragStartListener, SizedBox, Sliver,
    SliverReorderableList, Text, Widget,
};

fn row(index: usize) -> Widget {
    Widget::from(
        SizedBox::new()
            .height(100.)
            .child(ReorderableDragStartListener::new(
                index,
                Text::new(format!("item {index}")),
            )),
    )
    .with_key(index as u64)
}

fn scroll(list: SliverReorderableList, axis: Axis) -> Widget {
    let slivers: Vec<Box<dyn Sliver>> = vec![Box::new(list.item_extent(100.))];
    CustomScrollView::new(slivers).scroll_direction(axis).into()
}

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
}

fn row_node<'a>(runtime: &'a Runtime, label: &str) -> &'a SemanticNode {
    let labels: Vec<_> = runtime
        .tree()
        .semantics()
        .iter()
        .filter_map(|(_, node)| (node.label.as_deref() == Some(label)).then_some(node))
        .collect();
    assert_eq!(
        labels.len(),
        1,
        "the row's label and actions belong to one semantic node"
    );
    labels[0]
}

fn labels(node: &SemanticNode) -> Vec<String> {
    node.state
        .custom_actions
        .iter()
        .map(|&id| {
            CustomSemanticsAction::get_action(id)
                .unwrap()
                .label()
                .unwrap()
                .to_owned()
        })
        .collect()
}

fn activate(runtime: &mut Runtime, node: SemanticNodeId, label: &str) -> bool {
    runtime.dispatch_semantic_action(
        node,
        SemanticAction::Custom(CustomSemanticsAction::new(label).get_identifier()),
    )
}

#[test]
fn vertical_sliver_merges_the_label_and_reorders_from_a_native_accessibility_action() {
    let callbacks = Rc::new(RefCell::new(Vec::new()));
    let seen = callbacks.clone();
    let list = SliverReorderableList::new(5, row)
        .on_reorder_item(move |from, to| seen.borrow_mut().push((from, to)));
    let controller = list.reorder_controller();
    let mut runtime =
        Runtime::new(Directionality::new(TextDirection::Ltr, scroll(list, Axis::Vertical)).into())
            .unwrap();
    frame(&mut runtime);
    let first = row_node(&runtime, "item 0");
    let id = first.id;
    assert_eq!(labels(first), ["Move down", "Move to the end"]);
    assert!(activate(&mut runtime, id, "Move down"));
    frame(&mut runtime);
    assert_eq!(*callbacks.borrow(), [(0, 1)]);
    assert_eq!(controller.order(), [1, 0, 2, 3, 4]);
    let moved = row_node(&runtime, "item 0");
    assert_eq!(
        moved.id, id,
        "drag identity is retained for the accessibility client"
    );
    assert!(labels(moved).contains(&"Move up".to_owned()));
    assert!(activate(&mut runtime, id, "Move to the end"));
    frame(&mut runtime);
    assert_eq!(*callbacks.borrow(), [(0, 1), (1, 4)]);
    assert_eq!(controller.order(), [1, 2, 3, 4, 0]);
    assert!(!activate(&mut runtime, id, "Move down"));
    assert_eq!(callbacks.borrow().len(), 2);
}

#[test]
fn horizontal_labels_follow_ambient_direction_and_keep_legacy_insertion_indices() {
    let callbacks = Rc::new(RefCell::new(Vec::new()));
    let seen = callbacks.clone();
    let list = SliverReorderableList::new(5, row)
        .on_reorder(move |from, to| seen.borrow_mut().push((from, to)));
    let controller = list.reorder_controller();
    let content = scroll(list, Axis::Horizontal);
    let scene = |direction| Directionality::new(direction, content.clone()).into();
    let mut runtime = Runtime::new(scene(TextDirection::Rtl)).unwrap();
    frame(&mut runtime);
    let first = row_node(&runtime, "item 0");
    let id = first.id;
    assert!(labels(first).contains(&"Move left".to_owned()));
    assert!(!labels(first).contains(&"Move right".to_owned()));

    let root = runtime.tree().root().unwrap();
    runtime
        .schedule_update(root, scene(TextDirection::Ltr))
        .unwrap();
    frame(&mut runtime);
    let first = row_node(&runtime, "item 0");
    assert_eq!(first.id, id);
    assert!(labels(first).contains(&"Move right".to_owned()));
    assert!(!labels(first).contains(&"Move left".to_owned()));
    assert!(activate(&mut runtime, id, "Move right"));
    frame(&mut runtime);
    assert_eq!(*callbacks.borrow(), [(0, 2)]);
    assert_eq!(controller.order(), [1, 0, 2, 3, 4]);
}
