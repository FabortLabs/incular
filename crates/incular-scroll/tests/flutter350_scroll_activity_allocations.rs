//! Flutter 3.50.0's debug activity and drag-controller lifetime events.
#![cfg(debug_assertions)]

use std::{cell::RefCell, rc::Rc};

use incular_core::{
    Offset, PointerDeviceKind,
    memory::allocations::{
        AllocationSubscription, MemoryAllocations, ObjectEvent, ObjectEventKind,
    },
};
use incular_scroll::{ActivityOrigin, ScrollController, ScrollDragDetails};

type Events = Rc<RefCell<Vec<ObjectEvent>>>;

fn observe(
    class_name: &'static str,
    controller: &ScrollController,
) -> (Events, AllocationSubscription) {
    let events = Events::default();
    let captured = events.clone();
    let controller = controller.clone();
    let subscription = MemoryAllocations::current().add_listener(move |event| {
        if event.library == "widgets" && event.class_name == class_name {
            // Reading the controller from a diagnostic must not encounter
            // a held mutable borrow of its state.
            let _ = controller.offset();
            captured.borrow_mut().push(event);
        }
    });
    (events, subscription)
}

fn verify_pair(events: &Events) {
    let events = events.borrow();
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].kind, ObjectEventKind::Created);
    assert_eq!(events[1].kind, ObjectEventKind::Disposed);
    assert_eq!(events[0].id, events[1].id);
}

fn touch() -> ScrollDragDetails {
    ScrollDragDetails::Start {
        source_time: None,
        global_position: Offset::new(50., 50.),
        local_position: Offset::new(50., 50.),
        kind: Some(PointerDeviceKind::Touch),
    }
}

#[test]
fn an_owned_scroll_activity_emits_one_create_and_one_dispose() {
    let controller = ScrollController::new();
    let (events, _subscription) = observe("ScrollActivity", &controller);
    let activity = controller.start_owned_activity(ActivityOrigin::Animation);
    assert_eq!(events.borrow().len(), 1);
    assert!(controller.is_scrolling());
    activity.finish();
    assert!(!controller.is_scrolling());
    verify_pair(&events);
}

#[test]
fn a_drag_contact_disposes_at_release_not_at_the_end_of_its_ballistic_motion() {
    let controller = ScrollController::new();
    let (events, _subscription) = observe("ScrollDragController", &controller);
    let drag = controller.start_owned_drag_activity(touch());
    assert_eq!(events.borrow().len(), 1);
    drag.release_drag_contact();
    assert!(
        drag.is_current(),
        "ballistic motion can retain the owning activity"
    );
    verify_pair(&events);
    drag.release_drag_contact();
    drag.finish();
    verify_pair(&events);
}

#[test]
fn interruption_and_teardown_dispose_the_drag_without_releasing_a_newer_token() {
    let controller = ScrollController::new();
    let (events, _subscription) = observe("ScrollDragController", &controller);
    let old = controller.start_owned_drag_activity(touch());
    assert_eq!(events.borrow().len(), 1);
    let next = controller.start_owned_activity(ActivityOrigin::Animation);
    assert!(!old.is_current());
    assert!(next.is_current());
    verify_pair(&events);
    old.release_drag_contact();
    drop(old);
    assert!(next.is_current());
    next.finish();
    verify_pair(&events);

    events.borrow_mut().clear();
    let drag = controller.start_owned_drag_activity(touch());
    assert!(controller.abort_activity());
    assert!(!drag.is_current());
    verify_pair(&events);
    drop(drag);
    verify_pair(&events);
}
