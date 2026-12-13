use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_widgets::{
    WidgetState::{Hovered, Pressed, Selected},
    WidgetStates, WidgetStatesController,
};

#[test]
fn constructor_owns_an_empty_or_initial_set() {
    assert_eq!(WidgetStatesController::new().value(), WidgetStates::new());
    assert_eq!(
        WidgetStatesController::with_value(WidgetStates::new()).value(),
        WidgetStates::new()
    );
    let initial = WidgetStates::new().with(Selected);
    let controller = WidgetStatesController::with_value(initial);
    assert_eq!(controller.value(), initial);
    assert!(controller.update(Selected, false));
    assert_eq!(controller.value(), WidgetStates::new());
    assert!(initial.contains(Selected));
}

#[test]
fn observers_only_see_changes_and_can_be_removed() {
    let controller = WidgetStatesController::new();
    let notifications = Rc::new(RefCell::new(Vec::new()));
    let subscription = controller.add_listener({
        let controller = controller.clone();
        let notifications = notifications.clone();
        move || notifications.borrow_mut().push(controller.value())
    });

    for (state, add, expected, count) in [
        (Selected, true, &[Selected][..], 1),
        (Selected, true, &[Selected], 1),
        (Hovered, false, &[Selected], 1),
        (Selected, false, &[], 2),
        (Hovered, true, &[Hovered], 3),
        (Hovered, true, &[Hovered], 3),
        (Pressed, true, &[Hovered, Pressed], 4),
        (Selected, true, &[Hovered, Pressed, Selected], 5),
        (Selected, false, &[Hovered, Pressed], 6),
        (Selected, false, &[Hovered, Pressed], 6),
        (Pressed, false, &[Hovered], 7),
        (Hovered, false, &[], 8),
    ] {
        controller.update(state, add);
        assert!(controller.value().iter().eq(expected.iter().copied()));
        assert_eq!(notifications.borrow().len(), count);
        let seen = *notifications.borrow().last().unwrap();
        assert!(seen.iter().eq(expected.iter().copied()));
    }

    drop(subscription);
    assert!(controller.update(Selected, true));
    assert!(controller.value().contains(Selected));
    assert_eq!(notifications.borrow().len(), 8);
}

#[test]
fn an_unchanged_member_does_not_notify_from_a_nonempty_initial_value() {
    let controller = WidgetStatesController::with_value(WidgetStates::new().with(Selected));
    let notifications = Rc::new(Cell::new(0));
    let _subscription = controller.add_listener({
        let notifications = notifications.clone();
        move || notifications.set(notifications.get() + 1)
    });
    assert!(!controller.update(Selected, true));
    assert_eq!(controller.value(), WidgetStates::new().with(Selected));
    assert_eq!(notifications.get(), 0);
    assert!(controller.update(Selected, false));
    assert_eq!(controller.value(), WidgetStates::new());
    assert_eq!(notifications.get(), 1);
}

#[cfg(debug_assertions)]
#[test]
fn reports_one_typed_allocation_and_disposal_across_clones() {
    use incular_core::memory::allocations::{MemoryAllocations, ObjectEventKind};
    let events = Rc::new(RefCell::new(Vec::new()));
    let _observe = MemoryAllocations::current().add_listener({
        let events = events.clone();
        move |event| {
            if event.class_name == "WidgetStatesController" {
                events.borrow_mut().push(event);
            }
        }
    });
    let controller = WidgetStatesController::new();
    let alias = controller.clone();
    assert_eq!(events.borrow().len(), 1);
    alias.dispose();
    assert_eq!(events.borrow().len(), 2);
    drop((controller, alias));
    let events = events.borrow();
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].kind, ObjectEventKind::Created);
    assert_eq!(events[1].kind, ObjectEventKind::Disposed);
    assert_eq!(events[0].id, events[1].id);
    assert!(events.iter().all(|event| event.library == "widgets"));
}

#[test]
fn a_mounted_reader_updates_only_when_the_ordered_value_changes() {
    use incular_config::Constraints;
    use incular_core::Size;
    use incular_widgets::{Builder, SizedBox, Widget, internal::WidgetTree};

    let controller = WidgetStatesController::new();
    let builds = Rc::new(RefCell::new(Vec::new()));
    let widget: Widget = Builder::new({
        let controller = controller.clone();
        let builds = builds.clone();
        move |_| {
            builds
                .borrow_mut()
                .push(controller.value().iter().collect::<Vec<_>>());
            SizedBox::shrink().into()
        }
    })
    .into();
    let mut tree = WidgetTree::new();
    tree.mount(widget).unwrap();
    let bounds = Constraints::tight(Size::new(40., 40.));
    tree.layout(bounds).unwrap();
    assert_eq!(*builds.borrow(), [vec![]]);
    assert!(controller.update(Hovered, true));
    tree.layout(bounds).unwrap();
    assert!(!controller.update(Hovered, true));
    tree.layout(bounds).unwrap();
    assert!(controller.update(Pressed, true));
    tree.layout(bounds).unwrap();
    assert!(controller.set_value([Pressed, Hovered].into_iter().collect()));
    tree.layout(bounds).unwrap();
    assert_eq!(
        *builds.borrow(),
        [
            vec![],
            vec![Hovered],
            vec![Hovered, Pressed],
            vec![Pressed, Hovered]
        ]
    );
}
