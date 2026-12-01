//! Local object identity stays distinct from payload equality during updates.

use std::{
    cell::Cell,
    hash::{DefaultHasher, Hash, Hasher},
    rc::Rc,
};

use incular_config::Constraints;
use incular_core::{Color, KeyHandle, Size};
use incular_widgets::{Column, ObjectKey, Widget, internal::WidgetTree};

fn hash(value: &ObjectKey) -> u64 {
    let mut state = DefaultHasher::new();
    value.hash(&mut state);
    state.finish()
}

#[test]
fn object_key_uses_allocation_identity_instead_of_a_mutable_payload() {
    let a = Rc::new(Cell::new(42));
    let b = Rc::new(Cell::new(42));
    let first = ObjectKey::new(a.clone());
    let alias = ObjectKey::new(a.clone());
    let other = ObjectKey::new(b);
    assert_eq!(format!("{first:?}").lines().count(), 1);
    assert!(format!("{first:?}").starts_with("[ObjectKey#"));
    assert_eq!(first, alias);
    assert_eq!(hash(&first), hash(&alias));
    assert_ne!(first, other);
    assert_eq!(KeyHandle::new(first.clone()), KeyHandle::new(alias.clone()));
    assert_ne!(KeyHandle::new(alias.clone()), KeyHandle::new(other));

    a.set(5);
    drop(a);
    assert_eq!(first, alias);
    assert_eq!(hash(&first), hash(&alias));
    assert_eq!(first.value().downcast_ref::<Cell<i32>>().unwrap().get(), 5);
}

#[test]
fn equal_payloads_reorder_as_two_distinct_retained_elements() {
    let first = ObjectKey::new(Rc::new(42));
    let second = ObjectKey::new(Rc::new(42));
    let first_key = first.clone().into();
    let second_key = second.clone().into();
    let leaf = |key| Widget::box_(Size::new(10., 10.), Color::WHITE).with_key(key);
    let scene = |keys: [ObjectKey; 2]| Widget::from(Column::new(keys.map(leaf)));
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene([first.clone(), second.clone()])).unwrap();
    let viewport = Constraints::tight(Size::new(100., 100.));
    tree.layout(viewport).unwrap();
    let a = tree.element_with_key(&first_key).unwrap();
    let b = tree.element_with_key(&second_key).unwrap();
    assert_ne!(a, b);
    assert_eq!(tree.element_bounds(a).unwrap().origin.y, 0.);
    assert_eq!(tree.element_bounds(b).unwrap().origin.y, 10.);

    tree.update(root, scene([second, first])).unwrap();
    tree.layout(viewport).unwrap();
    assert_eq!(tree.element_with_key(&first_key), Some(a));
    assert_eq!(tree.element_with_key(&second_key), Some(b));
    assert_eq!(tree.element_bounds(a).unwrap().origin.y, 10.);
    assert_eq!(tree.element_bounds(b).unwrap().origin.y, 0.);
}
