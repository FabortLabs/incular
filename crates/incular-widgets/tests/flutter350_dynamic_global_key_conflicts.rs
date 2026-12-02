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

#[test]
fn two_local_builders_can_transfer_a_key_when_its_previous_owner_relinquishes_it() {
    use std::cell::Cell;

    let constraints = Constraints::tight(Size::new(800., 600.));
    for target_first in [true, false] {
        let key = GlobalKey::new();
        let global = Key::Global(key);
        let target_active = Rc::new(Cell::new(false));
        let source_active = Rc::new(Cell::new(true));
        let target_setter: Rc<RefCell<Option<StateSetter>>> = Default::default();
        let source_setter: Rc<RefCell<Option<StateSetter>>> = Default::default();

        let branch = |slot, active: Rc<Cell<bool>>, state: Rc<RefCell<Option<StateSetter>>>| {
            Widget::from(StatefulBuilder::new(move |_, setter| {
                state.replace(Some(setter));
                if active.get() {
                    Widget::from(Container::new()).with_key(key)
                } else {
                    SizedBox::shrink().into()
                }
            }))
            .with_key(slot as u64)
        };
        let target = branch(1, target_active.clone(), target_setter.clone());
        let source = branch(2, source_active.clone(), source_setter.clone());
        let branches = if target_first {
            [target, source]
        } else {
            [source, target]
        };
        let mut tree = WidgetTree::new();
        tree.mount(
            Stack::new(branches)
                .text_direction(TextDirection::Ltr)
                .into(),
        )
        .unwrap();
        tree.layout(constraints).unwrap();
        let element = tree.element_with_key(&global).unwrap();
        let render = tree.render_id(element).unwrap();
        let target_id = tree.element_with_key(&Key::Value(1)).unwrap();
        let source_id = tree.element_with_key(&Key::Value(2)).unwrap();
        assert_eq!(tree.parent(element), Some(source_id));

        assert!(
            target_setter
                .take()
                .unwrap()
                .set_state(|| target_active.set(true))
        );
        assert!(
            source_setter
                .take()
                .unwrap()
                .set_state(|| source_active.set(false))
        );
        tree.layout(constraints)
            .expect("separate dirty owners can hand off the key");
        assert_eq!(tree.element_with_key(&global), Some(element));
        assert_eq!(tree.render_id(element), Some(render));
        assert_eq!(tree.parent(element), Some(target_id));
        assert_eq!(tree.global_key_count(), 1);
        tree.verify_invariants().unwrap();
    }
}

/// framework_test.dart:1023. A stale child update must not run before its
/// replacement LayoutBuilder. Both new callbacks request the same object key.
#[test]
fn the_updated_layout_builder_reports_duplicate_object_keys_without_a_stale_child_build() {
    use incular_widgets::{Column, GlobalObjectKey, LayoutBuilder, Text};

    let first = GlobalObjectKey::new(Rc::new(String::from("Text1")));
    let second = GlobalObjectKey::new(Rc::new(String::from("Text2")));
    let suspect: Key = second.clone().into();
    let setter: Rc<RefCell<Option<StateSetter>>> = Default::default();
    let log = Rc::new(RefCell::new(Vec::<(bool, usize, Key)>::new()));

    let descriptor = |replacement| {
        let first = first.clone();
        let second = second.clone();
        let log = log.clone();
        let setter = setter.clone();
        Widget::from(LayoutBuilder::new(move |_, _| {
            let specs = if replacement {
                [("Text2", second.clone()), ("Text1", second.clone())]
            } else {
                [("Text1", first.clone()), ("Text2", second.clone())]
            };
            Column::new(specs.into_iter().enumerate().map(|(index, (label, key))| {
                let log = log.clone();
                let setter = setter.clone();
                StatefulBuilder::new(move |_, status| {
                    if index == 1 && !replacement {
                        setter.replace(Some(status));
                    }
                    log.borrow_mut()
                        .push((replacement, index, key.clone().into()));
                    Widget::from(Text::new(label).text_direction(TextDirection::Ltr))
                        .with_key(key.clone())
                })
            }))
            .into()
        }))
    };

    let constraints = Constraints::tight(Size::new(800., 600.));
    let mut tree = WidgetTree::new();
    let root = tree.mount(descriptor(false)).unwrap();
    tree.layout(constraints).unwrap();
    log.borrow_mut().clear();
    assert!(setter.take().unwrap().set_state(|| {}));
    tree.update(root, descriptor(true)).unwrap();
    let outcome = tree.layout(constraints);
    assert_eq!(
        *log.borrow(),
        [(true, 0, suspect.clone()), (true, 1, suspect.clone())]
    );
    let error = outcome.expect_err("the two new child builders both claim Text2");
    assert!(duplicate_kind(&error, &suspect), "{error}");
    let mut cause = &error;
    while let TreeError::InvalidGeneratedChild { source, .. } = cause {
        cause = source;
    }
    let TreeError::DuplicateGlobalKey {
        parents: Some(parents),
        ..
    } = cause
    else {
        panic!("expected both parent descriptions: {error}");
    };
    assert_eq!(parents.as_ref(), &["StatefulBuilder", "StatefulBuilder"]);
    assert!(cause.to_string().contains("was used by multiple widgets"));
    tree.verify_invariants().unwrap();
}

#[test]
fn a_generated_child_cannot_redeclare_its_builders_own_key() {
    use incular_widgets::LayoutBuilder;

    let key = GlobalKey::with_debug_label("ancestor");
    let widget = Widget::from(LayoutBuilder::new(move |_, _| {
        Widget::from(Container::new()).with_key(key)
    }))
    .with_key(key);
    let mut tree = WidgetTree::new();
    let root = tree.mount(widget).unwrap();
    let original_render = tree.render_id(root).unwrap();
    let error = tree
        .layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap_err();
    assert!(duplicate_kind(&error, &Key::Global(key)), "{error}");
    assert_eq!(tree.element_with_key(&Key::Global(key)), Some(root));
    assert_eq!(tree.render_id(root), Some(original_render));
    assert_eq!(tree.element_count(), 1);
    tree.verify_invariants().unwrap();
}
