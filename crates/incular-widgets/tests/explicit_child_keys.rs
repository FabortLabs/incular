//! Where the children of an explicit sliver list are, by their keys.

use incular_widgets::internal::Key;
use incular_widgets::{SizedBox, SliverChildDelegate, SliverChildListDelegate, Widget};

fn child(key: Option<u64>) -> Widget {
    let child = Widget::from(SizedBox::new());
    match key {
        Some(key) => child.with_key(key),
        None => child,
    }
}

#[test]
fn a_key_is_found_in_any_order_of_lookups() {
    // Every third child has no key.
    let keyed = |index: u64| (index % 3 != 2).then_some(index * 7);
    let children = SliverChildListDelegate::new((0..60).map(|index| child(keyed(index))));
    let find = |key: u64| children.find_index_by_key(&Key::from(key));
    assert_eq!(find(1), None);
    let whole = children.clone();
    let fresh = SliverChildListDelegate::new((0..60).map(|index| child(keyed(index))));
    for index in [9, 3, 3, 40, 0, 58, 57] {
        for delegate in [&whole, &fresh] {
            let found = delegate.find_index_by_key(&Key::from(index * 7));
            assert_eq!(found, keyed(index).map(|_| index as usize), "child {index}");
        }
    }
    assert_eq!(fresh.find_index_by_key(&Key::from(1_u64)), None);
}

#[test]
fn the_first_of_children_that_share_a_key_has_it() {
    let keys = [1, 2, 1, 3].map(Some);
    for before in [None, Some(3_u64)] {
        let children = SliverChildListDelegate::new(keys.map(child));
        if let Some(before) = before {
            assert_eq!(children.find_index_by_key(&Key::from(before)), Some(3));
        }
        assert_eq!(children.find_index_by_key(&Key::from(1_u64)), Some(0));
    }
}
