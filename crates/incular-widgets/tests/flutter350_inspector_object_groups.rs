//! Real object identity, weak ownership and grouped inspector disposal.
use std::{cell::Cell, rc::Rc};

use incular_config::TextDirection;
use incular_widgets::{
    FlutterInspectorObjectError as Error, FlutterInspectorObjectId as Id, FlutterInspectorObjects,
    Text, Widget,
};

#[test]
fn null_id_does_not_create_a_lookup_or_disposal_error() {
    let mut registry: FlutterInspectorObjects<Widget> = FlutterInspectorObjects::default();
    registry.dispose_all_groups();
    assert!(registry.to_object(None).unwrap().is_none());
    assert_eq!(registry.to_id(None, "test-group"), None);
    assert_eq!(registry.dispose_id(None, "unknown-group"), Ok(()));
}

#[test]
fn heterogeneous_inspector_values_remain_weak_including_rust_tuples() {
    use std::{
        any::Any,
        time::{Duration, SystemTime},
    };

    let cases: [Rc<dyn Any>; 9] = [
        Rc::new(1_i32),
        Rc::new(1.0_f64),
        Rc::new(String::from("hello")),
        Rc::new(true),
        Rc::new(false),
        Rc::new(()),
        Rc::new(vec![3_i32, 4]),
        Rc::new(SystemTime::UNIX_EPOCH + Duration::from_secs(1_672_531_200)),
        Rc::new((1_i32, 2_i32)),
    ];
    let mut registry: FlutterInspectorObjects = FlutterInspectorObjects::default();
    for value in cases {
        let id = registry.to_id(Some(&value), "first");
        assert_eq!(registry.to_id(Some(&value), "second"), id);
        assert_eq!(Rc::strong_count(&value), 1);
        assert!(Rc::ptr_eq(
            &registry.to_object(id).unwrap().unwrap(),
            &value
        ));
        registry.dispose_group("first");
        assert!(Rc::ptr_eq(
            &registry.to_object(id).unwrap().unwrap(),
            &value
        ));
        drop(value);
        assert!(registry.to_object(id).unwrap().is_none());
        registry.dispose_group("second");
        assert!(matches!(registry.to_object(id), Err(Error::UnknownId)));
    }
}

#[test]
fn a_reference_survives_until_its_last_group_is_disposed() {
    let mut registry = FlutterInspectorObjects::default();
    let a = Rc::new(vec![1, 2]);
    let id = registry.to_id(Some(&a), "group-1");
    assert_eq!(registry.to_id(Some(&a), "group-2"), id);
    assert_eq!(registry.to_id(Some(&a), "group-3"), id);

    registry.dispose_group("group-1");
    registry.dispose_group("group-2");
    registry.dispose_group("unknown");
    let observed = registry.to_object(id).unwrap().unwrap();
    assert!(Rc::ptr_eq(&a, &observed));
    drop(observed);
    registry.dispose_group("group-3");
    assert_eq!(registry.to_object(id), Err(Error::UnknownId));
    assert_eq!(Rc::strong_count(&a), 1);
}

#[test]
fn disposals_are_scoped_to_one_group_and_reject_a_wrong_group() {
    let mut registry = FlutterInspectorObjects::default();
    let a = Rc::new(vec![1, 2]);
    let b = Rc::new(vec![3, 4]);
    let a_id = registry.to_id(Some(&a), "group-1");
    let b_id = registry.to_id(Some(&b), "group-1");
    assert_eq!(registry.to_id(Some(&a), "group-2"), a_id);
    assert_eq!(registry.dispose_id(b_id, "group-2"), Err(Error::NotInGroup));
    assert!(Rc::ptr_eq(&registry.to_object(b_id).unwrap().unwrap(), &b));
    assert_eq!(registry.dispose_id(b_id, "group-1"), Ok(()));
    assert_eq!(registry.to_object(b_id), Err(Error::UnknownId));
    assert_eq!(registry.dispose_id(b_id, "group-1"), Err(Error::UnknownId));
    assert_eq!(registry.dispose_id(a_id, "group-1"), Ok(()));
    assert!(Rc::ptr_eq(&registry.to_object(a_id).unwrap().unwrap(), &a));
    assert_eq!(registry.dispose_id(a_id, "group-2"), Ok(()));
    assert_eq!(registry.to_object(a_id), Err(Error::UnknownId));
}

