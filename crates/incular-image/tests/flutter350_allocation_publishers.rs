#![cfg(debug_assertions)]

use std::{cell::RefCell, rc::Rc};

use incular_core::memory::allocations::{MemoryAllocations, ObjectEvent, ObjectEventKind};
use incular_image::ImageHandle;

fn image() -> ImageHandle {
    ImageHandle::from_rgba8(1, 1, vec![7, 8, 9, 255]).unwrap()
}

fn images() -> Rc<RefCell<Vec<ObjectEvent>>> {
    Rc::new(RefCell::new(Vec::new()))
}

fn observe_into(
    events: Rc<RefCell<Vec<ObjectEvent>>>,
) -> incular_core::memory::allocations::AllocationSubscription {
    MemoryAllocations::current().add_listener(move |event| {
        if event.library == "ui" && event.class_name == "Image" {
            events.borrow_mut().push(event);
        }
    })
}

#[test]
fn actual_image_allocation_events_remain_enabled_until_the_last_observer_leaves() {
    let registry = MemoryAllocations::current();
    let early = images();
    let late = images();
    let first = observe_into(early.clone());
    let second = observe_into(late.clone());
    let created = image();
    assert_eq!(early.borrow().len(), 1);
    assert_eq!(*early.borrow(), *late.borrow());
    assert_eq!(early.borrow()[0].kind, ObjectEventKind::Created);
    let id = early.borrow()[0].id;

    drop(first);
    assert!(registry.has_listeners());
    let duplicate = created.clone();
    drop(created);
    assert_eq!(late.borrow().len(), 1);
    drop(duplicate);
    assert_eq!(early.borrow().len(), 1);
    assert_eq!(late.borrow().len(), 2);
    assert_eq!(late.borrow()[1].kind, ObjectEventKind::Disposed);
    assert_eq!(late.borrow()[1].id, id);

    drop(second);
    assert!(!registry.has_listeners());
    let dormant = image();
    let newer = images();
    let later = observe_into(newer.clone());
    drop(dormant);
    assert!(
        newer.borrow().is_empty(),
        "an unobserved allocation has no event token"
    );
    drop(image());
    assert_eq!(
        newer
            .borrow()
            .iter()
            .map(|event| event.kind)
            .collect::<Vec<_>>(),
        [ObjectEventKind::Created, ObjectEventKind::Disposed]
    );
    drop(later);
    assert!(!registry.has_listeners());
}
