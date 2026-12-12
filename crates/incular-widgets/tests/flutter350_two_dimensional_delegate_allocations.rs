//! Debug lifetime events for the two real two-dimensional child sources.
#![cfg(debug_assertions)]

use std::{cell::RefCell, rc::Rc};

use incular_core::memory::allocations::{MemoryAllocations, ObjectEvent, ObjectEventKind};
use incular_widgets::{ChildVicinity, SizedBox, TwoDimensionalChildDelegate, Widget};

const BUILDER: &str = "TwoDimensionalChildBuilderDelegate";
const LIST: &str = "TwoDimensionalChildListDelegate";

fn track() -> (
    Rc<RefCell<Vec<ObjectEvent>>>,
    incular_core::memory::allocations::AllocationSubscription,
) {
    let events = Rc::new(RefCell::new(Vec::new()));
    let subscription = MemoryAllocations::current().add_listener({
        let events = events.clone();
        move |event| {
            if matches!(event.class_name, BUILDER | LIST) {
                events.borrow_mut().push(event);
            }
        }
    });
    (events, subscription)
}

fn assert_pair(events: &[ObjectEvent], class_name: &str) {
    let [created, disposed] = events else {
        panic!("expected one allocation pair, got {events:?}");
    };
    assert_eq!(created.id, disposed.id);
    assert_eq!(created.library, "widgets");
    assert_eq!(disposed.library, "widgets");
    assert_eq!(created.class_name, class_name);
    assert_eq!(disposed.class_name, class_name);
    assert_eq!(created.kind, ObjectEventKind::Created);
    assert_eq!(disposed.kind, ObjectEventKind::Disposed);
}

#[test]
fn a_builder_source_dispatches_creation_and_disposal() {
    let (events, _observe) = track();
    drop(TwoDimensionalChildDelegate::<Widget>::new(2, 2, |_| None));
    assert_pair(&events.borrow(), BUILDER);
}

#[test]
fn an_eager_list_source_dispatches_only_its_own_creation_and_disposal() {
    let (events, _observe) = track();
    drop(TwoDimensionalChildDelegate::<Widget>::from_rows(vec![]));
    assert_pair(&events.borrow(), LIST);
}

#[test]
fn a_live_shared_source_keeps_its_identity_without_a_second_allocation() {
    let (events, _observe) = track();
    let source =
        TwoDimensionalChildDelegate::from_rows(vec![vec![Widget::from(SizedBox::square(10.))]]);
    let retained = source.clone().add_automatic_keep_alives(false);
    assert_eq!(events.borrow().len(), 1);
    drop(source);
    assert_eq!(events.borrow().len(), 1);
    assert!(retained.build(ChildVicinity::new(0, 0)).is_some());
    drop(retained);
    assert_pair(&events.borrow(), LIST);
}
