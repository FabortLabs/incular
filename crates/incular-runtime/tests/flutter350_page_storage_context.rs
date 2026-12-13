//! Flutter's PageStorageBucket reads and writes from a mounted route context.
use std::{cell::RefCell, rc::Rc};

use incular_config::Constraints;
use incular_core::{KeyHandle, Size, ValueKey, ValueNotifier};
use incular_runtime::Runtime;
use incular_widgets::{
    Builder, Center, PageStorage, PageStorageBucket, PageStorageIdentifier, PageStorageKey, Text,
    Widget, WidgetsApp,
};
use serde_json::Value;

fn draw(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
}

#[test]
fn widget_key_address_reads_the_latest_value_on_the_same_retained_route() {
    let value = ValueNotifier::new(0_i32);
    let key = PageStorageKey::new("builderKey");
    let results = Rc::new(RefCell::new(Vec::new()));
    let home: Widget = Builder::new({
        let value = value.clone();
        let results = results.clone();
        move |context| {
            let value = value.value();
            let bucket = PageStorage::of(context);
            assert!(bucket.write_state_for_context(context, None, value));
            results
                .borrow_mut()
                .push(bucket.read_state_for_context(context, None));
            Center::new(Text::new(format!("storedValue: {value}"))).into()
        }
    })
    .into();
    let mut runtime = Runtime::new(WidgetsApp::new(home.with_key(key.clone())).into()).unwrap();
    draw(&mut runtime);
    let element = runtime
        .tree()
        .element_with_key(&key.clone().into())
        .unwrap();
    value.set_value(1);
    draw(&mut runtime);
    assert_eq!(runtime.tree().element_with_key(&key.into()), Some(element));
    assert_eq!(
        *results.borrow(),
        [Some(Value::from(0)), Some(Value::from(1))]
    );
}

#[test]
fn explicit_identifier_survives_replacing_an_ordinary_widget_key() {
    let key = ValueNotifier::new("Key one");
    let value = ValueNotifier::new(0_i32);
    let results = Rc::new(RefCell::new(Vec::new()));
    let home = Builder::new({
        let key = key.clone();
        let value = value.clone();
        let results = results.clone();
        move |_| {
            let value = value.clone();
            let results = results.clone();
            let child: Widget = Builder::new(move |context| {
                let value = value.value();
                let bucket = PageStorage::of(context);
                let identifier = || Some(KeyHandle::new(ValueKey::new(123_i32)));
                let previous = bucket.read_state_for_context(context, identifier());
                assert!(!bucket.write_state_for_context(context, None, -1));
                assert_eq!(bucket.read_state_for_context(context, None), None);
                bucket.write_state_for_context(context, identifier(), value);
                let current = bucket.read_state_for_context(context, identifier());
                results.borrow_mut().push((previous, current));
                Center::new(Text::new(format!("storedValue: {value}"))).into()
            })
            .into();
            child.with_key(key.value())
        }
    });
    let mut runtime = Runtime::new(WidgetsApp::new(home).into()).unwrap();
    draw(&mut runtime);
    let previous = runtime.tree().element_with_key(&"Key one".into()).unwrap();
    key.set_value("Key two");
    draw(&mut runtime);
    assert!(runtime.tree().element_with_key(&"Key one".into()).is_none());
    assert_ne!(
        runtime.tree().element_with_key(&"Key two".into()).unwrap(),
        previous
    );
    value.set_value(1);
    draw(&mut runtime);
    assert_eq!(
        *results.borrow(),
        [
            (None, Some(Value::from(0))),
            (Some(Value::from(0)), Some(Value::from(0))),
            (Some(Value::from(0)), Some(Value::from(1))),
        ]
    );
}

#[test]
fn nested_scope_stops_the_chain_and_explicit_keys_have_a_separate_namespace() {
    let bucket = PageStorageBucket::default();
    let scope = PageStorageKey::new("scope");
    let outer = PageStorageKey::new("ignored");
    let leaf = PageStorageKey::new(ValueKey::new(123_i32));
    let child: Widget = Builder::new({
        let scope = scope.clone();
        let leaf = leaf.clone();
        move |context| {
            let bucket = PageStorage::of(context);
            assert_eq!(
                PageStorageIdentifier::from_context(context).unwrap().keys(),
                [leaf.clone(), scope.clone()]
            );
            let override_id = || Some(KeyHandle::new(ValueKey::new(123_i32)));
            bucket.write_state_for_context(context, None, 7);
            bucket.write_state_for_context(context, override_id(), 8);
            assert_eq!(
                bucket.read_state_for_context(context, None),
                Some(Value::from(7))
            );
            assert_eq!(
                bucket.read_state_for_context(context, override_id()),
                Some(Value::from(8))
            );
            Text::new("scoped").into()
        }
    })
    .into();
    let nested = Widget::from(PageStorage::with_bucket(
        bucket.clone(),
        child.with_key(leaf.clone()),
    ))
    .with_key(scope.clone());
    let home = Widget::from(Center::new(nested)).with_key(outer.clone());
    let mut runtime = Runtime::new(WidgetsApp::new(home).into()).unwrap();
    draw(&mut runtime);
    assert_eq!(
        bucket.read_state(vec![leaf.clone(), scope.clone(), outer]),
        None
    );
    assert_eq!(bucket.read_state(vec![leaf, scope]), Some(Value::from(7)));
}

#[test]
fn route_buckets_survive_covering_a_route_but_not_popping_it() {
    let visits = Rc::new(RefCell::new(Vec::new()));
    let file_key = || Some(KeyHandle::from("file"));
    let app = WidgetsApp::new(Builder::new(move |context| {
        let bucket = PageStorage::of(context);
        bucket.write_state_for_context(context, file_key(), "home");
        Text::new("home").into()
    }))
    .route("/file", {
        let visits = visits.clone();
        move || {
            let visits = visits.clone();
            Builder::new(move |context| {
                let bucket = PageStorage::of(context);
                let old = bucket.read_state_for_context(context, file_key());
                if old.is_none() {
                    visits.borrow_mut().push(bucket.clone());
                    bucket.write_state_for_context(context, file_key(), "file");
                } else {
                    assert_eq!(old, Some(Value::from("file")));
                }
                Text::new("file").into()
            })
            .into()
        }
    });
    let controller = app.controller();
    let mut runtime = Runtime::new(app.into()).unwrap();
    draw(&mut runtime);
    controller.push_route("/file").unwrap();
    draw(&mut runtime);
    controller.push_route("/file").unwrap();
    draw(&mut runtime);
    assert!(controller.dispatch_back());
    draw(&mut runtime);
    assert!(controller.dispatch_back());
    draw(&mut runtime);
    controller.push_route("/file").unwrap();
    draw(&mut runtime);
    let visits = visits.borrow();
    assert_eq!(visits.len(), 3);
    for (i, bucket) in visits.iter().enumerate() {
        assert!(!visits[..i].contains(bucket));
        assert_eq!(
            bucket.read_state(PageStorageIdentifier::explicit("file")),
            Some(Value::from("file"))
        );
    }
}
