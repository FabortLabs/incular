//! Local state updates must not silently take another live branch's GlobalKey.

use std::{cell::RefCell, rc::Rc};

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Size};
use incular_widgets::{
    ColoredBox, Container, GlobalKey, SizedBox, Stack, StateSetter, StatefulBuilder, Widget,
    internal::{Key, TreeError, WidgetTree},
};

fn duplicate_kind(error: &TreeError, key: &Key) -> bool {
    match error {
        TreeError::DuplicateGlobalKey { key: actual, .. }
        | TreeError::DuplicateKey { key: actual, .. } => actual == key,
        TreeError::InvalidGeneratedChild { source, .. } => duplicate_kind(source, key),
        _ => false,
    }
}

fn compare_existing_owner_after_a_state_only_duplicate(original_is_container: bool) {
    let global = GlobalKey::with_debug_label("problematic");
    let retained_key = Key::Global(global);
    let requested_key = Rc::new(RefCell::new(Key::Value(0)));
    let captured_setter: Rc<RefCell<Option<StateSetter>>> = Default::default();
    let swap = StatefulBuilder::new({
        let requested_key = requested_key.clone();
        let captured_setter = captured_setter.clone();
        move |_, setter| {
            captured_setter.replace(Some(setter));
            Widget::from(Container::new()).with_key(requested_key.borrow().clone())
        }
    });
    let old_branch = if original_is_container {
        Widget::from(Container::new()).with_key(global)
    } else {
        ColoredBox::new(
            Color::rgba(0, 255, 0, 255),
            Widget::from(SizedBox::new()).with_key(global),
        )
        .into()
    };
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(
            Stack::new([
                swap.into(),
                Widget::from(Container::new()).with_key(1u64),
                old_branch,
            ])
            .text_direction(TextDirection::Ltr)
            .into(),
        )
        .unwrap();
    let constraints = Constraints::tight(Size::new(800., 600.));
    tree.layout(constraints).unwrap();
    let original = tree.element_with_key(&retained_key).unwrap();
    let old_parent = tree.parent(original).unwrap();
    let old_render = tree.render_id(original).unwrap();
    let before = tree.children(root).unwrap().to_vec();

    let setter = captured_setter.take().unwrap();
    assert!(setter.set_state(|| {
        requested_key.replace(retained_key.clone());
    }));
    let layout = tree.layout(constraints);
    assert!(
        captured_setter.borrow().is_some(),
        "local builder really reran"
    );
    let error =
        layout.expect_err("a child-only rebuild must not steal a key from an unchanged sibling");
    assert!(duplicate_kind(&error, &retained_key), "{error}");
    assert_eq!(tree.element_with_key(&retained_key), Some(original));
    assert_eq!(tree.parent(original), Some(old_parent));
    assert_eq!(tree.render_id(original), Some(old_render));
    assert_eq!(tree.children(root).unwrap(), before);
    tree.verify_invariants().unwrap();
}

/// framework_test.dart:951.
#[test]
fn state_only_duplicate_rejects_a_compatible_live_owner() {
    compare_existing_owner_after_a_state_only_duplicate(true);
}

/// framework_test.dart:990.
#[test]
fn state_only_duplicate_rejects_an_incompatible_live_owner() {
    compare_existing_owner_after_a_state_only_duplicate(false);
}