fn text(label: &str) -> Rc<Widget> {
    Rc::new(Text::new(label).text_direction(TextDirection::Ltr).into())
}

#[test]
fn references_distinguish_actual_widgets_and_keep_repeated_ids_stable() {
    let mut registry = FlutterInspectorObjects::default();
    let (a, b, c, d) = (text("a"), text("b"), text("c"), text("d"));
    let a_id = registry.to_id(Some(&a), "group-1").unwrap();
    let b_id = registry.to_id(Some(&b), "group-2").unwrap();
    let c_id = registry.to_id(Some(&c), "group-3").unwrap();
    let d_id = registry.to_id(Some(&d), "group-1").unwrap();

    assert_eq!(registry.to_id(Some(&a), "group-1"), Some(a_id));
    assert_eq!(registry.to_id(Some(&a), "group-3"), Some(a_id));
    assert_ne!(registry.to_id(Some(&text("a")), "group-1"), Some(a_id));
    assert_ne!(a_id, b_id);
    assert_ne!(a_id, c_id);
    let wire = a_id.to_string();
    assert!(wire.starts_with("inspector-"));
    assert_eq!(wire.parse::<Id>(), Ok(a_id));
    assert_eq!("inspector-01".parse::<Id>(), Err(Error::UnknownId));
    for (id, widget) in [(a_id, &a), (b_id, &b), (c_id, &c), (d_id, &d)] {
        assert!(Rc::ptr_eq(
            &registry.to_object(Some(id)).unwrap().unwrap(),
            widget
        ));
    }

    registry.dispose_group("group-3");
    assert!(Rc::ptr_eq(
        &registry.to_object(Some(a_id)).unwrap().unwrap(),
        &a
    ));
    assert!(matches!(
        registry.to_object(Some(c_id)),
        Err(Error::UnknownId)
    ));
}

#[test]
fn inspector_groups_do_not_keep_application_objects_alive() {
    struct AppObject(Rc<Cell<usize>>);
    impl Drop for AppObject {
        fn drop(&mut self) {
            self.0.set(self.0.get() + 1);
        }
    }

    let dropped = Rc::new(Cell::new(0));
    let object = Rc::new(AppObject(dropped.clone()));
    let weak = Rc::downgrade(&object);
    let mut registry = FlutterInspectorObjects::default();
    let id = registry.to_id(Some(&object), "active-group");
    assert_eq!(Rc::strong_count(&object), 1);

    drop(object);
    assert_eq!(dropped.get(), 1);
    assert!(weak.upgrade().is_none());
    assert!(registry.to_object(id).unwrap().is_none());
    registry.dispose_group("active-group");
    assert!(matches!(registry.to_object(id), Err(Error::UnknownId)));
}

#[test]
fn clearing_references_never_recycles_an_old_or_foreign_token() {
    let mut first = FlutterInspectorObjects::default();
    let mut other = FlutterInspectorObjects::default();
    let object = Rc::new([123]);
    let old = first.to_id(Some(&object), "project");
    let foreign = other.to_id(Some(&object), "project");
    assert_ne!(old, foreign);
    assert_eq!(other.to_object(old), Err(Error::UnknownId));
    first.dispose_all_groups();
    let next = first.to_id(Some(&object), "project");
    assert_ne!(old, next);
    assert_eq!(first.to_object(old), Err(Error::UnknownId));
    assert_eq!(first.to_object(foreign), Err(Error::UnknownId));
}
