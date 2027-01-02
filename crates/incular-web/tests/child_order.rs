//! Reordering the children of an accessibility element.

#[path = "../src/child_order.rs"]
mod child_order;

use child_order::insertions;

/// Does to a list what the page does to an element, and returns how many
/// children it inserted.
fn reorder(current: &[u64], next: &[u64]) -> usize {
    let mut children = current.to_vec();
    children.retain(|child| next.contains(child));
    let steps = insertions(current, next);
    for &(child, before) in &steps {
        children.retain(|&other| other != child);
        let place = before.map_or(children.len(), |before| {
            let found = children.iter().position(|&other| other == before);
            found.expect("the next sibling is in place")
        });
        children.insert(place, child);
    }
    assert_eq!(children, next, "from {current:?}");
    steps.len()
}

#[test]
fn only_children_out_of_place_move() {
    let list: Vec<u64> = (0..50).collect();
    let edited = |edit: fn(&mut Vec<u64>)| {
        let mut next = list.clone();
        edit(&mut next);
        reorder(&list, &next)
    };
    assert_eq!(edited(|_| ()), 0);
    assert_eq!(edited(|next| next.push(90)), 1);
    assert_eq!(edited(|next| next.insert(20, 90)), 1);
    assert_eq!(edited(|next| next.truncate(20)), 0);
    assert_eq!(edited(|next| next.retain(|child| child % 3 == 0)), 0);
    assert_eq!(edited(|next| next.swap(10, 30)), 2);
    assert_eq!(edited(|next| next.rotate_left(1)), 1);
    assert_eq!(edited(|next| next.rotate_right(1)), 1);
    assert_eq!(edited(|next| next.reverse()), 49);
    assert_eq!(reorder(&[], &list), 50);
    assert_eq!(reorder(&list, &[]), 0);
}

#[test]
fn any_order_is_reached() {
    let mut seed = 7_u64;
    let mut random = |limit: u64| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        (seed >> 33) % limit
    };
    let mut current: Vec<u64> = Vec::new();
    for _ in 0..500 {
        let mut next = current.clone();
        for _ in 0..=random(6) {
            let place = random(next.len() as u64 + 1) as usize;
            let child = random(30);
            next.retain(|&other| other != child);
            if random(3) > 0 {
                next.insert(place.min(next.len()), child);
            }
        }
        reorder(&current, &next);
        current = next;
    }
}
