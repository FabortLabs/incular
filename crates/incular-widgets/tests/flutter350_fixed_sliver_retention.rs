//! Mounted fixed-extent cache maintenance and keyed child lifecycle.
use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

use incular_config::{Constraints, TextDirection};
use incular_core::{Offset, PointerDeviceKind, PointerPhase, Size};
use incular_gestures::PointerEvent;
use incular_scroll::ScrollController;
use incular_widgets::{
    AutomaticKeepAliveClient, AutomaticKeepAliveClientController, Builder, Center,
    CustomScrollView, Directionality, Sliver, SliverChildBuilderDelegate, SliverFixedExtentList,
    Text, Widget,
    internal::{Key, WidgetTree},
};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};

fn key(index: usize) -> Key {
    Key::Value(8100 + index as u64)
}

fn frame(tree: &mut WidgetTree, at: Instant) {
    tree.pump_scroll_flings(at, false);
    tree.layout(Constraints::tight(VIEW)).unwrap();
    tree.update_compositor(at).unwrap();
}

fn scene(controller: &ScrollController, list: SliverFixedExtentList) -> Widget {
    Directionality::new(
        TextDirection::Ltr,
        CustomScrollView::new([Box::new(list) as Box<dyn Sliver>]).controller(controller.clone()),
    )
    .into()
}

fn visible(tree: &WidgetTree, index: usize) -> bool {
    tree.element_with_key(&key(index))
        .and_then(|node| tree.element_bounds(node))
        .is_some_and(|rect| rect.origin.y < VIEW.height && rect.origin.y + rect.size.height > 0.)
}

fn drag(tree: &mut WidgetTree, at: Instant, delta: f32) {
    for (phase, y, t) in [
        (PointerPhase::Down, 300., 0),
        (PointerPhase::Move, 300. + delta.signum() * 20., 0),
        (PointerPhase::Move, 300. + delta, 0),
        (PointerPhase::Up, 300. + delta, 400),
    ] {
        tree.dispatch_pointer_gesture_in_window(
            0,
            1,
            PointerDeviceKind::Touch,
            PointerEvent {
                pointer: 1,
                phase,
                position: Offset::new(400., y),
                time: at + Duration::from_millis(t),
            },
        );
    }
    frame(tree, at + Duration::from_millis(416));
}

#[test]
fn fixed_cache_keeps_parked_rows_without_leaving_a_visible_gap_after_insertion() {
    let original: &[usize] = &[1, 2, 3, 4, 5, 6];
    let inserted: &[usize] = &[0, 1, 2, 3, 4, 5, 6];
    let lookup = Rc::new(RefCell::new(Vec::new()));
    let controller = ScrollController::new();
    let build = |items: Rc<[usize]>| {
        let count = items.len();
        let keys = items.clone();
        let log = lookup.clone();
        let list = SliverFixedExtentList::delegate(
            900.,
            SliverChildBuilderDelegate::new(move |slot| {
                let index = items[slot];
                Some(
                    Widget::from(
                        incular_widgets::Semantics::new(Center::new(
                            AutomaticKeepAliveClient::new(
                                AutomaticKeepAliveClientController::new(true),
                                Text::new(index.to_string()),
                            ),
                        ))
                        .container(true)
                        .exclude_semantics(true)
                        .label(index.to_string()),
                    )
                    .with_key(key(index)),
                )
            })
            .child_count(count),
        )
        .find_child_index_callback(move |old| {
            log.borrow_mut().push(old.clone());
            keys.iter().position(|&index| key(index) == *old)
        });
        scene(&controller, list)
    };

    let mut tree = WidgetTree::new();
    let root = tree.mount(build(Rc::from(original))).unwrap();
    let at = Instant::now();
    frame(&mut tree, at);
    let one = tree.element_with_key(&key(1)).unwrap();
    for (i, distance) in [-1200., -1200., -800.].into_iter().enumerate() {
        drag(
            &mut tree,
            at + Duration::from_millis(i as u64 * 500 + 16),
            distance,
        );
    }
    assert_eq!(controller.offset(), 3200.);
    for index in [1, 2, 3] {
        assert!(tree.element_with_key(&key(index)).is_some());
    }
    let visible_labels = |tree: &WidgetTree| {
        (0..=6)
            .filter(|&index| visible(tree, index))
            .collect::<Vec<_>>()
    };
    // Kept children may still have stale private box transforms. Check
    // their visibility through the published semantic tree instead.
    tree.update_semantics();
    let semantics_labels = |tree: &WidgetTree| {
        let mut labels = tree
            .semantics()
            .iter()
            .filter_map(|(_, node)| {
                (!node.state.hidden)
                    .then(|| node.label.as_deref()?.parse::<usize>().ok())
                    .flatten()
            })
            .collect::<Vec<_>>();
        labels.sort_unstable();
        labels
    };
    assert_eq!(semantics_labels(&tree), vec![4, 5]);
    tree.update(root, build(Rc::from(inserted))).unwrap();
    frame(&mut tree, at + Duration::from_millis(1450));
    tree.update_semantics();
    assert_eq!(controller.offset(), 3200.);
    assert_eq!(semantics_labels(&tree), vec![3, 4]);
    assert!(visible_labels(&tree).contains(&3) && visible_labels(&tree).contains(&4));
    assert_eq!(tree.element_with_key(&key(1)), Some(one));
    assert!(lookup.borrow().contains(&key(1)));
}

