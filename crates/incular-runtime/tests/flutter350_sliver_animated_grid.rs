//! Animation values and geometry from pinned Flutter 3.50.0 SliverAnimatedGrid.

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
    AnimatedGrid, AnimatedItem, CustomScrollView, Directionality, Sliver, SliverAnimatedGrid,
    SliverAnimatedGridController, SliverGridDelegate, SliverList, Widget, internal::Key,
};

const STEP: Duration = Duration::from_millis(100);

fn tile(index: usize) -> Widget {
    Widget::box_(Size::new(100., 100.), Color::WHITE).with_key(Key::Value(index as u64))
}

fn mounted(sliver: SliverAnimatedGrid) -> Runtime {
    let sliver: Box<dyn Sliver> = Box::new(sliver);
    Runtime::new(Directionality::new(TextDirection::Ltr, CustomScrollView::new([sliver])).into())
        .unwrap()
}

fn frame(runtime: &mut Runtime, now: Instant) {
    runtime
        .run_frame_at(Constraints::tight(Size::new(800., 600.)), now)
        .unwrap();
}

fn bounds(runtime: &Runtime, index: usize) -> Option<Rect> {
    let tree = runtime.tree();
    let element = tree.element_with_key(&Key::Value(index as u64))?;
    tree.element_bounds(element)
}

fn columns(runtime: &Runtime, indices: &[usize]) {
    for (column, index) in indices.iter().enumerate() {
        let rect = bounds(runtime, *index).unwrap();
        assert_eq!(rect.origin.x, column as f32 * 100.);
        assert_eq!(rect.size, Size::new(100., 100.));
    }
}

type Samples = Rc<RefCell<BTreeMap<usize, AnimatedItem>>>;

fn record(samples: &Samples, index: usize, item: AnimatedItem) -> Widget {
    samples.borrow_mut().insert(index, item);
    tile(index)
}

fn samples_for(runtime: &mut Runtime, at: Instant, seen: &Samples, expected: &[f32]) {
    seen.borrow_mut().clear();
    frame(runtime, at);
    for (index, value) in expected.iter().enumerate() {
        assert_eq!(seen.borrow()[&index].value, *value, "index {index}");
    }
}

#[test]
fn initial_grid_items_are_already_full_value() {
    let seen = Samples::default();
    let sliver = SliverAnimatedGrid::animated(
        2,
        SliverGridDelegate::max_cross_axis_extent(100.)
            .main_axis_spacing(10.)
            .cross_axis_spacing(10.),
        {
            let seen = seen.clone();
            move |index, item| record(&seen, index, item)
        },
    );
    let mut runtime = mounted(sliver);
    samples_for(&mut runtime, Instant::now(), &seen, &[1., 1.]);
    assert_eq!(seen.borrow().len(), 2);
    assert!(bounds(&runtime, 0).is_some() && bounds(&runtime, 1).is_some());
}

#[test]
fn front_insertions_follow_zero_half_full_without_changing_tile_allocation() {
    let seen = Samples::default();
    let controller = SliverAnimatedGridController::with_duration(0, STEP);
    let mut runtime = mounted(
        SliverAnimatedGrid::animated(0, SliverGridDelegate::max_cross_axis_extent(100.), {
            let seen = seen.clone();
            move |index, item| record(&seen, index, item)
        })
        .controller(controller.clone()),
    );
    let start = Instant::now();
    frame(&mut runtime, start);
    let at = start + STEP;
    let original = controller.insert(0, at);
    for (elapsed, value) in [(0, 0.), (50, 0.5), (100, 1.)] {
        samples_for(
            &mut runtime,
            at + Duration::from_millis(elapsed),
            &seen,
            &[value],
        );
    }
    columns(&runtime, &[0]);

    let at = at + 2 * STEP;
    controller.insert(0, at);
    controller.insert(0, at);
    for (elapsed, value) in [(0, 0.), (50, 0.5), (100, 1.)] {
        samples_for(
            &mut runtime,
            at + Duration::from_millis(elapsed),
            &seen,
            &[value, value, 1.],
        );
        assert_eq!(seen.borrow()[&2].id, original);
    }
    columns(&runtime, &[0, 1, 2]);
}

#[test]
fn bulk_insertions_start_and_finish_together() {
    let seen = Samples::default();
    let controller = SliverAnimatedGridController::with_duration(0, STEP);
    let mut runtime = mounted(
        SliverAnimatedGrid::animated(0, SliverGridDelegate::max_cross_axis_extent(100.), {
            let seen = seen.clone();
            move |index, item| record(&seen, index, item)
        })
        .controller(controller.clone()),
    );
    let now = Instant::now();
    frame(&mut runtime, now);
    let at = now + STEP;
    let ids = controller.insert_all(0, 2, at);
    for (elapsed, value) in [(0, 0.), (50, 0.5), (100, 1.)] {
        samples_for(
            &mut runtime,
            at + Duration::from_millis(elapsed),
            &seen,
            &[value, value],
        );
        assert_eq!(seen.borrow()[&0].id, ids[0]);
        assert_eq!(seen.borrow()[&1].id, ids[1]);
    }
    columns(&runtime, &[0, 1]);
}

