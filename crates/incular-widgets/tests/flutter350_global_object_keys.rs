//! Allocation identity, marker namespaces and real global adoption.

use std::{
    hash::{DefaultHasher, Hash, Hasher},
    rc::Rc,
};

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Size};
use incular_widgets::{
    Column, Directionality, GlobalObjectKey, PageController, PageView, Widget,
    internal::{Key, TreeError, WidgetTree},
};

fn hash(key: &GlobalObjectKey) -> u64 {
    let mut state = DefaultHasher::new();
    key.hash(&mut state);
    state.finish()
}

fn layout(tree: &mut WidgetTree) {
    tree.layout(Constraints::tight(Size::new(100., 100.)))
        .unwrap();
}

fn child(key: GlobalObjectKey) -> Widget {
    Widget::box_(Size::new(10., 10.), Color::WHITE).with_key(key)
}

#[test]
fn global_object_keys_use_pointer_identity_and_separate_class_and_state_types() {
    struct TestState;
    struct MyGlobalObjectKey;

    let object = Rc::new(1_u64);
    let key = GlobalObjectKey::new(object.clone());
    let alias = GlobalObjectKey::new(object.clone());
    let equal_value = GlobalObjectKey::new(Rc::new(1_u64));
    assert_eq!(key, alias);
    assert_eq!(hash(&key), hash(&alias));
    assert_ne!(key, equal_value);

    let typed = GlobalObjectKey::for_state::<TestState>(object.clone());
    let class = GlobalObjectKey::for_class::<MyGlobalObjectKey>(object.clone());
    let both = GlobalObjectKey::for_class_and_state::<MyGlobalObjectKey, TestState>(object.clone());
    assert_ne!(key, typed);
    assert_ne!(typed, class);
    assert_ne!(typed, both);
    assert_ne!(class, both);
    assert_eq!(
        both,
        GlobalObjectKey::for_class_and_state::<MyGlobalObjectKey, TestState>(object)
    );

    for (key, label) in [
        (key, "GlobalObjectKey"),
        (typed, "GlobalObjectKey<TestState>"),
        (class, "MyGlobalObjectKey"),
        (both, "MyGlobalObjectKey<TestState>"),
    ] {
        let formatted = key.to_string();
        assert_eq!(formatted, format!("{key:?}"));
        let suffix = formatted.strip_prefix(&format!("[{label} u64#")).unwrap();
        let id = suffix.strip_suffix(']').unwrap();
        assert_eq!(id.len(), 5);
        assert!(id.chars().all(|ch| ch.is_ascii_hexdigit()));
    }
}

#[test]
fn rebuilding_with_an_alias_adopts_the_same_widget_and_diagnoses_duplicate_claims() {
    let object = Rc::new(String::from("retained"));
    let key = GlobalObjectKey::new(object.clone());
    let retained_key: Key = key.clone().into();
    let mut tree = WidgetTree::new();
    let left = Widget::from(Column::new([child(key)])).with_key("left");
    let right = Widget::from(Column::new(Vec::<Widget>::new())).with_key("right");
    let root = tree.mount(Column::new([left, right]).into()).unwrap();
    layout(&mut tree);
    let old = tree.element_with_key(&retained_key).unwrap();
    let old_parent = tree.parent(old).unwrap();
    let render = tree.render_id(old);

    let alias = GlobalObjectKey::new(object.clone());
    let right = Widget::from(Column::new([child(alias.clone())])).with_key("right");
    tree.update(root, Column::new([right.clone()]).into())
        .unwrap();
    layout(&mut tree);
    assert_eq!(tree.element_with_key(&retained_key), Some(old));
    assert_eq!(tree.render_id(old), render);
    assert_eq!(tree.parent(old), tree.element_with_key(&"right".into()));
    assert!(!tree.element_exists(old_parent));

    let duplicates = Column::new([right, child(GlobalObjectKey::new(object))]);
    assert!(matches!(
        tree.update(root, duplicates.into()),
        Err(TreeError::DuplicateGlobalKey { key, .. }) if key == retained_key
    ));
    assert_eq!(tree.element_with_key(&retained_key), Some(old));
}

#[test]
fn page_delegate_wrappers_do_not_claim_global_object_keys_twice() {
    let first = GlobalObjectKey::new(Rc::new(1_u64));
    let second = GlobalObjectKey::new(Rc::new(2_u64));
    let first_key: Key = first.clone().into();
    let second_key: Key = second.clone().into();
    let controller = PageController::new();
    let pages = PageView::new([child(first), child(second)]).controller(controller.clone());
    let mut tree = WidgetTree::new();
    tree.mount(Directionality::new(TextDirection::Ltr, pages).into())
        .unwrap();
    layout(&mut tree);
    assert_eq!(controller.page(), Some(0.));
    assert!(tree.element_with_key(&first_key).is_some());
    assert!(controller.jump_to_page(1));
    layout(&mut tree);
    assert_eq!(controller.page(), Some(1.));
    assert!(tree.element_with_key(&second_key).is_some());
}

#[test]
fn the_registry_does_not_keep_the_object_alive_after_its_mounted_key_is_gone() {
    let shared = Rc::new(String::from("one live allocation"));
    let weak = Rc::downgrade(&shared);
    let key = GlobalObjectKey::new(shared.clone());
    let mut tree = WidgetTree::new();
    tree.mount(child(key)).unwrap();
    layout(&mut tree);
    drop(shared);
    assert!(
        weak.upgrade().is_some(),
        "the live widget still owns the object"
    );
    drop(tree);
    assert!(
        weak.upgrade().is_none(),
        "the weak registry is not an owner"
    );
}
