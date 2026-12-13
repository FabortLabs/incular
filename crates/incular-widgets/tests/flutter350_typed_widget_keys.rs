//! Mounted Flutter value-key identity, including the original concrete type.
use std::rc::Rc;

use incular_config::Constraints;
use incular_core::Size;
use incular_widgets::{
    Column, GlobalKey, GlobalObjectKey, ObjectKey, SizedBox, UniqueKey, ValueKey, Widget,
    internal::{Key, WidgetTree},
};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Namespaced(String);

#[test]
fn typed_values_keep_their_namespaces_and_literal_string_compatibility() {
    assert_eq!(
        Key::from(ValueKey::new(3_i32)),
        Key::from(ValueKey::new(3_i32))
    );
    assert_ne!(
        Key::from(ValueKey::new(3_i32)),
        Key::from(ValueKey::new(3_i64))
    );
    assert_ne!(
        Key::from(ValueKey::new(3_i32)),
        Key::from(ValueKey::new(2_i32))
    );
    assert_eq!(Key::from(ValueKey::new(3_u64)), Key::from(3_u64));
    assert_eq!(Key::from(ValueKey::new(String::new())), Key::from(""));
    assert_ne!(
        Key::from(ValueKey::new(Namespaced("".into()))),
        Key::from("")
    );
    assert_eq!(
        Key::from(ValueKey::new(Namespaced("".into()))),
        Key::from(ValueKey::new(Namespaced("".into())))
    );
    let unique = UniqueKey::new();
    assert_ne!(unique, UniqueKey::new());
    assert_eq!(unique, unique);
    assert_eq!(
        Key::from(ValueKey::new(unique)),
        Key::from(ValueKey::new(unique))
    );
    assert_ne!(Key::from(ValueKey::new(unique)), Key::from(unique));

    #[derive(Debug)]
    struct NeverEqual;
    impl PartialEq for NeverEqual {
        fn eq(&self, _: &Self) -> bool {
            false
        }
    }
    let never = Rc::new(NeverEqual);
    assert!(*never != *never);
    assert_eq!(ObjectKey::new(never.clone()), ObjectKey::new(never));
    assert_ne!(
        ObjectKey::new(Rc::new(NeverEqual)),
        ObjectKey::new(Rc::new(NeverEqual))
    );
    let shared = Rc::new(true);
    for diagnostic in [
        format!("{:?}", Key::from(ValueKey::new(true))),
        format!("{unique:?}"),
        format!("{:?}", ObjectKey::new(shared.clone())),
        format!("{:?}", GlobalKey::new()),
        format!("{:?}", GlobalKey::with_debug_label("hello")),
        format!("{:?}", GlobalObjectKey::new(shared)),
    ] {
        assert_eq!(diagnostic.lines().count(), 1, "{diagnostic:?}");
    }
}

#[test]
fn equal_looking_keys_of_different_integer_types_reorder_without_losing_elements() {
    let a = || Key::from(ValueKey::new(3_i32));
    let b = || Key::from(ValueKey::new(3_i64));
    let scene = |flipped: bool| {
        let keys = if flipped { [b(), a()] } else { [a(), b()] };
        Widget::from(Column::new(
            keys.map(|key| Widget::from(SizedBox::square(20.)).with_key(key)),
        ))
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(false)).unwrap();
    let constraints = Constraints::tight(Size::new(100., 100.));
    tree.layout(constraints).unwrap();
    let a_id = tree.element_with_key(&a()).unwrap();
    let b_id = tree.element_with_key(&b()).unwrap();
    assert_ne!(a_id, b_id);
    assert_eq!(tree.element_bounds(a_id).unwrap().origin.y, 0.);
    assert_eq!(tree.element_bounds(b_id).unwrap().origin.y, 20.);

    tree.update(root, scene(true)).unwrap();
    tree.layout(constraints).unwrap();
    assert_eq!(tree.element_with_key(&a()), Some(a_id));
    assert_eq!(tree.element_with_key(&b()), Some(b_id));
    assert_eq!(tree.element_bounds(a_id).unwrap().origin.y, 20.);
    assert_eq!(tree.element_bounds(b_id).unwrap().origin.y, 0.);
    tree.verify_invariants().unwrap();
}

#[test]
fn colliding_typed_value_hashes_do_not_alias_in_the_keyed_middle() {
    #[derive(Clone, Debug, PartialEq, Eq)]
    struct SameHash(u8);
    impl std::hash::Hash for SameHash {
        fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
            state.write_u8(42);
        }
    }
    let key = |value| Key::from(ValueKey::new(SameHash(value)));
    let scene = |values: &[u8]| {
        Widget::from(Column::new(values.iter().map(|&value| {
            Widget::from(SizedBox::square(5.)).with_key(ValueKey::new(SameHash(value)))
        })))
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(&[1, 2, 3, 4, 5, 6, 7, 8, 9, 10])).unwrap();
    let constraints = Constraints::tight(Size::new(100., 100.));
    tree.layout(constraints).unwrap();
    let original = (1..=10)
        .map(|value| tree.element_with_key(&key(value)).unwrap())
        .collect::<Vec<_>>();
    tree.update(root, scene(&[10, 8, 6, 4, 2, 1, 3, 5, 7, 9]))
        .unwrap();
    tree.layout(constraints).unwrap();
    for (index, value) in [10, 8, 6, 4, 2, 1, 3, 5, 7, 9].into_iter().enumerate() {
        let id = original[usize::from(value - 1)];
        assert_eq!(tree.element_with_key(&key(value)), Some(id));
        assert_eq!(tree.element_bounds(id).unwrap().origin.y, index as f32 * 5.);
    }
    tree.verify_invariants().unwrap();
}