#[test]
fn jumping_then_reordering_an_underflow_reuses_the_only_initialized_child() {
    let built = Rc::new(RefCell::new(Vec::new()));
    let children = (1..=6)
        .map(|index| {
            let built = built.clone();
            Widget::from(Builder::new(move |_| {
                built.borrow_mut().push(index);
                Text::new(index.to_string()).into()
            }))
            .with_key(key(index))
        })
        .collect::<Vec<_>>();
    let controller = ScrollController::new().with_initial_scroll_offset(5400.);
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(scene(
            &controller,
            SliverFixedExtentList::list(900., children.clone()),
        ))
        .unwrap();
    let at = Instant::now();
    frame(&mut tree, at);
    assert_eq!(controller.offset(), 4800.);
    assert_eq!(built.borrow().as_slice(), &[6]);
    let six = tree.element_with_key(&key(6)).unwrap();
    assert!(visible(&tree, 6));

    assert!(controller.jump_to(0.));
    let mut children = children;
    children.swap(0, 5);
    tree.update(
        root,
        scene(&controller, SliverFixedExtentList::list(900., children)),
    )
    .unwrap();
    frame(&mut tree, at + Duration::from_millis(16));
    assert_eq!(controller.offset(), 0.);
    assert_eq!(tree.element_with_key(&key(6)), Some(six));
    assert_eq!(built.borrow().as_slice(), &[6]);
    assert!(visible(&tree, 6));
}

#[test]
fn fixed_list_reorder_reuses_keys_at_their_precise_new_positions() {
    let controller = ScrollController::new();
    let items = |order: &[usize]| {
        scene(
            &controller,
            SliverFixedExtentList::list(
                10.,
                order.iter().map(|&index| {
                    Widget::from(Text::new(format!("item {index}"))).with_key(key(index))
                }),
            ),
        )
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(items(&[0, 2, 1])).unwrap();
    let at = Instant::now();
    frame(&mut tree, at);
    let two = tree.element_with_key(&key(2)).unwrap();
    tree.update(root, items(&[0, 3, 1, 4, 2])).unwrap();
    frame(&mut tree, at + Duration::from_millis(16));
    for (slot, index) in [0, 3, 1, 4, 2].into_iter().enumerate() {
        let node = tree.element_with_key(&key(index)).unwrap();
        let rect = tree.element_bounds(node).unwrap();
        assert_eq!(rect.origin, Offset::new(0., slot as f32 * 10.));
        assert_eq!(rect.size.height, 10.);
    }
    assert_eq!(tree.element_with_key(&key(2)), Some(two));
}
