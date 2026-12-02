//! Moving a mounted restorable value across an enabled or disabled scope.
use std::{cell::RefCell, collections::HashMap, rc::Rc};

use incular_config::{Constraints, TextDirection};
use incular_core::{
    InputEvent, Offset, PointerPhase, RestorationBackend, RestorationKey, RestorationScope, Size,
    ValueNotifier,
};
use incular_runtime::{RestorableBool, RestorableInt, Runtime};
use incular_widgets::{
    Builder, GestureDetector, HitTestBehavior, RootRestorationScope, RootRestorationState, Text,
    UnmanagedRestorationScope, Widget, current_restoration_scope,
};
use serde_json::Value;

type Persisted = HashMap<Vec<RestorationKey>, Value>;

#[derive(Default)]
struct Store(RefCell<Persisted>);

impl RestorationBackend for Store {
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

fn key(id: &str) -> RestorationKey {
    RestorationKey::new(id).unwrap()
}

fn source(store: Rc<Store>) -> RootRestorationState {
    RootRestorationState::Ready(Some(RestorationScope::root(store)))
}

fn restore(target: &ValueNotifier<RootRestorationState>, checkpoint: &Persisted) {
    assert!(target.set_value(source(Rc::new(Store(RefCell::new(checkpoint.clone()))))));
}

fn pump(runtime: &mut Runtime) {
    // Parent and child rebind from their own post-frame effects.
    for _ in 0..4 {
        runtime
            .run_frame(Constraints::tight(Size::new(800., 600.)))
            .unwrap();
    }
}

#[track_caller]
fn check_value(runtime: &Runtime, counter: &RestorableInt, expected: i64) {
    assert_eq!(counter.get(), expected);
    let label = format!("Counter: {expected}");
    assert!(
        runtime
            .tree()
            .semantics()
            .iter()
            .any(|(_, node)| node.label.as_deref() == Some(label.as_str())),
        "the mounted control publishes {label}",
    );
}

fn tap(runtime: &mut Runtime) {
    let element = runtime
        .tree()
        .element_with_key(&"counter gesture".into())
        .unwrap();
    let rect = runtime.tree().element_bounds(element).unwrap();
    let position = rect.origin + Offset::new(3., 3.);
    for phase in [PointerPhase::Down, PointerPhase::Up] {
        let _ = runtime.handle_input(InputEvent::Pointer { phase, position });
    }
}

#[test]
fn restoring_a_snapshot_can_move_a_live_counter_in_and_out_of_its_scope() {
    verify_scope_moves(false);
}

#[test]
fn a_grandparent_restore_also_invalidates_previously_resolved_descendant_scopes() {
    verify_scope_moves(true);
}

fn verify_scope_moves(nested: bool) {
    let initial = Rc::new(Store::default());
    let restoration = ValueNotifier::new(source(initial.clone()));
    let restore_child = RestorableBool::detached(key("childRestorationEnabled"), true);
    let counter = RestorableInt::detached(key("counter"), 0);
    let display = Builder::new({
        let counter = counter.clone();
        move |_| {
            let button = GestureDetector::new(
                Text::new(format!("Counter: {}", counter.get())).text_direction(TextDirection::Ltr),
            )
            .behavior(HitTestBehavior::Opaque)
            .on_tap({
                let counter = counter.clone();
                move || {
                    let _ = counter.set(counter.get() + 1);
                }
            });
            Widget::from(button).with_key("counter gesture")
        }
    });
    let retained = counter
        .bind_to_ambient_scope(display)
        .with_key("retained counter");
    let retained = if nested {
        RestorableBool::detached(key("middle"), false).bind_to_ambient_scope(retained)
    } else {
        retained
    };
    let move_child = Builder::new({
        let restore_child = restore_child.clone();
        move |context| {
            let enabled = restore_child.get();
            let root = current_restoration_scope(context);
            let scope = root
                .filter(|_| enabled)
                .map(|scope| scope.child(key("counter")));
            UnmanagedRestorationScope::with_optional_scope(scope, retained.clone()).into()
        }
    });
    let parent = RootRestorationScope::new("foo", restore_child.bind_to_ambient_scope(move_child));
    let root = RootRestorationScope::with_optional_scope(None, Some("root"), parent)
        .root_state(restoration.clone());
    let mut runtime = Runtime::new(root.into()).unwrap();
    runtime.set_platform_semantics_enabled(true);
    pump(&mut runtime);
    let visible = runtime
        .tree()
        .element_with_key(&"retained counter".into())
        .unwrap();
    check_value(&runtime, &counter, 0);
    tap(&mut runtime);
    pump(&mut runtime);
    check_value(&runtime, &counter, 1);
    let with_child = initial.0.borrow().clone();

    assert!(restore_child.set(false));
    pump(&mut runtime);
    tap(&mut runtime);
    pump(&mut runtime);
    assert!(!restore_child.get());
    check_value(&runtime, &counter, 2);
    let without_child = initial.0.borrow().clone();

    restore(&restoration, &with_child);
    pump(&mut runtime);
    assert!(restore_child.get());
    check_value(&runtime, &counter, 1);
    tap(&mut runtime);
    pump(&mut runtime);
    check_value(&runtime, &counter, 2);

    restore(&restoration, &with_child);
    pump(&mut runtime);
    check_value(&runtime, &counter, 1);
    for _ in 0..5 {
        tap(&mut runtime);
    }
    pump(&mut runtime);
    check_value(&runtime, &counter, 6);

    restore(&restoration, &without_child);
    let mut frames = 0;
    while runtime.frame_requested() {
        assert!(frames < 4, "restore did not settle");
        runtime
            .run_frame(Constraints::tight(Size::new(800., 600.)))
            .unwrap();
        frames += 1;
        // An invalid provisional scope must never publish the stored 1,
        // even in the intermediate frame before the child detaches.
        check_value(&runtime, &counter, 6);
    }
    assert!(frames > 0, "scope replacement should wake the view");
    assert!(!restore_child.get());
    tap(&mut runtime);
    pump(&mut runtime);
    check_value(&runtime, &counter, 7);
    restore(&restoration, &without_child);
    pump(&mut runtime);
    check_value(&runtime, &counter, 7);
    assert_eq!(
        runtime.tree().element_with_key(&"retained counter".into()),
        Some(visible)
    );
}

#[test]
fn a_disabled_root_can_gain_a_scope_without_remounting_the_live_child() {
    let restoration = ValueNotifier::new(RootRestorationState::Ready(None));
    let seen = Rc::new(RefCell::new(Vec::new()));
    let child = Widget::from(Builder::new({
        let seen = seen.clone();
        move |context| {
            seen.borrow_mut().push(current_restoration_scope(context));
            Text::new("hello").text_direction(TextDirection::Ltr).into()
        }
    }))
    .with_key("late restoration child");
    let root = RootRestorationScope::with_optional_scope(None, Some("root-child"), child)
        .root_state(restoration.clone());
    let mut runtime = Runtime::new(root.into()).unwrap();
    runtime.set_platform_semantics_enabled(true);
    pump(&mut runtime);
    assert_eq!(*seen.borrow(), [None]);
    let retained = runtime
        .tree()
        .element_with_key(&"late restoration child".into())
        .unwrap();

    let store = Rc::new(Store::default());
    let native_root = RestorationScope::root(store.clone());
    assert!(restoration.set_value(source(store)));
    pump(&mut runtime);
    let restored = seen.borrow();
    let enabled = restored.last().unwrap().as_ref().unwrap();
    assert!(enabled.same_location(&native_root.child(key("root-child"))));
    assert_eq!(
        runtime
            .tree()
            .element_with_key(&"late restoration child".into()),
        Some(retained)
    );
    assert!(
        runtime
            .tree()
            .semantics()
            .iter()
            .any(|(_, node)| node.label.as_deref() == Some("hello"))
    );
}
