#![cfg(debug_assertions)]

use std::{cell::RefCell, rc::Rc};

use incular_core::memory::allocations::{
    MEMORY_ALLOCATIONS_ENABLED, MemoryAllocations, ObjectEventKind, ObjectLifetime,
};

#[test]
fn owned_debug_lifetime_dispatches_one_create_and_dispose() {
    const { assert!(MEMORY_ALLOCATIONS_ENABLED) };
    let registry = MemoryAllocations::current();
    let log = Rc::new(RefCell::new(Vec::new()));
    assert!(!registry.has_listeners());

    let subscription = registry.add_listener({
        let log = log.clone();
        move |event| log.borrow_mut().push(event)
    });
    assert!(registry.has_listeners());
    let object = ObjectLifetime::new("foundation", "Fixture");
    let id = object.id().unwrap();
    drop(object);
    let expected = [ObjectEventKind::Created, ObjectEventKind::Disposed];
    assert_eq!(
        log.borrow().iter().map(|e| e.kind).collect::<Vec<_>>(),
        expected
    );
    assert!(
        log.borrow()
            .iter()
            .all(|e| e.id == id && e.class_name == "Fixture")
    );
    drop(subscription);
    assert!(!registry.has_listeners());
    drop(ObjectLifetime::new("foundation", "Fixture"));
    assert_eq!(log.borrow().len(), 2);
}

#[test]
fn listeners_added_mid_dispatch_do_not_see_that_event() {
    let global = MemoryAllocations::current();
    let registry = MemoryAllocations::default();
    let event = Rc::new(RefCell::new(None));
    let collector = global.add_listener({
        let event = event.clone();
        move |item| *event.borrow_mut() = Some(item)
    });
    let _object = ObjectLifetime::new("foundation", "Fixture");
    let event = event.borrow().unwrap();
    drop(collector);

    let order = Rc::new(RefCell::new(Vec::new()));
    let late = Rc::new(RefCell::new(Vec::new()));
    let _first = registry.add_listener({
        let order = order.clone();
        let late = late.clone();
        let registry = registry.clone();
        move |_| {
            order.borrow_mut().push("first");
            let order = order.clone();
            late.borrow_mut()
                .push(registry.add_listener(move |_| order.borrow_mut().push("late")));
        }
    });
    assert_eq!(registry.dispatch(event), 0);
    assert_eq!(*order.borrow(), ["first"]);
    order.borrow_mut().clear();
    assert_eq!(registry.dispatch(event), 0);
    assert_eq!(*order.borrow(), ["first", "late"]);
}

#[test]
fn removal_skips_later_listener_and_panics_do_not_truncate_delivery() {
    let registry = MemoryAllocations::current();
    let order = Rc::new(RefCell::new(Vec::new()));
    let removed = Rc::new(RefCell::new(None));
    let first = registry.add_listener({
        let order = order.clone();
        let removed = removed.clone();
        move |_| {
            order.borrow_mut().push("first");
            drop(removed.borrow_mut().take());
            panic!("listener one failed")
        }
    });
    *removed.borrow_mut() =
        Some(registry.add_listener(|_| panic!("removed listener must not run")));
    let second = registry.add_listener({
        let order = order.clone();
        move |_| order.borrow_mut().push("second")
    });
    let bad = registry.add_listener({
        let order = order.clone();
        move |_| {
            order.borrow_mut().push("bad");
            panic!("another listener failed");
        }
    });
    let third = registry.add_listener({
        let order = order.clone();
        move |_| order.borrow_mut().push("third")
    });
    let captured = Rc::new(RefCell::new(None));
    let tap = registry.add_listener({
        let captured = captured.clone();
        move |event| *captured.borrow_mut() = Some(event)
    });
    drop(ObjectLifetime::new("foundation", "Fixture"));
    assert_eq!(&order.borrow()[..4], ["first", "second", "bad", "third"]);
    order.borrow_mut().clear();
    let event = captured.borrow().unwrap();
    assert_eq!(registry.dispatch(event), 2);
    assert_eq!(*order.borrow(), ["first", "second", "bad", "third"]);
    drop((first, second, bad, third, tap));
    assert!(!registry.has_listeners());
}

#[test]
fn notifier_publishers_match_eager_value_and_lazy_change_lifetimes() {
    use incular_core::{ChangeNotifier, ValueNotifier};

    let log = Rc::new(RefCell::new(Vec::new()));
    let _observe = MemoryAllocations::current().add_listener({
        let log = log.clone();
        move |event| log.borrow_mut().push(event)
    });
    let cold = ChangeNotifier::new();
    cold.dispose();
    let change = ChangeNotifier::new();
    assert!(log.borrow().is_empty());
    let value = ValueNotifier::new(true);
    let value_clone = value.clone();
    assert_eq!(log.borrow().len(), 1);
    let listeners = [change.add_listener(|| {}), change.add_listener(|| {})];
    assert_eq!(log.borrow().len(), 2);
    drop(value);
    assert_eq!(log.borrow().len(), 2);
    drop(value_clone);
    change.dispose();
    drop(change);
    drop(listeners);
    let trace = log.borrow();
    assert_eq!(trace.len(), 4);
    assert_eq!(trace[0].class_name, "ValueNotifier");
    assert_eq!(trace[1].class_name, "ChangeNotifier");
    assert_eq!(
        [trace[0].kind, trace[1].kind],
        [ObjectEventKind::Created; 2]
    );
    assert_eq!(
        [trace[2].kind, trace[3].kind],
        [ObjectEventKind::Disposed; 2]
    );
    assert_eq!(trace[0].id, trace[2].id);
    assert_eq!(trace[1].id, trace[3].id);
}

