use std::{cell::Cell, rc::Rc};

use incular_config::Constraints;
use incular_core::Size;
use incular_widgets::{
    Column, GlobalKey, GlobalObjectKey, SizedBox, UniqueWidget, Widget,
    internal::{TreeError, WidgetTree},
};

const VIEW: Size = Size {
    width: 100.,
    height: 100.,
};

struct State {
    mounts: usize,
    value: Cell<u32>,
}

#[test]
fn a_unique_widget_exposes_the_same_state_after_a_global_key_move() {
    let key = GlobalKey::new();
    let created = Rc::new(Cell::new(0));
    let unique = UniqueWidget::new(
        key,
        {
            let created = created.clone();
            move || {
                created.set(created.get() + 1);
                State {
                    mounts: created.get(),
                    value: Cell::new(0),
                }
            }
        },
        |_, _| SizedBox::square(10.).into(),
    );
    let mut tree = WidgetTree::new();
    assert_eq!(unique.key(), key);
    assert!(unique.current_state(&tree).is_none());

    let root = tree
        .mount(Column::new([Widget::from(unique.clone())]).into())
        .unwrap();
    tree.layout(Constraints::tight(VIEW)).unwrap();
    let state = unique.current_state(&tree).unwrap();
    state.value().value.set(37);
    let id = tree.element_with_key(&key.into()).unwrap();
    assert_eq!(tree.parent(id), Some(root));
    assert_eq!(state.value().mounts, 1);
    let wrong_type = UniqueWidget::new(key, || false, |_, _| SizedBox::shrink().into());
    assert!(wrong_type.current_state(&tree).is_none());

    tree.update(
        root,
        Column::new([Column::new([Widget::from(unique.clone())])]).into(),
    )
    .unwrap();
    tree.layout(Constraints::tight(VIEW)).unwrap();
    let moved = unique.current_state(&tree).unwrap();
    assert!(state.same_state(&moved));
    assert_eq!(moved.value().value.get(), 37);
    assert_eq!(tree.element_with_key(&key.into()), Some(id));
    assert_ne!(tree.parent(id), Some(root));
    assert_eq!(created.get(), 1);
    tree.verify_invariants().unwrap();

    tree.update(root, Column::new(Vec::<Widget>::new()).into())
        .unwrap();
    tree.layout(Constraints::tight(VIEW)).unwrap();
    assert!(unique.current_state(&tree).is_none());
    tree.update(root, Column::new([Widget::from(unique.clone())]).into())
        .unwrap();
    tree.layout(Constraints::tight(VIEW)).unwrap();
    let remounted = unique.current_state(&tree).unwrap();
    assert!(!remounted.same_state(&state));
    assert_eq!(remounted.value().mounts, 2);
    assert_eq!(remounted.value().value.get(), 0);
}

#[test]
fn object_backed_uniqueness_is_tree_scoped_and_rejects_duplicate_inflation() {
    let object = Rc::new("one retained identity");
    let object_key = GlobalObjectKey::for_state::<u32>(object.clone());
    let unique = UniqueWidget::new_with_object_key(
        object_key,
        || 42_u32,
        |_, _| SizedBox::square(4.).into(),
    );
    let alias = UniqueWidget::new_with_object_key(
        GlobalObjectKey::for_state::<u32>(object),
        || 99_u32,
        |_, _| SizedBox::square(4.).into(),
    );
    assert_eq!(unique.key(), alias.key());
    let mut left = WidgetTree::new();
    let mut right = WidgetTree::new();
    let left_root = left
        .mount(Column::new([Widget::from(unique.clone())]).into())
        .unwrap();
    right
        .mount(Column::new([Widget::from(alias.clone())]).into())
        .unwrap();
    left.layout(Constraints::tight(VIEW)).unwrap();
    right.layout(Constraints::tight(VIEW)).unwrap();
    let left_state = unique.current_state(&left).unwrap();
    let right_state = unique.current_state(&right).unwrap();
    assert_eq!((*left_state.value(), *right_state.value()), (42, 99));
    assert!(!left_state.same_state(&right_state));

    let result = left.update(
        left_root,
        Column::new([
            Widget::from(unique.clone()),
            Widget::from(Column::new([Widget::from(alias)])),
        ])
        .into(),
    );
    assert!(
        matches!(result, Err(TreeError::DuplicateGlobalKey { .. })),
        "{result:?}"
    );
    assert!(unique.current_state(&left).unwrap().same_state(&left_state));
    left.verify_invariants().unwrap();
}
