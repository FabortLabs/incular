//! Date properties: exact signed wire units and debug ownership events.

use std::{cell::RefCell, rc::Rc, sync::Arc};

use incular_core::{
    RestorationKey, RestorationScope,
    time::{Duration, UNIX_EPOCH},
};
use incular_platform::WindowOptions;
use incular_runtime::{
    Application, InMemoryRestorationStore, RestorableDateTime, RestorableDateTimeN,
    RestorationConfig, RestorationDateOutOfRange, RestorationDateTime,
};
use incular_widgets::SizedBox;
use serde_json::{Value, json};

fn key(name: &str) -> RestorationKey {
    RestorationKey::new(name).unwrap()
}

fn date(micros: i64) -> RestorationDateTime {
    RestorationDateTime::from_unix_micros(micros).unwrap()
}

fn store_scope(store: Arc<InMemoryRestorationStore>) -> (Application, RestorationScope) {
    let seen = Rc::new(RefCell::new(None));
    let app = Application::new_with_restoration(
        WindowOptions::default(),
        RestorationConfig::new("org.incular.flutter350.restorable-dates", 1, store),
        {
            let seen = seen.clone();
            move |context| {
                seen.replace(context.restoration_scope());
                SizedBox::shrink().into()
            }
        },
    )
    .unwrap();
    let scope = seen.take().unwrap();
    (app, scope)
}

#[test]
fn positive_and_negative_fractional_millis_match_dart_at_the_epoch() {
    for (micros, millis) in [
        (-1501, -2),
        (-1500, -2),
        (-999, -1),
        (999, 0),
        (1500, 1),
        (1_234_567, 1234),
    ] {
        assert_eq!(date(micros).unix_micros(), micros);
        assert_eq!(date(micros).unix_millis(), millis);
        assert_eq!(serde_json::to_value(date(micros)).unwrap(), json!(millis));
        let reloaded: RestorationDateTime = serde_json::from_value(json!(millis)).unwrap();
        assert_eq!(reloaded.unix_micros(), millis * 1000);
        let instant = date(micros).to_system_time().unwrap();
        assert_eq!(
            RestorationDateTime::from_system_time(instant),
            Ok(date(micros))
        );
    }
    // 100ns is the finest SystemTime step on Windows; still sub-microsecond.
    let just_before_epoch = UNIX_EPOCH - Duration::from_nanos(100);
    assert_eq!(
        RestorationDateTime::from_system_time(just_before_epoch),
        Ok(date(-1))
    );
}

#[test]
fn flutter_date_domain_limits_reject_overflow_and_corrupt_wire_values() {
    for bound in [-8_640_000_000_000_000, 8_640_000_000_000_000] {
        assert_eq!(
            RestorationDateTime::from_unix_millis(bound)
                .unwrap()
                .unix_millis(),
            bound
        );
    }
    for invalid in [
        -8_640_000_000_000_001,
        8_640_000_000_000_001,
        i64::MIN,
        i64::MAX,
    ] {
        assert_eq!(
            RestorationDateTime::from_unix_millis(invalid),
            Err(RestorationDateOutOfRange)
        );
        assert!(serde_json::from_value::<RestorationDateTime>(json!(invalid)).is_err());
    }
    assert!(serde_json::from_value::<RestorationDateTime>(json!(1.5)).is_err());
}

#[test]
fn relaunch_rounds_to_the_wire_time_but_preserves_nullable_dates_and_explicit_null() {
    let storage = Arc::new(InMemoryRestorationStore::new());
    let ordinary = key("ordinary");
    let nullable = key("nullable");
    let explicit_null = key("null");
    let (mut app, scope) = store_scope(storage.clone());

    let value = RestorableDateTime::from_scope(scope.clone(), ordinary.clone(), date(1_234_567));
    let other = RestorableDateTimeN::from_scope(scope.clone(), nullable.clone(), None);
    let none = RestorableDateTimeN::from_scope(scope.clone(), explicit_null.clone(), None);
    assert_eq!(value.get(), date(1_234_567));
    assert_eq!(other.get(), None);
    assert_eq!(none.get(), None);
    assert_eq!(scope.get_json(&ordinary), Some(json!(1234)));
    assert_eq!(scope.get_json(&explicit_null), Some(Value::Null));
    assert!(other.set(Some(date(-1500))));
    assert_eq!(other.get(), Some(date(-1500)));
    assert_eq!(scope.get_json(&nullable), Some(json!(-2)));
    app.shutdown();

    let (_app, scope) = store_scope(storage);
    assert_eq!(
        RestorableDateTime::from_scope(scope.clone(), ordinary, date(0)).get(),
        date(1_234_000)
    );
    assert_eq!(
        RestorableDateTimeN::from_scope(scope.clone(), nullable, None).get(),
        Some(date(-2000))
    );
    assert_eq!(
        RestorableDateTimeN::from_scope(scope, explicit_null, Some(date(0))).get(),
        None
    );
}

#[test]
#[cfg(debug_assertions)]
fn a_nullable_date_dispatches_creation_and_explicit_disposal_once() {
    use incular_core::memory::allocations::{MemoryAllocations, ObjectEventKind};
    use incular_runtime::RestorablePropertyDisposed;

    let events = Rc::new(RefCell::new(Vec::new()));
    let _listener = MemoryAllocations::current().add_listener({
        let events = events.clone();
        move |event| {
            if event.class_name == "RestorableDateTimeN" && event.library == "widgets" {
                events.borrow_mut().push((event.kind, event.id));
            }
        }
    });

    let property = RestorableDateTimeN::detached(key("date"), None);
    let alias = property.clone();
    assert_eq!(events.borrow().len(), 1);
    assert_eq!(events.borrow()[0].0, ObjectEventKind::Created);
    assert_eq!(alias.dispose(), Ok(()));
    assert_eq!(property.dispose(), Err(RestorablePropertyDisposed));
    drop(property);
    drop(alias);
    let events = events.borrow();
    assert_eq!(events.len(), 2);
    assert_eq!(events[1], (ObjectEventKind::Disposed, events[0].1));
}
