//! Widget constructor contracts from scroll_view_test.dart.
#![cfg(debug_assertions)]

use std::{
    cell::Cell,
    panic::{AssertUnwindSafe, catch_unwind},
    rc::Rc,
};

use incular_config::{Constraints, TextDirection};
use incular_core::Size;
use incular_widgets::{
    Directionality, ListView, SizedBox, SliverChildBuilderDelegate, Text, Widget,
    internal::WidgetTree,
};

fn assertion(run: impl FnOnce() -> ListView, expected: &str) {
    let error = catch_unwind(AssertUnwindSafe(run))
        .err()
        .expect("the invalid configuration must be rejected before mount");
    let message = error
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| error.downcast_ref::<&str>().copied())
        .expect("the assertion explains the conflict");
    assert!(message.contains(expected), "{message}");
}

#[test]
fn explicit_list_rejects_fixed_and_prototype_extents_in_either_order() {
    let list = || ListView::new(Vec::<Widget>::new());
    for reverse in [false, true] {
        assertion(
            || {
                if reverse {
                    list().prototype_item(SizedBox::new()).item_extent(100.)
                } else {
                    list().item_extent(100.).prototype_item(SizedBox::new())
                }
            },
            "itemExtent, prototypeItem, and itemExtentBuilder",
        );
    }
}

#[test]
fn list_builder_rejects_fixed_and_prototype_extents_without_building_rows() {
    let calls = Rc::new(Cell::new(0));
    let built = calls.clone();
    assertion(
        || {
            ListView::builder(3, move |_| {
                built.set(built.get() + 1);
                SizedBox::new()
            })
            .item_extent(100.)
            .prototype_item(SizedBox::new())
        },
        "itemExtent, prototypeItem, and itemExtentBuilder",
    );
    assert_eq!(calls.get(), 0);
}

#[test]
fn custom_list_rejects_conflicting_extents_before_asking_its_open_delegate_for_rows() {
    let calls = Rc::new(Cell::new(0));
    let built = calls.clone();
    assertion(
        || {
            ListView::custom(SliverChildBuilderDelegate::new(move |_| {
                built.set(built.get() + 1);
                panic!("assertions must precede delegation");
            }))
            .item_extent(100.)
            .prototype_item(SizedBox::new())
        },
        "itemExtent, prototypeItem, and itemExtentBuilder",
    );
    assert_eq!(calls.get(), 0);
}

#[test]
fn semantic_count_cannot_exceed_the_declared_logical_item_count() {
    assertion(
        || ListView::builder(1, |_| SizedBox::new()).semantic_child_count(4),
        "semanticChildCount cannot exceed itemCount",
    );
    assertion(
        || ListView::separated(2, |_| SizedBox::new(), |_| SizedBox::new()).semantic_child_count(3),
        "semanticChildCount cannot exceed itemCount",
    );

    let valid = ListView::builder(5, |_| Text::new("row")).semantic_child_count(4);
    let mut tree = WidgetTree::new();
    tree.mount(Directionality::new(TextDirection::Ltr, valid).into())
        .unwrap();
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    tree.update_semantics();
    let scroll = tree
        .semantics()
        .iter()
        .find_map(|(_, node)| node.state.scroll_metrics)
        .unwrap();
    assert_eq!(scroll.child_count, Some(4));
}
