//! Check lifetime-sensitive reads without removing explicitly detached values.
use std::{cell::RefCell, collections::HashMap, fmt::Debug, rc::Rc};

use incular_core::{RestorationBackend, RestorationKey, RestorationScope};
use incular_runtime::{
    Restorable, RestorableDateTime, RestorableDateTimeN, RestorableEnum, RestorableEnumN,
    RestorableTextEditingController, RestorableValueAccessError as Error, RestorationDateTime,
    RestorationPropertyRegistry, RestorationRegistrationError,
};
use incular_text::TextEditingValue;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};

#[derive(Default)]
struct Store(RefCell<HashMap<Vec<RestorationKey>, Value>>);

impl RestorationBackend for Store {
    fn read_value(&self, key: &[RestorationKey]) -> Option<Value> {
        self.0.borrow().get(key).cloned()
    }

    fn write_value(&self, key: &[RestorationKey], value: Value) {
        self.0.borrow_mut().insert(key.to_vec(), value);
    }

    fn remove_value(&self, key: &[RestorationKey]) {
        self.0.borrow_mut().remove(key);
    }
}

fn key(name: &str) -> RestorationKey {
    RestorationKey::new(name).unwrap()
}

fn scope() -> RestorationScope {
    RestorationScope::root(Rc::new(Store::default()))
}

