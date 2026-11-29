//! Pinned Flutter 3.50.0 SliverAnimatedList geometry and animation values.

use std::{
    cell::RefCell,
    collections::BTreeMap,
    rc::Rc,
    time::{Duration, Instant},
};

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Rect, Size};
use incular_runtime::Runtime;
use incular_widgets::{
    AnimatedItemPhase, CustomScrollView, Directionality, Sliver, SliverAnimatedList,
    SliverAnimatedListController, Widget, internal::Key,
};

fn mounted(list: SliverAnimatedList) -> Runtime {
    let child: Box<dyn Sliver> = Box::new(list);
    Runtime::new(Directionality::new(TextDirection::Ltr, CustomScrollView::new([child])).into())
        .unwrap()
}

fn frame(runtime: &mut Runtime, now: Instant) {
    runtime
        .run_frame_at(Constraints::tight(Size::new(800., 600.)), now)
        .unwrap();
}

fn row(index: usize, extent: f32) -> Widget {
    Widget::box_(Size::new(800., extent), Color::WHITE).with_key(Key::Value(9000 + index as u64))
}

fn bounds(runtime: &Runtime, index: usize) -> Option<Rect> {
    let tree = runtime.tree();
    tree.element_with_key(&Key::Value(9000 + index as u64))
        .and_then(|item| tree.element_bounds(item))
}

#[test]
fn initial_sliver_items_are_complete_and_use_the_builder_extent() {
    let values = Rc::new(RefCell::new(BTreeMap::new()));
    let list = SliverAnimatedList::animated(2, {
        let values = values.clone();
        move |index, item| {
            values.borrow_mut().insert(index, (item.phase, item.value));
            row(index, 100.)
        }
    });
    assert_eq!(
        list.animation_controller().duration(),
        Duration::from_millis(300)
    );
    let mut runtime = mounted(list);
    frame(&mut runtime, Instant::now());
    assert_eq!(
        *values.borrow(),
        BTreeMap::from([
            (0, (AnimatedItemPhase::Stable, 1.)),
            (1, (AnimatedItemPhase::Stable, 1.)),
        ])
    );
    for index in 0..2 {
        let rect = bounds(&runtime, index).unwrap();
        assert_eq!(rect.size.height, 100.);
        assert_eq!(rect.origin.y, index as f32 * 100.);
    }
}

#[test]
fn inserting_at_the_front_animates_new_rows_and_keeps_the_original_row_full_height() {
    let controller = SliverAnimatedListController::with_duration(0, Duration::from_millis(100));
    let list = SliverAnimatedList::animated(0, |index, item| row(index, 100. * item.value))
        .controller(controller.clone());
    let mut runtime = mounted(list);
    let at = Instant::now();
    let timestamp = |millis| at + Duration::from_millis(millis);
    let height = |runtime: &Runtime, index| bounds(runtime, index).unwrap().size.height;

    frame(&mut runtime, timestamp(0));
    assert_eq!(bounds(&runtime, 0), None);
    assert!(controller.insert_at(0, timestamp(10)));
    for (millis, expected) in [(10, 0.), (60, 50.), (110, 100.)] {
        frame(&mut runtime, timestamp(millis));
        assert_eq!(height(&runtime, 0), expected);
    }

    assert!(controller.insert_at(0, timestamp(120)));
    assert!(controller.insert_at(0, timestamp(120)));
    for (millis, expected) in [(120, 0.), (170, 50.), (220, 100.)] {
        frame(&mut runtime, timestamp(millis));
        assert_eq!(height(&runtime, 0), expected);
        assert_eq!(height(&runtime, 1), expected);
        assert_eq!(height(&runtime, 2), 100.);
    }
    for index in 0..3 {
        let rect = bounds(&runtime, index).unwrap();
        assert_eq!(rect.origin.y, index as f32 * 100.);
        assert_eq!(rect.origin.y + rect.size.height, (index + 1) as f32 * 100.);
    }
}