#[test]
fn removed_tile_keeps_its_slot_until_the_outgoing_animation_finishes() {
    let live = Rc::new(RefCell::new(vec![0, 1, 2]));
    let seen = Samples::default();
    let controller = SliverAnimatedGridController::with_duration(3, STEP);
    let mut runtime = mounted(
        SliverAnimatedGrid::animated(3, SliverGridDelegate::max_cross_axis_extent(100.), {
            let seen = seen.clone();
            let live = live.clone();
            move |index, item| record(&seen, live.borrow()[index], item)
        })
        .controller(controller.clone()),
    );
    let now = Instant::now();
    frame(&mut runtime, now);
    columns(&runtime, &[0, 1, 2]);
    live.borrow_mut().remove(0);
    let at = now + STEP;
    let id = controller
        .remove_at_with_builder_and_duration(0, at, STEP, {
            let seen = seen.clone();
            move |item| record(&seen, 0, item)
        })
        .unwrap();
    assert_eq!(controller.item_count(), 2);
    for (elapsed, value) in [(0, 1.), (50, 0.5)] {
        samples_for(
            &mut runtime,
            at + Duration::from_millis(elapsed),
            &seen,
            &[value, 1., 1.],
        );
        assert_eq!(seen.borrow()[&0].id, id);
        columns(&runtime, &[0, 1, 2]);
    }
    frame(&mut runtime, at + STEP + Duration::from_millis(1));
    assert!(bounds(&runtime, 0).is_none());
    columns(&runtime, &[1, 2]);
}

#[test]
fn all_removed_tiles_stop_using_the_live_builder_immediately() {
    let controller = SliverAnimatedGridController::with_duration(3, STEP);
    let seen = Samples::default();
    let mut runtime = mounted(
        SliverAnimatedGrid::new(3, SliverGridDelegate::max_cross_axis_extent(100.), tile)
            .controller(controller.clone()),
    );
    let now = Instant::now();
    frame(&mut runtime, now);
    columns(&runtime, &[0, 1, 2]);
    let at = now + STEP;
    assert_eq!(
        controller
            .remove_all_with_builder_and_duration(at, STEP, {
                let seen = seen.clone();
                move |item| record(&seen, item.id as usize + 9, item)
            })
            .len(),
        3,
    );
    assert_eq!(controller.item_count(), 0);
    for (elapsed, value) in [(0, 1.), (50, 0.5)] {
        frame(&mut runtime, at + Duration::from_millis(elapsed));
        columns(&runtime, &[10, 11, 12]);
        for index in 0..3 {
            assert!(bounds(&runtime, index).is_none());
            assert_eq!(seen.borrow()[&(index + 10)].value, value);
        }
    }
    frame(&mut runtime, at + STEP + Duration::from_millis(1));
    for index in 0..3 {
        assert!(bounds(&runtime, 10 + index).is_none());
    }
}

#[test]
fn the_box_grid_routes_single_and_batch_mutations_to_the_inner_sliver() {
    let grid = AnimatedGrid::new(2, SliverGridDelegate::max_cross_axis_extent(100.), tile);
    let controller = grid.animation_controller();
    let mut runtime = Runtime::new(Directionality::new(TextDirection::Ltr, grid).into()).unwrap();
    let time = Instant::now();
    frame(&mut runtime, time);
    columns(&runtime, &[0, 1]);

    let at = time + STEP;
    controller.insert(0, at);
    frame(&mut runtime, at);
    columns(&runtime, &[0, 1, 2]);
    let at = at + Duration::from_millis(350);

    controller.remove_at_with_builder_and_duration(2, at, STEP, |_| tile(72));
    frame(&mut runtime, at);
    assert!(bounds(&runtime, 2).is_none());
    assert!(bounds(&runtime, 72).is_some());
    let at = at + STEP + Duration::from_millis(1);
    frame(&mut runtime, at);
    assert!(bounds(&runtime, 72).is_none());

    controller.insert_all(0, 2, at);
    frame(&mut runtime, at);
    columns(&runtime, &[0, 1, 2, 3]);
    let at = at + Duration::from_millis(350);
    frame(&mut runtime, at);

    controller.remove_all_with_builder_and_duration(at, STEP, |item| tile(100 + item.id as usize));
    frame(&mut runtime, at);
    for index in 0..4 {
        assert!(bounds(&runtime, index).is_none());
    }
    let outgoing: Vec<_> = (101..108)
        .filter(|&index| bounds(&runtime, index).is_some())
        .collect();
    assert_eq!(outgoing.len(), 4);
    frame(&mut runtime, at + STEP + Duration::from_millis(1));
    assert!(
        outgoing
            .into_iter()
            .all(|index| bounds(&runtime, index).is_none())
    );
}