fn check_value<T>(registry: &RestorationPropertyRegistry, name: &str, value: T)
where
    T: Clone + Debug + PartialEq + Serialize + DeserializeOwned + 'static,
{
    let property = Restorable::detached(key(name), value.clone());
    assert_eq!(property.get(), value);
    assert_eq!(property.get_registered(), Err(Error::Unregistered));
    registry
        .register(&property, key(name), value.clone())
        .unwrap();
    assert_eq!(property.get_registered(), Ok(value));
    assert!(property.set_enabled(false), "disabling does not unregister");
    assert!(property.get_registered().is_ok());
    let alias = property.clone();
    property.dispose().unwrap();
    assert_eq!(alias.get_registered(), Err(Error::Disposed));
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct CustomValue {
    message: String,
    revision: u32,
}

#[test]
fn primitive_nullable_and_custom_values_are_checked_at_the_live_registration() {
    let registry = RestorationPropertyRegistry::new(scope());
    check_value(&registry, "int", 1_i64);
    check_value(&registry, "double", 1.5_f64);
    check_value(&registry, "num", serde_json::Number::from(2));
    check_value(&registry, "string", "hello".to_owned());
    check_value(&registry, "bool", true);
    check_value(&registry, "nullable-int", Some(2_i64));
    check_value(&registry, "nullable-double", Some(2.5_f64));
    check_value(
        &registry,
        "nullable-num",
        Some(serde_json::Number::from_f64(2.5).unwrap()),
    );
    check_value(&registry, "nullable-string", Some("available".to_owned()));
    check_value(&registry, "nullable-bool", None::<bool>);
    check_value(
        &registry,
        "custom",
        CustomValue {
            message: "restored".into(),
            revision: 1,
        },
    );
}

#[test]
fn dropping_and_recreating_a_registry_changes_access_without_erasing_the_checkpoint() {
    let scope = scope();
    let id = key("number");
    scope.set_json(&id, json!(42));
    let property = Restorable::detached(id.clone(), 1_i64);
    let alias = property.clone();
    {
        let owner = RestorationPropertyRegistry::new(scope.clone());
        owner.register(&property, id.clone(), 0).unwrap();
        assert_eq!(alias.get_registered(), Ok(42));
        assert!(property.set(75));
        assert_eq!(alias.get_registered(), Ok(75));
    }
    assert_eq!(alias.get_registered(), Err(Error::Unregistered));
    assert!(alias.set(90));
    assert_eq!(property.get(), 90);
    assert_eq!(scope.get_json(&id), Some(json!(75)));

    let owner = RestorationPropertyRegistry::new(scope.clone());
    owner.register(&property, id.clone(), 0).unwrap();
    assert_eq!(alias.get_registered(), Ok(75));
    property.remove();
    assert_eq!(alias.get_registered(), Err(Error::Unregistered));
    assert_eq!(scope.get_json(&id), None);
    alias.dispose().unwrap();
    assert_eq!(property.get_registered(), Err(Error::Disposed));
    assert_eq!(
        owner.register(&property, id, 0),
        Err(RestorationRegistrationError::Disposed)
    );
}

#[test]
fn dates_enums_and_editing_controllers_obey_the_same_access_check() {
    let scope = scope();
    let date = RestorationDateTime::from_unix_millis(1234).unwrap();
    let day = RestorableDateTime::detached(key("day"), date);
    let nullable_day = RestorableDateTimeN::detached(key("nullable-day"), None);
    assert_eq!(day.get_registered(), Err(Error::Unregistered));
    assert_eq!(nullable_day.get_registered(), Err(Error::Unregistered));
    assert!(day.rebind_scope(Some(scope.clone())));
    assert!(nullable_day.rebind_scope(Some(scope.clone())));
    assert_eq!(day.get_registered(), Ok(date));
    assert_eq!(nullable_day.get_registered(), Ok(None));
    assert!(day.rebind_scope(None));
    assert_eq!(day.get_registered(), Err(Error::Unregistered));
    assert_eq!(day.get(), date);

    let options = [(1_u8, "one"), (2, "two")];
    let ordinary = RestorableEnum::detached(key("choice"), 1, options).unwrap();
    let nullable = RestorableEnumN::detached(key("nullable-choice"), Some(1), options).unwrap();
    assert_eq!(ordinary.get_registered(), Err(Error::Unregistered));
    assert_eq!(nullable.get_registered(), Err(Error::Unregistered));
    scope.set_json(&key("choice"), json!("two"));
    let ordinary = RestorableEnum::from_scope(scope.clone(), key("choice"), 1, options).unwrap();
    let nullable =
        RestorableEnumN::from_scope(scope.clone(), key("nullable-choice"), None, options).unwrap();
    assert_eq!(ordinary.get_registered(), Ok(2));
    assert_eq!(nullable.get_registered(), Ok(None));
    nullable.dispose().unwrap();
    assert_eq!(nullable.get_registered(), Err(Error::Disposed));

    let editor_id = key("editor");
    let editor = RestorableTextEditingController::detached(
        editor_id.clone(),
        TextEditingValue::new("local"),
    );
    assert!(matches!(
        editor.registered_controller(),
        Err(Error::Unregistered)
    ));
    scope.set_json(&editor_id, json!("restored 🌲"));
    assert!(editor.rebind_scope(Some(scope)));
    let controller = editor.registered_controller().unwrap();
    assert_eq!(
        controller.with_value(|value| value.text.clone()),
        "restored 🌲"
    );
    let alias = editor.clone();
    editor.dispose().unwrap();
    assert!(matches!(
        alias.registered_controller(),
        Err(Error::Disposed)
    ));
    assert_eq!(
        controller.with_value(|value| value.text.clone()),
        "restored 🌲"
    );
}

#[test]
fn a_live_owner_can_register_available_values_without_a_persistence_bucket() {
    let id = key("no-bucket");
    let value = Restorable::detached(id.clone(), 0_u32);
    let registry = RestorationPropertyRegistry::detached();
    assert_eq!(value.get_registered(), Err(Error::Unregistered));
    registry.register(&value, id, 24).unwrap();
    assert_eq!(value.get_registered(), Ok(24));
    assert!(value.set(42));
    assert_eq!(value.get_registered(), Ok(42));
    drop(registry);
    assert_eq!(value.get_registered(), Err(Error::Unregistered));
    assert_eq!(value.get(), 42);
}