#[test]
fn a_batch_insert_uses_the_same_clock_and_custom_duration_for_both_rows() {
    let controller = SliverAnimatedListController::new(0);
    let mut runtime = mounted(
        SliverAnimatedList::animated(0, |i, item| row(i, 100. * item.value))
            .controller(controller.clone()),
    );
    let at = Instant::now();
    frame(&mut runtime, at);
    assert_eq!(
        controller.insert_all_at(
            0,
            2,
            at + Duration::from_millis(10),
            Duration::from_millis(100),
        ),
        2
    );
    for (ms, size) in [(10, 0.), (60, 50.), (110, 100.)] {
        frame(&mut runtime, at + Duration::from_millis(ms));
        for index in 0..2 {
            let bounds = bounds(&runtime, index).unwrap();
            assert_eq!(bounds.size.height, size);
            assert_eq!(bounds.origin.y, index as f32 * size);
        }
    }
}

#[test]
fn a_removed_row_retains_its_builder_while_live_indices_shift_immediately() {
    let controller = SliverAnimatedListController::new(3);
    let items = Rc::new(RefCell::new(vec![0, 1, 2]));
    let mut runtime = mounted(
        SliverAnimatedList::animated(3, {
            let items = items.clone();
            move |i, item| row(items.borrow()[i], 100. * item.value)
        })
        .controller(controller.clone()),
    );
    let at = Instant::now();
    frame(&mut runtime, at);
    items.borrow_mut().remove(0);
    assert!(controller.remove_at_with_builder_and_duration(
        0,
        at + Duration::from_millis(10),
        Duration::from_millis(100),
        |item| row(0, 100. * item.value),
    ));
    assert_eq!(controller.live_item_count(), 2);
    for (ms, first_size) in [(10, 100.), (60, 50.)] {
        frame(&mut runtime, at + Duration::from_millis(ms));
        let former = bounds(&runtime, 0).unwrap();
        assert_eq!((former.origin.y, former.size.height), (0., first_size));
        assert_eq!(bounds(&runtime, 1).unwrap().origin.y, first_size);
        assert_eq!(bounds(&runtime, 2).unwrap().origin.y, first_size + 100.);
    }
    frame(&mut runtime, at + Duration::from_millis(111));
    assert_eq!(bounds(&runtime, 0), None);
    assert_eq!(bounds(&runtime, 1).unwrap().origin.y, 0.);
    assert_eq!(bounds(&runtime, 2).unwrap().origin.y, 100.);
}

#[test]
fn removing_all_drops_live_items_and_animates_every_outgoing_slot() {
    let controller = SliverAnimatedListController::new(3);
    let mut runtime = mounted(
        SliverAnimatedList::animated(3, |i, item| row(i, 100. * item.value))
            .controller(controller.clone()),
    );
    let at = Instant::now();
    frame(&mut runtime, at);
    assert_eq!(
        controller.remove_all_at_with_builder_and_duration(
            at + Duration::from_millis(10),
            Duration::from_millis(100),
            |item| row(10 + item.index, 100. * item.value),
        ),
        3
    );
    assert_eq!(controller.live_item_count(), 0);
    frame(&mut runtime, at + Duration::from_millis(60));
    for index in 0..3 {
        assert_eq!(bounds(&runtime, index), None);
        let outgoing = bounds(&runtime, 10 + index).unwrap();
        assert_eq!(
            (outgoing.origin.y, outgoing.size.height),
            (50. * index as f32, 50.)
        );
    }
    frame(&mut runtime, at + Duration::from_millis(111));
    assert_eq!(controller.item_count(), 0);
    for index in 10..13 {
        assert_eq!(bounds(&runtime, index), None);
    }
}

