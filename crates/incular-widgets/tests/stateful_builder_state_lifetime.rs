//! A `StatefulBuilder`'s retained state is created once per mounted element,
//! survives parent updates, rebuilds for inherited values, and reports its
//! creation and disposal to `MemoryAllocations` like Flutter's `State`.
#![cfg(debug_assertions)]

use std::{cell::RefCell, rc::Rc};

use incular_config::{Constraints, EdgeInsets};
use incular_core::{
    Size,
    memory::allocations::{
        AllocationSubscription, MemoryAllocations, ObjectEvent, ObjectEventKind,
    },
};
use incular_widgets::{Padding, SizedBox, StatefulBuilder, Widget, internal::WidgetTree};

fn record_state_events() -> (Rc<RefCell<Vec<ObjectEvent>>>, AllocationSubscription) {
    let events = Rc::new(RefCell::new(Vec::new()));
    let listener = MemoryAllocations::current().add_listener({
        let events = events.clone();
        move |event| {
            if event.library == "widgets" && event.class_name == "State" {
                events.borrow_mut().push(event);
            }
        }
    });
    (events, listener)
}

#[test]
fn state_is_created_once_and_the_build_reads_inherited_values() {
    let (events, _listener) = record_state_events();
    let builds = Rc::new(RefCell::new(Vec::new()));
    let child: Widget = StatefulBuilder::new({
        let builds = builds.clone();
        move |context, _| {
            builds
                .borrow_mut()
                .push(context.depend_on::<u32>().unwrap());
            SizedBox::shrink().into()
        }
    })
    .into();
    let scope = |value| {
        Widget::environment_scope_with_notification(value, child.clone(), |old, new| old != new)
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scope(3_u32)).unwrap();
    let bounds = Constraints::tight(Size::new(100., 100.));
    tree.layout(bounds).unwrap();
    tree.layout(bounds).unwrap();
    assert_eq!(*builds.borrow(), [3]);

    tree.update(root, scope(4)).unwrap();
    tree.layout(bounds).unwrap();
    assert_eq!(*builds.borrow(), [3, 4]);
    let kinds: Vec<_> = events.borrow().iter().map(|event| event.kind).collect();
    assert_eq!(kinds, [ObjectEventKind::Created]);
}

#[test]
fn state_allocation_survives_update_and_disposes_when_replaced() {
    let (events, _listener) = record_state_events();
    let pane = || Widget::from(StatefulBuilder::new(|_, _| SizedBox::shrink().into()));
    let descriptor = pane();
    assert!(events.borrow().is_empty());
    let scoped = |child: Widget| Padding::new(EdgeInsets::ZERO, child).into();
    let mut tree = WidgetTree::new();
    let root = tree.mount(scoped(descriptor.clone())).unwrap();
    let bounds = Constraints::tight(Size::new(100., 100.));
    tree.layout(bounds).unwrap();
    assert_eq!(events.borrow().len(), 1);
    let created = events.borrow()[0];
    assert_eq!(created.kind, ObjectEventKind::Created);

    tree.update(root, scoped(pane())).unwrap();
    tree.layout(bounds).unwrap();
    assert_eq!(*events.borrow(), [created]);

    tree.update(root, scoped(SizedBox::shrink().into()))
        .unwrap();
    tree.layout(bounds).unwrap();
    assert_eq!(events.borrow().len(), 2);
    let disposed = events.borrow()[1];
    assert_eq!(disposed.kind, ObjectEventKind::Disposed);
    assert_eq!(disposed.id, created.id);
    drop(descriptor);
    assert_eq!(events.borrow().len(), 2);
}
