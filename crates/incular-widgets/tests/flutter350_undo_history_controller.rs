use std::{cell::Cell, rc::Rc};

use incular_widgets::{UndoHistoryController, UndoHistoryValue};

#[test]
fn on_undo_notifies_only_when_the_current_value_allows_undo() {
    let controller = UndoHistoryController::default();
    let calls = Rc::new(Cell::new(0));
    let _undo = controller.on_undo().add_listener({
        let calls = calls.clone();
        move || calls.set(calls.get() + 1)
    });
    assert!(!controller.undo());
    assert_eq!(calls.get(), 0);
    assert!(controller.set_value(UndoHistoryValue {
        can_undo: true,
        ..UndoHistoryValue::EMPTY
    }));
    assert!(controller.undo());
    assert_eq!(calls.get(), 1);
    assert!(
        controller.value().can_undo,
        "the controller only sends a request"
    );
}

#[test]
fn on_redo_notifies_only_when_the_current_value_allows_redo() {
    let controller = UndoHistoryController::default();
    let calls = Rc::new(Cell::new(0));
    let _redo = controller.on_redo().add_listener({
        let calls = calls.clone();
        move || calls.set(calls.get() + 1)
    });
    assert!(!controller.redo());
    assert_eq!(calls.get(), 0);
    assert!(controller.set_value(UndoHistoryValue {
        can_redo: true,
        ..UndoHistoryValue::EMPTY
    }));
    assert!(controller.redo());
    assert_eq!(calls.get(), 1);
    assert!(controller.value().can_redo);
}

#[test]
fn an_equal_availability_value_does_not_notify_observers() {
    let initial = UndoHistoryValue {
        can_undo: true,
        can_redo: false,
    };
    let controller = UndoHistoryController::new(initial);
    let calls = Rc::new(Cell::new(0));
    let at_callback = Rc::new(Cell::new(UndoHistoryValue::EMPTY));
    let _listener = controller.add_listener({
        let calls = calls.clone();
        let at_callback = at_callback.clone();
        let controller = controller.clone();
        move || {
            calls.set(calls.get() + 1);
            at_callback.set(controller.value());
        }
    });
    assert!(!controller.set_value(initial));
    assert_eq!(calls.get(), 0);
    let changed = UndoHistoryValue {
        can_undo: false,
        can_redo: true,
    };
    assert!(controller.set_value(changed));
    assert_eq!(calls.get(), 1);
    assert_eq!(at_callback.get(), changed);
}
