#![cfg(debug_assertions)]

use incular_config::{Axis, Constraints};
use incular_core::{Color, Size};
use incular_widgets::{
    Column, Flex, Widget, debug_children_have_duplicate_keys, debug_items_have_duplicate_keys,
    internal::{Key, TreeError, WidgetTree},
};

fn box_(key: Option<&str>) -> Widget {
    let bare = Widget::box_(Size::new(10., 10.), Color::WHITE);
    match key {
        Some(key) => bare.with_key(key),
        None => bare,
    }
}

#[test]
fn duplicate_children_share_the_same_first_key_and_parent_as_mount_validation() {
    let children = [box_(Some("key")), box_(Some("key"))];
    let parent = Widget::from(Flex::new(Axis::Vertical, children.clone()));
    let failure = debug_children_have_duplicate_keys(&parent, &children, None).unwrap_err();
    let expected = concat!(
        "Duplicate keys found.\n",
        "If multiple keyed widgets exist as children of another widget, they must have unique keys.\n",
        "Flex(direction: vertical, mainAxisAlignment: start, crossAxisAlignment: center) ",
        "has multiple children with key [<'key'>].",
    );
    assert_eq!(failure.to_string(), expected);
    let mut tree = WidgetTree::new();
    let rejection = tree.mount(parent.clone()).unwrap_err();
    assert!(matches!(&rejection, TreeError::DuplicateKey { key, .. } if *key == Key::from("key")));
    assert_eq!(rejection.to_string(), expected);
    assert!(tree.root().is_none());

    let custom =
        debug_children_have_duplicate_keys(&parent, &children, Some("Repeated tab.")).unwrap_err();
    assert_eq!(
        custom.to_string(),
        concat!(
            "Repeated tab.\n",
            "Flex(direction: vertical, mainAxisAlignment: start, crossAxisAlignment: center) ",
            "has multiple children with key [<'key'>].",
        )
    );
    assert!(
        !debug_children_have_duplicate_keys(&parent, [box_(None), box_(None)].iter(), None)
            .unwrap()
    );
}

#[test]
fn duplicate_items_ignore_unkeyed_widgets_and_keep_the_first_duplicate_in_iteration_order() {
    let plain = [
        box_(None),
        box_(None),
        box_(Some("key")),
        box_(Some("other")),
    ];
    assert!(!debug_items_have_duplicate_keys(&plain).unwrap());
    let mut many = (0..12)
        .map(|key| box_(None).with_key(key as u64))
        .collect::<Vec<_>>();
    many.extend([
        box_(Some("key")),
        box_(Some("key")),
        box_(None).with_key(0_u64),
    ]);
    let failure = debug_items_have_duplicate_keys(&many).unwrap_err();
    assert_eq!(failure.diagnostics().len(), 1);
    assert_eq!(failure.to_string(), "Duplicate key found: [<'key'>].");

    let mut tree = WidgetTree::new();
    tree.mount(
        Column::new([
            Column::new([box_(Some("key"))]),
            Column::new([box_(Some("key"))]),
        ])
        .into(),
    )
    .unwrap();
    tree.layout(Constraints::tight(Size::new(20., 20.)))
        .unwrap();
}

#[test]
fn numeric_keys_are_checked_whatever_their_order() {
    // Long enough that the check also leaves its inline buffer.
    let list = |keys: &[u64]| -> Vec<Widget> {
        keys.iter()
            .flat_map(|key| [box_(None), box_(None).with_key(*key)])
            .collect()
    };
    let rising: Vec<u64> = (0..20).map(|key| key * 3).collect();
    let falling: Vec<u64> = rising.iter().rev().copied().collect();
    for keys in [&rising, &falling] {
        assert!(!debug_items_have_duplicate_keys(&list(keys)).unwrap());
        for (at, repeated) in [(19, 18), (19, 0), (1, 0), (10, 4)] {
            let mut keys = keys.clone();
            keys[at] = keys[repeated];
            assert_eq!(
                debug_items_have_duplicate_keys(&list(&keys))
                    .unwrap_err()
                    .to_string(),
                format!("Duplicate key found: [<{}>].", keys[at]),
            );
        }
    }
}