#[test]
fn grid_mutations_preserve_the_extent_of_a_preceding_sliver() {
    let controller = SliverAnimatedGridController::new(3);
    let clock = Instant::now();
    let grid = SliverAnimatedGrid::new(3, SliverGridDelegate::max_cross_axis_extent(100.), tile)
        .controller(controller.clone());
    let list = SliverList::list([
        Widget::box_(Size::new(800., 100.), Color::WHITE),
        Widget::box_(Size::new(800., 100.), Color::WHITE),
    ]);
    let slivers = [Box::new(list) as Box<dyn Sliver>, Box::new(grid)];
    let mut runtime = Runtime::new(
        Directionality::new(TextDirection::Ltr, CustomScrollView::new(slivers)).into(),
    )
    .unwrap();
    frame(&mut runtime, clock);
    assert_eq!(bounds(&runtime, 0).unwrap().origin.y, 200.);
    columns(&runtime, &[0, 1, 2]);
    let inserted_at = clock + STEP;
    controller.insert(3, inserted_at);
    let removed_at = inserted_at + Duration::from_millis(350);
    frame(&mut runtime, removed_at);
    columns(&runtime, &[0, 1, 2, 3]);

    let sample = Rc::new(RefCell::new(None));
    controller.remove_at_with_builder_and_duration(0, removed_at, Duration::from_secs(1), {
        let sample = sample.clone();
        move |item| {
            *sample.borrow_mut() = Some(item.value);
            tile(70)
        }
    });
    frame(&mut runtime, removed_at);
    assert!(bounds(&runtime, 3).is_none());
    frame(&mut runtime, removed_at + Duration::from_millis(500));
    assert_eq!(*sample.borrow(), Some(0.5));
    columns(&runtime, &[70, 0, 1, 2]);
    assert_eq!(bounds(&runtime, 0).unwrap().origin.y, 200.);
    frame(&mut runtime, removed_at + Duration::from_millis(1001));
    assert!(bounds(&runtime, 70).is_none());
    columns(&runtime, &[0, 1, 2]);
    assert_eq!(bounds(&runtime, 0).unwrap().origin.y, 200.);
}

#[test]
fn replacement_grid_delegates_look_up_previous_keys_without_eager_building() {
    use std::cell::Cell;

    let looked_up = Rc::new(Cell::new(0));
    let build = |count| {
        let grid = SliverAnimatedGrid::new(
            count,
            SliverGridDelegate::max_cross_axis_extent(100.)
                .main_axis_spacing(10.)
                .cross_axis_spacing(10.),
            tile,
        )
        .find_child_index_callback({
            let looked_up = looked_up.clone();
            move |_| {
                looked_up.set(looked_up.get() + 1);
                None
            }
        });
        let grid: Box<dyn Sliver> = Box::new(grid);
        Directionality::new(TextDirection::Ltr, CustomScrollView::new([grid])).into()
    };
    let mut runtime = Runtime::new(build(7)).unwrap();
    let at = Instant::now();
    frame(&mut runtime, at);
    assert_eq!(looked_up.get(), 0);
    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, build(77)).unwrap();
    frame(&mut runtime, at + Duration::from_millis(1));
    assert!(looked_up.get() > 0);
    assert!(bounds(&runtime, 0).is_some());
    assert!(bounds(&runtime, 76).is_none());
}

#[test]
fn a_logical_key_lookup_keeps_state_when_an_outgoing_slot_precedes_reordered_tiles() {
    let live = Rc::new(RefCell::new(vec![0, 1, 2, 3]));
    let lookups = Rc::new(RefCell::new(Vec::new()));
    let controller = SliverAnimatedGridController::with_duration(4, STEP);
    let grid = SliverAnimatedGrid::new(4, SliverGridDelegate::max_cross_axis_extent(100.), {
        let live = live.clone();
        move |index| tile(live.borrow()[index])
    })
    .controller(controller.clone())
    .find_child_index_callback({
        let live = live.clone();
        let lookups = lookups.clone();
        move |key| {
            let Key::Value(item) = key else { return None };
            let index = live.borrow().iter().position(|&v| v as u64 == *item);
            lookups.borrow_mut().push((*item, index));
            index
        }
    });
    let mut runtime = mounted(grid);
    let at = Instant::now();
    frame(&mut runtime, at);
    let id = |runtime: &Runtime, key| runtime.tree().element_with_key(&Key::Value(key));
    let original = [id(&runtime, 1), id(&runtime, 2), id(&runtime, 3)];
    assert!(original.iter().all(Option::is_some));
    assert!(lookups.borrow().is_empty());

    let at = at + STEP;
    controller.remove_at_with_builder_and_duration(0, at, STEP, |_| tile(70));
    live.replace(vec![3, 1, 2]);
    frame(&mut runtime, at + Duration::from_millis(50));
    assert!(lookups.borrow().contains(&(3, Some(0))));
    assert!(lookups.borrow().contains(&(0, None)));
    columns(&runtime, &[70, 3, 1, 2]);
    for key in 1..=3 {
        assert_eq!(id(&runtime, key), original[key as usize - 1]);
    }

    frame(&mut runtime, at + STEP + Duration::from_millis(1));
    columns(&runtime, &[3, 1, 2]);
    assert!(bounds(&runtime, 70).is_none());
    for key in 1..=3 {
        assert_eq!(id(&runtime, key), original[key as usize - 1]);
    }
}
