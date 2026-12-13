use std::{
    cell::RefCell,
    panic::{AssertUnwindSafe, catch_unwind},
    rc::Rc,
};

use incular_widgets::SnapshotController;

#[test]
fn snapshot_policy_defaults_off_and_notifies_only_when_changed_except_clear() {
    let controller = SnapshotController::new();
    let enabled = SnapshotController::with_allow_snapshotting(true);
    assert!(!controller.allow_snapshotting());
    assert!(enabled.allow_snapshotting());
    assert_ne!(controller, enabled);

    let observed = Rc::new(RefCell::new(Vec::new()));
    let listener = controller.add_listener({
        let observed = observed.clone();
        let controller = controller.clone();
        move || observed.borrow_mut().push(controller.allow_snapshotting())
    });
    let alias = controller.clone();
    assert_eq!(alias, controller);
    assert!(alias.has_listeners());

    alias.set_allow_snapshotting(false);
    assert!(observed.borrow().is_empty());
    alias.clear();
    alias.set_allow_snapshotting(true);
    alias.set_allow_snapshotting(true);
    alias.clear();
    alias.set_allow_snapshotting(false);
    alias.clear();
    assert_eq!(*observed.borrow(), [false, true, true, false, false]);

    drop(listener);
    alias.clear();
    assert_eq!(observed.borrow().len(), 5);
    assert!(!alias.has_listeners());
    alias.dispose();
    assert!(catch_unwind(AssertUnwindSafe(|| controller.clear())).is_err());
}

#[test]
fn disposing_the_controller_detaches_all_its_listener_tokens() {
    let controller = SnapshotController::new();
    let first = controller.add_listener(|| panic!("disposed listener should not run"));
    let second = controller.add_listener(|| panic!("disposed listener should not run"));
    assert!(controller.has_listeners());
    controller.clone().dispose();
    assert!(!controller.has_listeners());
    drop((first, second));
}
