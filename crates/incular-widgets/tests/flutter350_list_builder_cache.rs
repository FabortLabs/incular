//! Mounted finite-list cases from Flutter's list_view_builder_test.dart.
use std::{cell::RefCell, rc::Rc};

use incular_config::{Constraints, TextDirection};
use incular_core::{Offset, Rect, Size, time::Instant};
use incular_scroll::ScrollController;
use incular_widgets::{
    Directionality, ListView, SingleChildScrollView, SizedBox, Text, Widget,
    internal::{Key, WidgetTree},
};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};

fn frame(tree: &mut WidgetTree) {
    tree.layout(Constraints::tight(VIEW)).unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    let _ = tree.paint();
}

fn visible_keys(tree: &WidgetTree, keys: impl IntoIterator<Item = u64>) -> Vec<u64> {
    let clip = Rect::from_origin_size(Offset::ZERO, VIEW);
    let mut rows: Vec<_> = keys
        .into_iter()
        .filter_map(|key| {
            let id = tree.element_with_key(&Key::Value(key))?;
            let bounds = tree.element_bounds(id)?;
            bounds.intersects(clip).then_some((bounds.origin.y, key))
        })
        .collect();
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    rows.into_iter().map(|(_, key)| key).collect()
}

#[test]
fn fixed_builder_visits_precisely_the_newly_cached_rows_after_each_jump() {
    let controller = ScrollController::new();
    let calls = Rc::new(RefCell::new(Vec::new()));
    let builder = calls.clone();
    let list = ListView::builder(10, move |index| {
        builder.borrow_mut().push(index);
        Widget::from(Text::new(index.to_string())).with_key(index as u64)
    })
    .controller(controller.clone())
    .item_extent(300.);
    let mut tree = WidgetTree::new();
    tree.mount(Directionality::new(TextDirection::Ltr, list).into())
        .unwrap();
    for (offset, built, visible) in [
        (0., &[0, 1, 2][..], &[0, 1][..]),
        (150., &[3][..], &[0, 1, 2][..]),
        (600., &[4][..], &[2, 3][..]),
        (750., &[5][..], &[2, 3, 4][..]),
    ] {
        if offset > 0. {
            assert!(controller.jump_to(offset));
        }
        frame(&mut tree);
        assert_eq!(controller.offset(), offset);
        assert_eq!(calls.borrow().as_slice(), built, "offset {offset}");
        assert_eq!(visible_keys(&tree, 0..10), visible, "offset {offset}");
        calls.borrow_mut().clear();
    }
}

fn separated(count: usize) -> Widget {
    let list = ListView::separated(
        count,
        |i| {
            Widget::from(
                SizedBox::new()
                    .height(100.)
                    .child(Text::new(format!("i{i}"))),
            )
            .with_key(i as u64)
        },
        |i| {
            Widget::from(
                SizedBox::new()
                    .height(10.)
                    .child(Text::new(format!("s{i}"))),
            )
            .with_key(100 + i as u64)
        },
    );
    Directionality::new(TextDirection::Ltr, list).into()
}

#[test]
fn separators_are_visible_only_between_the_current_items() {
    let mut tree = WidgetTree::new();
    let root = tree.mount(separated(0)).unwrap();
    for (count, expected) in [
        (0, &[][..]),
        (1, &[0][..]),
        (2, &[0, 100, 1][..]),
        (25, &[0, 100, 1, 101, 2, 102, 3, 103, 4, 104, 5][..]),
    ] {
        tree.update(root, separated(count)).unwrap();
        frame(&mut tree);
        assert_eq!(
            visible_keys(&tree, (0..25).chain(100..125)),
            expected,
            "count {count}"
        );
    }
}

#[test]
fn separator_nodes_do_not_inflate_the_accessible_child_count() {
    let mut tree = WidgetTree::new();
    let root = tree.mount(separated(0)).unwrap();
    for count in 0..=4 {
        tree.update(root, separated(count)).unwrap();
        frame(&mut tree);
        tree.update_semantics();
        let metrics = tree
            .semantics()
            .iter()
            .find_map(|(_, node)| node.state.scroll_metrics)
            .expect("retained scrollable semantics");
        assert_eq!(metrics.child_count, Some(count));
        let index_of = |label: String| {
            tree.semantics()
                .iter()
                .map(|(_, node)| node)
                .find(|node| node.label.as_deref() == Some(&label))
                .unwrap_or_else(|| panic!("missing {label}: {}", tree.semantics_debug_dump()))
                .state
                .item_index
        };
        for item in 0..count {
            assert_eq!(index_of(format!("i{item}")), Some(item));
            if item + 1 < count {
                assert_eq!(index_of(format!("s{item}")), None);
            }
        }
    }
}

