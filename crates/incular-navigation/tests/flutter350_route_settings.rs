use std::sync::Arc;

use incular_navigation::{Navigator, Route, RouteScopeKey, RouteSettings};
use incular_widgets::SizedBox;
use serde_json::json;

/// routes_test.dart:123
#[test]
fn the_route_settings_description_is_one_line() {
    let settings = RouteSettings::new("A");
    let description = format!("{settings:?}");
    assert!(!description.is_empty());
    assert!(description.starts_with("RouteSettings"));
    assert!(description.contains("\"A\""));
    assert_eq!(description.lines().count(), 1);
}

/// routes_test.dart:128
#[test]
fn settings_default_to_no_arguments_and_preserve_the_same_application_object() {
    struct Opaque {
        code: u32,
    }

    let navigator = Navigator::new();
    let default = RouteSettings::new("A");
    assert!(default.raw_arguments().is_null());
    assert!(default.shared_arguments::<Opaque>().is_none());

    let argument = Arc::new(Opaque { code: 37 });
    let settings = RouteSettings::new("A").with_shared_arguments(argument.clone());
    let copy = settings.clone();
    assert_eq!(copy, settings);
    navigator.push(Route::new("ignored", SizedBox::shrink()).settings(settings));
    let current = navigator.current().unwrap();
    let actual = current.settings.shared_arguments::<Opaque>().unwrap();
    assert!(Arc::ptr_eq(&actual, &argument));
    assert_eq!(actual.code, 37);
    assert!(current.settings.shared_arguments::<u32>().is_none());
}

#[test]
fn in_memory_arguments_cannot_silently_disappear_into_persisted_settings() {
    let scope = RouteScopeKey::new("settings-scope").unwrap();
    let settings = RouteSettings::new("/settings")
        .restoration_scope(scope.clone())
        .with_shared_arguments(Arc::new(42_u64));
    let err = serde_json::to_value(&settings).unwrap_err();
    assert!(
        err.to_string()
            .contains("in-memory route arguments cannot be serialized")
    );

    let serializable = settings.with_arguments(&json!({"tab":2})).unwrap();
    assert!(serializable.shared_arguments::<u64>().is_none());
    let wire = serde_json::to_value(&serializable).unwrap();
    assert_eq!(
        wire,
        json!({"name":"/settings","arguments":{"tab":2},"restoration_scope":"settings-scope"})
    );
    let restored: RouteSettings = serde_json::from_value(wire).unwrap();
    assert_eq!(restored, serializable);
}
