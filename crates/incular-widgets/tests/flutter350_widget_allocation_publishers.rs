//! Real observed lifetimes for retained widget and focus publishers.
#![cfg(debug_assertions)]

use std::{cell::RefCell, rc::Rc};

use incular_config::Constraints;
use incular_core::{
    Color, Size,
    memory::allocations::{MemoryAllocations, ObjectEvent, ObjectEventKind},
};
use incular_widgets::{
    Center, FocusManager, FocusScopeNode, GlobalKey, Stack, Widget, internal::WidgetTree,
};

fn bounds() -> Constraints {
    Constraints::tight(Size::new(80., 60.))
}

#[test]
fn event_ids_follow_the_actual_element_and_render_lifetimes_across_a_move() {
    let events = Rc::new(RefCell::new(Vec::<ObjectEvent>::new()));
    let _observe = MemoryAllocations::current().add_listener({
        let events = events.clone();
        move |event| events.borrow_mut().push(event)
    });
    let owned = |class_name| {
        events
            .borrow()
            .iter()
            .filter(|event| event.class_name == class_name)
            .copied()
            .collect::<Vec<_>>()
    };

    let manager = FocusManager::new();
    let scope = FocusScopeNode::new();
    let mut tree = WidgetTree::new();
    let parent = |key: &'static str, child: Option<Widget>| {
        Widget::from(child.map_or_else(Center::empty, Center::new)).with_key(key)
    };
    tree.mount(Stack::new([parent("source", None), parent("destination", None)]).into())
        .unwrap();
    tree.layout(bounds()).unwrap();
    let source = tree.element_with_key(&"source".into()).unwrap();
    let destination = tree.element_with_key(&"destination".into()).unwrap();
    let key = GlobalKey::new();
    let box_widget = |color| Widget::box_(Size::new(12., 8.), color).with_key(key);

    let before_insert = events.borrow().len();
    tree.update(source, parent("source", Some(box_widget(Color::BLACK))))
        .unwrap();
    tree.layout(bounds()).unwrap();
    let child = tree.element_with_key(&key.into()).unwrap();
    let render = tree.render_id(child).unwrap();

    let created = |class_name| {
        let events = events.borrow();
        let matching = events[before_insert..]
            .iter()
            .filter(|event| event.class_name == class_name)
            .copied()
            .collect::<Vec<_>>();
        let [event] = matching.as_slice() else {
            panic!("expected one {class_name} creation");
        };
        assert_eq!(event.kind, ObjectEventKind::Created);
        *event
    };
    let element_event = created("Element");
    let render_event = created("RenderObject");
    let after_insert = events.borrow().len();
    assert_ne!(element_event.id, render_event.id);

    tree.update(source, parent("source", None)).unwrap();
    assert!(tree.awaiting_global_reattachment(child));
    tree.update(
        destination,
        parent("destination", Some(box_widget(Color::WHITE))),
    )
    .unwrap();
    tree.layout(bounds()).unwrap();
    assert_eq!(tree.element_with_key(&key.into()), Some(child));
    assert_eq!(tree.render_id(child), Some(render));
    assert!(
        !events.borrow()[after_insert..]
            .iter()
            .any(|event| matches!(event.class_name, "Element" | "RenderObject"))
    );

    tree.update(destination, parent("destination", None))
        .unwrap();
    tree.layout(bounds()).unwrap();
    assert!(!tree.element_exists(child));
    for created in [element_event, render_event] {
        let history = owned(created.class_name)
            .into_iter()
            .filter(|event| event.id == created.id)
            .map(|event| event.kind)
            .collect::<Vec<_>>();
        assert_eq!(
            history,
            [ObjectEventKind::Created, ObjectEventKind::Disposed]
        );
    }

    tree.verify_invariants().unwrap();
    drop(tree);
    drop(scope);
    drop(manager);
    for class in [
        "WidgetTree",
        "Element",
        "RenderObject",
        "FocusManager",
        "FocusScopeNode",
    ] {
        let mut lifetimes = Vec::new();
        for event in owned(class) {
            match event.kind {
                ObjectEventKind::Created => lifetimes.push(event.id),
                ObjectEventKind::Disposed => {
                    let slot = lifetimes
                        .iter()
                        .position(|id| *id == event.id)
                        .expect("owned ID");
                    lifetimes.swap_remove(slot);
                }
            }
        }
        assert!(
            !owned(class).is_empty(),
            "{class} published no observed lifetime"
        );
        assert!(lifetimes.is_empty(), "a {class} lifetime leaked");
    }
}
