//! Exact pinned duplicate GlobalObjectKey shapes and their mounted recovery.
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_config::{Constraints, TextDirection};
use incular_core::Size;
use incular_widgets::{
    Container, GlobalObjectKey, Stack, StateSetter, StatefulBuilder, Widget,
    internal::{Key, TreeError, WidgetTree},
};

fn child(object: &Rc<u64>) -> Widget {
    Widget::from(Container::new()).with_key(GlobalObjectKey::new(object.clone()))
}

fn owner(child: Widget, key: Option<&str>) -> Widget {
    let owner = Widget::from(Container::new().child(child));
    match key {
        Some(key) => owner.with_key(key),
        None => owner,
    }
}

fn scene(children: impl IntoIterator<Item = Widget>) -> Widget {
    Stack::new(children)
        .text_direction(TextDirection::Ltr)
        .into()
}

fn frame(tree: &mut WidgetTree) -> Result<(), TreeError> {
    tree.layout(Constraints::tight(Size::new(800., 600.)))
}

#[test]
fn adjacent_global_object_duplicates_report_the_stack_as_the_single_parent() {
    let object = Rc::new(0);
    let key = Key::from(GlobalObjectKey::new(object.clone()));
    let mut tree = WidgetTree::new();
    let error = tree
        .mount(scene([child(&object), child(&object)]))
        .unwrap_err();
    let TreeError::DuplicateKey {
        key: actual,
        parent_description: Some(parent),
        ..
    } = &error
    else {
        panic!("expected sibling diagnostic, got {error}");
    };
    assert_eq!(actual, &key);
    assert!(parent.starts_with("Stack"), "{parent}");
    let rendered = error.to_string();
    assert!(
        rendered.starts_with("Duplicate keys found.\n"),
        "{rendered}"
    );
    assert!(rendered.contains(&GlobalObjectKey::new(object.clone()).to_string()));
    assert!(!rendered.contains("GlobalObject("), "{rendered}");
    assert_eq!(tree.element_count(), 0);
    assert_eq!(tree.global_key_count(), 0);
}

fn check_distinct_owners(right_key: Option<&str>) {
    let object = Rc::new(0);
    let key = Key::from(GlobalObjectKey::new(object.clone()));
    let mut tree = WidgetTree::new();
    let duplicate = scene([
        owner(child(&object), None),
        owner(child(&object), right_key),
    ]);
    let error = tree.mount(duplicate).unwrap_err();
    let rendered = error.to_string();
    let TreeError::DuplicateGlobalKey {
        key: actual,
        parents: Some(parents),
    } = error
    else {
        panic!("expected two-owner diagnostic, got {rendered}");
    };
    assert_eq!(actual, key);
    assert!(rendered.starts_with("Multiple widgets used the same GlobalKey.\n"));
    assert!(rendered.contains(&GlobalObjectKey::new(object.clone()).to_string()));
    assert!(!rendered.contains("GlobalObject("), "{rendered}");
    assert!(rendered.ends_with(
        "\nA GlobalKey can only be specified on one widget at a time in the widget tree."
    ));
    if let Some(key) = right_key {
        let right = format!("Container-[<'{key}'>]");
        assert_eq!(parents.as_ref(), &["Container", right.as_str()]);
        assert!(rendered.contains(&format!("were:\n- Container\n- {right}\n")));
        assert!(!rendered.contains("different widgets that both had"));
    } else {
        assert_eq!(parents.as_ref(), &["Container", "Container"]);
        assert!(
            rendered.contains(
                "different widgets that both had the following description:\n  Container\n"
            ),
            "{rendered}"
        );
    }
    assert_eq!(tree.element_count(), 0);
    assert_eq!(tree.global_key_count(), 0);
    tree.mount(scene([owner(child(&object), None)])).unwrap();
    frame(&mut tree).unwrap();
    assert!(tree.element_with_key(&key).is_some());
}

#[test]
fn separate_unkeyed_owners_share_one_rendered_description() {
    check_distinct_owners(None);
}

#[test]
fn separate_keyed_owners_print_both_descriptions_in_declaration_order() {
    check_distinct_owners(Some("x"));
}

#[test]
fn a_setter_rejects_a_duplicate_without_moving_the_unchanged_owner() {
    let object = Rc::new(0);
    let key = Key::from(GlobalObjectKey::new(object.clone()));
    let replaced = Rc::new(Cell::new(false));
    let setter = Rc::new(RefCell::new(None::<StateSetter>));
    let live = StatefulBuilder::new({
        let object = object.clone();
        let replaced = replaced.clone();
        let setter = setter.clone();
        move |_, set_state| {
            setter.replace(Some(set_state));
            if replaced.get() {
                child(&object)
            } else {
                Container::new().into()
            }
        }
    });
    let mut tree = WidgetTree::new();
    tree.mount(scene([
        owner(child(&object), None),
        owner(live.into(), None),
    ]))
    .unwrap();
    frame(&mut tree).unwrap();
    let id = tree.element_with_key(&key).unwrap();
    let before = (tree.parent(id), tree.render_id(id), tree.element_count());
    let captured = setter.take().unwrap();
    assert!(captured.set_state(|| replaced.set(true)));
    let error = frame(&mut tree).unwrap_err();
    assert!(setter.borrow().is_some(), "the stateful branch really ran");
    let mut source = &error;
    while let TreeError::InvalidGeneratedChild { source: inner, .. } = source {
        source = inner;
    }
    assert!(
        matches!(source, TreeError::DuplicateGlobalKey { key: actual, .. } if actual == &key),
        "{error}"
    );
    assert_eq!(tree.element_with_key(&key), Some(id));
    assert_eq!(
        (tree.parent(id), tree.render_id(id), tree.element_count()),
        before
    );
    assert_eq!(tree.global_key_count(), 1);
    tree.verify_invariants().unwrap();

    assert!(captured.set_state(|| replaced.set(false)));
    frame(&mut tree).unwrap();
    assert_eq!(tree.element_with_key(&key), Some(id));
}
