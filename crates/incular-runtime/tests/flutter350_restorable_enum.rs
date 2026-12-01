//! Runtime allowlists and primitive wire names of Dart's restorable enums.

use std::{cell::RefCell, collections::HashMap, rc::Rc};

use incular_core::{RestorationBackend, RestorationKey, RestorationScope};
use incular_runtime::{RestorableEnum, RestorableEnumError as Error, RestorableEnumN};
use serde_json::{Value, json};

#[derive(Default)]
struct Backend {
    values: RefCell<HashMap<Vec<RestorationKey>, Value>>,
    writes: std::cell::Cell<usize>,
}

impl RestorationBackend for Backend {
    fn read_value(&self, path: &[RestorationKey]) -> Option<Value> {
        self.values.borrow().get(path).cloned()
    }

    fn write_value(&self, path: &[RestorationKey], value: Value) {
        self.writes.set(self.writes.get() + 1);
        self.values.borrow_mut().insert(path.to_vec(), value);
    }

    fn remove_value(&self, path: &[RestorationKey]) {
        self.values.borrow_mut().remove(path);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Count {
    One,
    Two,
    Three,
    Four,
}

fn choices() -> [(Count, &'static str); 3] {
    [
        (Count::One, "one"),
        (Count::Two, "two"),
        (Count::Three, "three"),
    ]
}

fn scope() -> (Rc<Backend>, RestorationScope, RestorationKey) {
    let store = Rc::new(Backend::default());
    let scope = RestorationScope::root(store.clone());
    (store, scope, RestorationKey::new("count").unwrap())
}

#[test]
fn both_constructors_reject_a_default_outside_the_allowlist_before_writing() {
    let (store, scope, key) = scope();
    assert_eq!(
        RestorableEnum::from_scope(scope.clone(), key.clone(), Count::Four, choices()).err(),
        Some(Error::DefaultNotAllowed)
    );
    assert_eq!(
        RestorableEnumN::from_scope(scope.clone(), key.clone(), Some(Count::Four), choices()).err(),
        Some(Error::DefaultNotAllowed)
    );
    assert_eq!(scope.get_json(&key), None);
    assert_eq!(store.writes.get(), 0);
}

#[test]
fn unknown_assignments_do_not_change_the_live_value_or_checkpoint() {
    let (store, scope, key) = scope();
    let ordinary =
        RestorableEnum::from_scope(scope.clone(), key.clone(), Count::One, choices()).unwrap();
    assert_eq!(ordinary.set(Count::Four), Err(Error::ValueNotAllowed));
    assert_eq!(ordinary.get(), Count::One);
    assert_eq!(scope.get_json(&key), Some(json!("one")));
    assert_eq!(store.writes.get(), 1);

    let key = RestorationKey::new("optional").unwrap();
    let nullable =
        RestorableEnumN::from_scope(scope.clone(), key.clone(), None, choices()).unwrap();
    assert_eq!(nullable.set(Some(Count::Four)), Err(Error::ValueNotAllowed));
    assert_eq!(nullable.get(), None);
    assert_eq!(scope.get_json(&key), Some(Value::Null));

    assert_eq!(nullable.set(Some(Count::Three)), Ok(true));
    assert_eq!(nullable.set(Some(Count::Three)), Ok(false));
    assert_eq!(nullable.get(), Some(Count::Three));
    assert_eq!(scope.get_json(&key), Some(json!("three")));
    assert_eq!(store.writes.get(), 3);
    let fresh = RestorableEnumN::from_scope(scope.clone(), key.clone(), None, choices()).unwrap();
    assert_eq!(fresh.get(), Some(Count::Three));
    assert_eq!(fresh.set(None), Ok(true));
    assert_eq!(scope.get_json(&key), Some(Value::Null));
}

#[test]
fn either_property_rejects_unknown_names_from_saved_state_without_repairing_them() {
    let (store, scope, key) = scope();
    scope.set_json(&key, json!("four"));
    assert_eq!(
        RestorableEnum::from_scope(scope.clone(), key.clone(), Count::One, choices()).err(),
        Some(Error::SavedValueNotAllowed)
    );
    assert_eq!(
        RestorableEnumN::from_scope(scope.clone(), key.clone(), None, choices()).err(),
        Some(Error::SavedValueNotAllowed)
    );
    assert_eq!(scope.get_json(&key), Some(json!("four")));
    assert_eq!(store.writes.get(), 1);

    scope.set_json(&key, Value::Null);
    assert_eq!(
        RestorableEnum::from_scope(scope.clone(), key.clone(), Count::One, choices()).err(),
        Some(Error::SavedValueNotAllowed)
    );
    assert_eq!(
        RestorableEnumN::from_scope(scope, key, Some(Count::Two), choices())
            .unwrap()
            .get(),
        None
    );
    assert_eq!(store.writes.get(), 2);
}

#[test]
fn the_native_name_table_rejects_ambiguous_entries() {
    let (_, _, key) = scope();
    assert_eq!(
        RestorableEnum::detached(
            key.clone(),
            Count::One,
            [(Count::One, "one"), (Count::Two, "one")]
        )
        .err(),
        Some(Error::AmbiguousChoices)
    );
    assert_eq!(
        RestorableEnumN::detached(
            key,
            Some(Count::One),
            [(Count::One, "one"), (Count::One, "two")]
        )
        .err(),
        Some(Error::AmbiguousChoices)
    );
}
