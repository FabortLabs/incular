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