#[test]
fn animation_corrections_respect_the_extent_of_preceding_slivers() {
    use incular_widgets::SliverList;

    let controller = SliverAnimatedListController::new(3);
    let child: Box<dyn Sliver> = Box::new(
        SliverAnimatedList::animated(3, |i, _| row(i, 100.)).controller(controller.clone()),
    );
    let prefix: Box<dyn Sliver> = Box::new(SliverList::builder(2, |_| {
        Widget::box_(Size::new(800., 100.), Color::WHITE)
    }));
    let mut runtime = Runtime::new(
        Directionality::new(TextDirection::Ltr, CustomScrollView::new([prefix, child])).into(),
    )
    .unwrap();
    let at = Instant::now();
    frame(&mut runtime, at);
    assert_eq!(bounds(&runtime, 0).unwrap().origin.y, 200.);
    assert_eq!(bounds(&runtime, 1).unwrap().origin.y, 300.);
    assert!(controller.insert_at(3, at + Duration::from_millis(1)));
    frame(&mut runtime, at + Duration::from_millis(350));
    assert_eq!(bounds(&runtime, 3).unwrap().origin.y, 500.);

    assert!(controller.remove_at_with_builder_and_duration(
        0,
        at + Duration::from_millis(400),
        Duration::from_secs(1),
        |item| row(9, 100. * item.value),
    ));
    frame(&mut runtime, at + Duration::from_millis(400));
    assert_eq!(bounds(&runtime, 3), None);
    frame(&mut runtime, at + Duration::from_millis(900));
    assert_eq!(bounds(&runtime, 9).unwrap().size.height, 50.);
    assert_eq!(bounds(&runtime, 0).unwrap().origin.y, 250.);
    frame(&mut runtime, at + Duration::from_millis(1401));
    assert_eq!(bounds(&runtime, 9), None);
    assert_eq!(bounds(&runtime, 0).unwrap().origin.y, 200.);
}

#[test]
fn a_replacement_delegate_looks_up_previously_materialized_keys() {
    use std::cell::Cell;

    let looked_up = Rc::new(Cell::new(0));
    let build = |count| {
        let child: Box<dyn Sliver> = Box::new(
            SliverAnimatedList::animated(count, |i, _| row(i, 2000.)).find_child_index_callback({
                let looked_up = looked_up.clone();
                move |_| {
                    looked_up.set(looked_up.get() + 1);
                    None
                }
            }),
        );
        Directionality::new(TextDirection::Ltr, CustomScrollView::new([child])).into()
    };
    let mut runtime = Runtime::new(build(7)).unwrap();
    let at = Instant::now();
    frame(&mut runtime, at);
    assert_eq!(looked_up.get(), 0);
    assert!(bounds(&runtime, 0).is_some());
    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, build(77)).unwrap();
    frame(&mut runtime, at + Duration::from_millis(1));
    assert!(looked_up.get() > 0);
    assert!(bounds(&runtime, 0).is_some());
}

#[test]
fn a_logical_key_lookup_keeps_live_row_identity_when_an_outgoing_slot_precedes_it() {
    let ids = Rc::new(RefCell::new(vec![0, 1, 2, 3]));
    let seen = Rc::new(RefCell::new(Vec::new()));
    let controller = SliverAnimatedListController::new(4);
    let mut runtime = mounted(
        SliverAnimatedList::animated(4, {
            let ids = ids.clone();
            move |logical, _| row(ids.borrow()[logical], 100.)
        })
        .controller(controller.clone())
        .find_child_index_callback({
            let ids = ids.clone();
            let seen = seen.clone();
            move |key| {
                let Key::Value(value) = key else { return None };
                let item = (*value - 9000) as usize;
                let logical = ids.borrow().iter().position(|&id| item == id);
                seen.borrow_mut().push((item, logical));
                logical
            }
        }),
    );
    let at = Instant::now();
    frame(&mut runtime, at);
    let element = |runtime: &Runtime, id: u64| {
        runtime
            .tree()
            .element_with_key(&Key::Value(9000 + id))
            .unwrap()
    };
    let before = [
        element(&runtime, 1),
        element(&runtime, 2),
        element(&runtime, 3),
    ];

    assert!(controller.remove_at_with_builder_and_duration(
        0,
        at + Duration::from_millis(10),
        Duration::from_millis(100),
        |item| row(9, 100. * item.value),
    ));
    ids.replace(vec![3, 1, 2]);
    frame(&mut runtime, at + Duration::from_millis(60));
    assert!(seen.borrow().contains(&(3, Some(0))));
    assert!(seen.borrow().contains(&(0, None)));
    assert_eq!(bounds(&runtime, 9).unwrap().size.height, 50.);
    assert_eq!(bounds(&runtime, 3).unwrap().origin.y, 50.);
    assert_eq!(element(&runtime, 3), before[2]);

    frame(&mut runtime, at + Duration::from_millis(111));
    for (index, id) in [3, 1, 2].into_iter().enumerate() {
        assert_eq!(bounds(&runtime, id).unwrap().origin.y, 100. * index as f32);
        assert_eq!(element(&runtime, id as u64), before[id - 1]);
    }
    assert_eq!(bounds(&runtime, 9), None);
}