#[test]
fn nested_shrink_wrapping_list_relayouts_when_an_item_is_added() {
    let inner = ScrollController::new();
    let scene = |count| {
        let list = ListView::builder(count, |i| {
            Widget::from(Text::new("I love Flutter.")).with_key(i as u64)
        })
        .item_extent(35.)
        .shrink_wrap(true)
        .controller(inner.clone());
        Directionality::new(TextDirection::Ltr, SingleChildScrollView::new(list)).into()
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(1)).unwrap();
    frame(&mut tree);
    assert_eq!(inner.metrics().viewport_dimension, 35.);
    assert_eq!(visible_keys(&tree, 0..2), [0]);

    tree.update(root, scene(2)).unwrap();
    frame(&mut tree);
    assert_eq!(inner.metrics().viewport_dimension, 70.);
    assert_eq!(inner.max_offset(), 0.);
    let added = tree.element_with_key(&Key::Value(1)).unwrap();
    assert_eq!(
        tree.element_bounds(added).unwrap().origin,
        Offset::new(0., 35.)
    );
    assert_eq!(visible_keys(&tree, 0..2), [0, 1]);
}

#[test]
fn fixed_item_extent_overrides_each_rows_declared_height() {
    use incular_widgets::{ReorderableDragStartListener, WidgetsApp};
    let list = ListView::builder(3, |index| {
        let text = Widget::from(Text::new(index.to_string())).with_key(100 + index as u64);
        SizedBox::new()
            .height(20. + 10. * index as f32)
            .child(ReorderableDragStartListener::new(index, text))
    })
    .item_extent(30.);
    let mut tree = WidgetTree::new();
    tree.mount(WidgetsApp::new(list).into()).unwrap();
    frame(&mut tree);
    for index in 0..3 {
        let text = tree.element_with_key(&Key::Value(100 + index)).unwrap();
        let bounds = tree.element_bounds(text).unwrap();
        assert_eq!(bounds.size.height, 30.);
        assert_eq!(bounds.origin.y, 30. * index as f32);
    }
}

#[test]
fn separated_list_builds_a_divider_in_every_inter_item_slot() {
    use incular_config::EdgeInsets;
    use incular_core::Color;
    use incular_widgets::{ColoredBox, Padding, WidgetsApp};
    let values = ["ALPHA", "BETA", "GAMMA", "DELTA"];
    let list = ListView::separated(
        values.len(),
        move |i| Text::new(values[i]),
        |i| {
            Widget::from(Padding::new(
                EdgeInsets::all(4.),
                ColoredBox::new(Color::BLACK, SizedBox::new().height(4.)),
            ))
            .with_key(100 + i as u64)
        },
    );
    let mut tree = WidgetTree::new();
    tree.mount(WidgetsApp::new(list).into()).unwrap();
    frame(&mut tree);
    for slot in 0..3 {
        let divider = tree.element_with_key(&Key::Value(100 + slot)).unwrap();
        assert_eq!(tree.element_bounds(divider).unwrap().size.height, 12.);
    }
    assert!(tree.element_with_key(&Key::Value(103)).is_none());
}

#[test]
fn separated_list_rebuild_keeps_the_same_mounted_value_for_each_key() {
    use incular_widgets::WidgetsApp;
    use std::cell::Cell;

    let allocated = Rc::new(Cell::new(0));
    let visible_values = Rc::new(RefCell::new([None; 3]));
    let revision = Rc::new(Cell::new(0));
    let rebuilt = Rc::new(Cell::new(0));
    let keys = ["A", "B", "C"];
    let scene = Widget::stateful_builder(revision.clone(), {
        let allocated = allocated.clone();
        let visible_values = visible_values.clone();
        let rebuilt = rebuilt.clone();
        move |_| {
            rebuilt.set(rebuilt.get() + 1);
            let allocated = allocated.clone();
            let visible_values = visible_values.clone();
            let items = keys;
            ListView::separated(
                items.len(),
                move |index| {
                    let key = items[index];
                    let allocate = allocated.clone();
                    let visible = visible_values.clone();
                    Widget::with_mounted_value(
                        move || {
                            let id = allocate.get() + 1;
                            allocate.set(id);
                            id
                        },
                        move |id, _| {
                            visible.borrow_mut()[index] = Some((key, *id));
                            Text::new(format!("{key}: {id}")).into()
                        },
                    )
                    .with_key(key)
                },
                |_| SizedBox::new().height(0.),
            )
            .find_item_index_callback(move |key| items.iter().position(|id| *key == Key::from(*id)))
            .into()
        }
    });

    let mut tree = WidgetTree::new();
    tree.mount(WidgetsApp::new(scene).into()).unwrap();
    frame(&mut tree);
    let initial = *visible_values.borrow();
    assert_eq!(initial.map(|item| item.unwrap().0), keys);
    assert_eq!(allocated.get(), 3);
    assert_eq!(rebuilt.get(), 1);
    revision.set(1);
    frame(&mut tree);
    assert_eq!(rebuilt.get(), 2);
    assert_eq!(*visible_values.borrow(), initial);
    assert_eq!(allocated.get(), 3);
}