#[test]
fn a_manual_creation_reports_once_without_retaining_or_disposing_the_object() {
    use incular_core::memory::allocations::ObjectAllocation;
    let log = Rc::new(RefCell::new(Vec::new()));
    let _listener = MemoryAllocations::current().add_listener({
        let log = log.clone();
        move |event| log.borrow_mut().push(event)
    });
    let object = ObjectAllocation::new("incular_core::memory", "Fixture");
    let id = object.id().unwrap();
    assert!(log.borrow().is_empty());
    assert!(object.debug_maybe_dispatch_created());
    #[expect(clippy::drop_non_drop, reason = "dropping must not report a disposal")]
    drop(object);
    let seen = log.borrow();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].id, id);
    assert_eq!(seen[0].kind, ObjectEventKind::Created);
    assert_eq!(seen[0].library, "incular_core::memory");
    assert_eq!(seen[0].class_name, "Fixture");
}

#[test]
fn a_manual_creation_uses_the_callers_label_and_object_identity_at_dispatch_time() {
    use incular_core::memory::allocations::ObjectAllocation;

    let registry = MemoryAllocations::current();
    let first = ObjectAllocation::new("library", "class");
    let second = ObjectAllocation::new("library", "class");
    assert!(first.debug_maybe_dispatch_created());
    assert_ne!(first.id(), second.id());

    let log = Rc::new(RefCell::new(Vec::new()));
    let _listener = registry.add_listener({
        let log = log.clone();
        move |event| log.borrow_mut().push(event)
    });
    assert!(
        log.borrow().is_empty(),
        "delivery does not replay earlier events"
    );
    assert!(second.debug_maybe_dispatch_created());
    assert!(first.debug_maybe_dispatch_created());
    let seen = log.borrow();
    assert_eq!(seen.len(), 2);
    assert_eq!(seen[0].id, second.id().unwrap());
    assert_eq!(seen[1].id, first.id().unwrap());
    assert!(seen.iter().all(|event| {
        event.kind == ObjectEventKind::Created
            && event.library == "library"
            && event.class_name == "class"
    }));
}

#[test]
fn a_manual_disposal_does_not_require_a_creation_event() {
    use incular_core::memory::allocations::ObjectAllocation;
    let log = Rc::new(RefCell::new(Vec::new()));
    let _listener = MemoryAllocations::current().add_listener({
        let log = log.clone();
        move |event| log.borrow_mut().push(event)
    });
    let object = ObjectAllocation::new("incular_core::memory", "Fixture");
    assert!(log.borrow().is_empty());
    assert!(object.debug_maybe_dispatch_disposed());
    let id = object.id().unwrap();
    #[expect(clippy::drop_non_drop, reason = "dropping must not report a disposal")]
    drop(object);
    let seen = log.borrow();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].id, id);
    assert_eq!(seen[0].kind, ObjectEventKind::Disposed);
}

#[test]
fn detached_root_and_child_restoration_buckets_publish_owned_lifetimes() {
    use std::collections::BTreeMap;

    use incular_core::{RestorationBackend, RestorationKey, RestorationScope};
    use serde_json::{Value, json};

    #[derive(Default)]
    struct Backend(RefCell<BTreeMap<Vec<RestorationKey>, Value>>);

    impl RestorationBackend for Backend {
        fn read_value(&self, path: &[RestorationKey]) -> Option<Value> {
            self.0.borrow().get(path).cloned()
        }

        fn write_value(&self, path: &[RestorationKey], value: Value) {
            self.0.borrow_mut().insert(path.to_vec(), value);
        }

        fn remove_value(&self, path: &[RestorationKey]) {
            self.0.borrow_mut().remove(path);
        }
    }

    let key = |name| RestorationKey::new(name).unwrap();
    let backend = Rc::new(Backend::default());
    // Parent already exists when the child instrumentation is enabled.
    let parent = RestorationScope::root(backend.clone());
    backend.write_value(&[key("child1"), key("foo")], json!(22));
    let events = Rc::new(RefCell::new(Vec::new()));
    let _observer = MemoryAllocations::current().add_listener({
        let events = events.clone();
        move |event| {
            if event.class_name == "RestorationBucket" {
                events.borrow_mut().push(event);
            }
        }
    });

    let detached = RestorationScope::new(backend.clone(), [key("unattached")]);
    assert_eq!(detached.get_json(&key("foo")), None);
    drop(detached);

    let root = RestorationScope::root(backend);
    assert!(root.is_root());
    drop(root);

    let child = parent.child(key("child1"));
    assert_eq!(child.get_json(&key("foo")), Some(json!(22)));
    let held = child.clone();
    drop(child);
    assert_eq!(events.borrow().len(), 5);
    assert_eq!(held.path(), &[key("child1")]);
    held.set_json(&key("foo"), json!(44));
    drop(held);

    let events = events.borrow();
    assert_eq!(events.len(), 6);
    for pair in events.as_chunks::<2>().0 {
        assert_eq!(pair[0].kind, ObjectEventKind::Created);
        assert_eq!(pair[1].kind, ObjectEventKind::Disposed);
        assert_eq!(pair[0].id, pair[1].id);
        assert!(pair.iter().all(|event| event.library == "services"));
    }
    assert_ne!(events[0].id, events[2].id);
    assert_ne!(events[0].id, events[4].id);
    assert_ne!(events[2].id, events[4].id);
}
