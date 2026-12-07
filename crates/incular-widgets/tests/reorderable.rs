//! Focused behavior checks for the Flutter reorderable-list parity surface.

use incular_config::{Axis, Constraints};
use incular_core::{Color, Offset, PointerPhase, Size};
use incular_gestures::{PointerEvent, PointerGestureRecognizer};
use incular_scroll::ScrollController;
use incular_widgets::internal::{
    ReorderableDelayedDragStartListener, ReorderableDragStartListener, ReorderableList, Widget,
    WidgetTree,
};
use std::{cell::RefCell, rc::Rc, time::Duration};

fn dispatch(
    tree: &mut WidgetTree,
    pointer: u64,
    time: std::time::Instant,
    phase: PointerPhase,
    position: Offset,
) {
    let _ = tree.dispatch_gesture(PointerEvent {
        pointer,
        position,
        phase,
        time,
    });
}

/// Runs 16 ms frames (pre-layout animation tick, then layout) for 400 ms
/// after `from`: long enough for Flutter's 250 ms drop animation.
fn settle(tree: &mut WidgetTree, from: std::time::Instant, size: Size) {
    for frame in 1..=25 {
        let _ = tree.tick_animations(from + Duration::from_millis(16 * frame));
        tree.layout(Constraints::tight(size)).expect("layout");
    }
}

/// A 60 px row keyed by its index, for [`row_y`].
fn keyed_row(index: usize) -> Widget {
    Widget::box_(Size::new(100., 60.), Color::rgba(index as u8, 0, 0, 255))
        .with_key(incular_widgets::internal::Key::Value(1000 + index as u64))
}

/// The global y of the keyed row's top edge.
fn row_y(tree: &WidgetTree, index: usize) -> f32 {
    let id = tree
        .element_with_key(&incular_widgets::internal::Key::Value(1000 + index as u64))
        .expect("row is mounted");
    let (transform, _) = tree.element_geometry(id).expect("row is laid out");
    transform.transform_point(Offset::ZERO).y
}

fn row(index: usize) -> Widget {
    Widget::box_(Size::new(100., 40.), Color::rgba(index as u8, 0, 0, 255))
}

#[test]
fn reorder_controller_adjusts_legacy_and_final_destinations() {
    let controller = incular_widgets::internal::SliverReorderController::new(4);

    assert!(controller.reorder(1, 4));
    assert_eq!(controller.order(), vec![0, 2, 3, 1]);
    assert!(!controller.reorder(3, 3));

    assert!(controller.reorder(3, 1));
    assert_eq!(controller.order(), vec![0, 1, 2, 3]);
    assert!(!controller.reorder(4, 0));
}

#[test]
fn box_reorderable_list_uses_listener_index_and_flutter_callback_conventions() {
    let starts = Rc::new(RefCell::new(Vec::new()));
    let ends = Rc::new(RefCell::new(Vec::new()));
    let reorders = Rc::new(RefCell::new(Vec::new()));
    let scroll = ScrollController::new();
    let list = ReorderableList::new(4, |index| {
        ReorderableDragStartListener::new(index, row(index))
    })
    .item_extent(40.)
    .scroll_direction(Axis::Vertical)
    .controller(scroll.clone())
    .on_reorder({
        let reorders = reorders.clone();
        move |old, new| reorders.borrow_mut().push((old, new))
    })
    .on_reorder_start({
        let starts = starts.clone();
        move |index| starts.borrow_mut().push(index)
    })
    .on_reorder_end({
        let ends = ends.clone();
        move |index| ends.borrow_mut().push(index)
    });
    let order = list.reorder_controller();
    let mut tree = WidgetTree::new();
    tree.mount(list.into()).unwrap();
    tree.layout(Constraints::tight(Size::new(100., 140.)))
        .expect("layout");

    assert_eq!(scroll.max_offset(), 20.);
    let now = std::time::Instant::now();
    dispatch(&mut tree, 1, now, PointerPhase::Down, Offset::new(10., 20.));
    dispatch(
        &mut tree,
        1,
        now + Duration::from_millis(1),
        PointerPhase::Move,
        Offset::new(10., 24.),
    );
    dispatch(
        &mut tree,
        1,
        now + Duration::from_millis(2),
        PointerPhase::Move,
        Offset::new(10., 130.),
    );
    dispatch(
        &mut tree,
        1,
        now + Duration::from_millis(3),
        PointerPhase::Up,
        Offset::new(10., 130.),
    );

    // Flutter reports onReorder after the 250 ms drop animation.
    assert!(reorders.borrow().is_empty());
    settle(
        &mut tree,
        now + Duration::from_millis(3),
        Size::new(100., 140.),
    );
    assert_eq!(order.order(), vec![1, 2, 3, 0]);
    assert_eq!(*starts.borrow(), vec![0]);
    assert_eq!(*reorders.borrow(), vec![(0, 4)]);
    assert_eq!(*ends.borrow(), vec![4]);
}

#[test]
fn keyed_drag_listener_retains_its_identity_and_respects_enabled() {
    let rows = Rc::new(RefCell::new(vec![0, 1, 2, 3]));
    let list = ReorderableList::new(4, {
        let rows = rows.clone();
        move |index| {
            let row = rows.borrow()[index];
            Widget::from(ReorderableDragStartListener::new(index, keyed_row(row)).enabled(row != 0))
                .with_key(row as u64)
        }
    })
    .item_extent(60.)
    .on_reorder_item({
        let rows = rows.clone();
        move |from, to| {
            let mut rows = rows.borrow_mut();
            let row = rows.remove(from);
            rows.insert(to, row);
        }
    });
    let order = list.reorder_controller();
    let size = Size::new(100., 240.);
    let key = incular_widgets::internal::Key::Value(1);
    let mut tree = WidgetTree::new();
    tree.mount(list.into()).unwrap();
    tree.layout(Constraints::tight(size)).unwrap();
    let listener_id = tree.element_with_key(&key).expect("keyed drag listener");
    let now = std::time::Instant::now();

    for (index, y) in [(0, 30.), (1, 90.)] {
        let start = now + Duration::from_millis(500 * index);
        let move_at = start + Duration::from_millis(1);
        let up_at = start + Duration::from_millis(2);
        dispatch(&mut tree, 1, start, PointerPhase::Down, Offset::new(10., y));
        dispatch(
            &mut tree,
            1,
            move_at,
            PointerPhase::Move,
            Offset::new(10., 234.),
        );
        tree.layout(Constraints::tight(size)).unwrap();
        dispatch(
            &mut tree,
            1,
            up_at,
            PointerPhase::Up,
            Offset::new(10., 234.),
        );
        settle(&mut tree, up_at, size);
        if index == 0 {
            assert_eq!(
                order.order(),
                [0, 1, 2, 3],
                "disabled handle cannot reorder"
            );
            assert_eq!(row_y(&tree, 0), 0.);
        } else {
            assert_eq!(
                order.order(),
                [0, 2, 1, 3],
                "keyed enabled handle must reorder"
            );
            assert_eq!(row_y(&tree, 1), 120.);
        }
    }
    assert_eq!(tree.element_with_key(&key), Some(listener_id));
}

#[test]
fn adjusted_on_reorder_item_reports_post_removal_index_and_same_drop_ends() {
    let reorders = Rc::new(RefCell::new(Vec::new()));
    let ends = Rc::new(RefCell::new(Vec::new()));
    let list = ReorderableList::new(3, |index| {
        ReorderableDragStartListener::new(index, row(index))
    })
    .item_extent(40.)
    .on_reorder_item({
        let reorders = reorders.clone();
        move |old, new| reorders.borrow_mut().push((old, new))
    })
    .on_reorder_end({
        let ends = ends.clone();
        move |index| ends.borrow_mut().push(index)
    });
    let order = list.reorder_controller();
    let mut tree = WidgetTree::new();
    tree.mount(list.into()).unwrap();
    tree.layout(Constraints::tight(Size::new(100., 140.)))
        .expect("layout");

    let now = std::time::Instant::now();
    dispatch(&mut tree, 2, now, PointerPhase::Down, Offset::new(10., 60.));
    // Flutter 3.41.7 widgets/reorderable_list.dart ReorderableDragStartListener
    // uses ImmediateMultiDragGestureRecognizer, which starts at pointer down.
    // Incular's listener drags through the pan recognizer, which accepts only
    // after kPanSlop = 36 (touch slops, no device kind; gestures/constants.dart).
    // The drag therefore moves 40px out and back, so the drop lands on the
    // starting slot exactly as in the original scenario.
    dispatch(
        &mut tree,
        2,
        now + Duration::from_millis(1),
        PointerPhase::Move,
        Offset::new(10., 100.),
    );
    dispatch(
        &mut tree,
        2,
        now + Duration::from_millis(2),
        PointerPhase::Move,
        Offset::new(10., 60.),
    );
    dispatch(
        &mut tree,
        2,
        now + Duration::from_millis(3),
        PointerPhase::Up,
        Offset::new(10., 60.),
    );

    assert_eq!(order.order(), vec![0, 1, 2]);
    assert!(reorders.borrow().is_empty());
    assert_eq!(*ends.borrow(), vec![1]);
}

#[test]
fn delayed_listener_rejects_early_motion_and_starts_after_long_press() {
    let starts = Rc::new(RefCell::new(Vec::new()));
    let ends = Rc::new(RefCell::new(Vec::new()));
    let reorders = Rc::new(RefCell::new(Vec::new()));
    let list = ReorderableList::new(4, |index| {
        ReorderableDelayedDragStartListener::new(index, row(index))
    })
    .item_extent(40.)
    .on_reorder_item({
        let reorders = reorders.clone();
        move |old, new| reorders.borrow_mut().push((old, new))
    })
    .on_reorder_start({
        let starts = starts.clone();
        move |index| starts.borrow_mut().push(index)
    })
    .on_reorder_end({
        let ends = ends.clone();
        move |index| ends.borrow_mut().push(index)
    });
    let order = list.reorder_controller();
    let mut tree = WidgetTree::new();
    tree.mount(list.into()).unwrap();
    tree.layout(Constraints::tight(Size::new(100., 140.)))
        .expect("layout");

    let now = std::time::Instant::now();
    dispatch(&mut tree, 3, now, PointerPhase::Down, Offset::new(10., 20.));
    dispatch(
        &mut tree,
        3,
        now + Duration::from_millis(100),
        PointerPhase::Move,
        Offset::new(10., 100.),
    );
    dispatch(
        &mut tree,
        3,
        now + Duration::from_millis(101),
        PointerPhase::Up,
        Offset::new(10., 100.),
    );
    assert_eq!(order.order(), vec![0, 1, 2, 3]);
    assert!(starts.borrow().is_empty());

    dispatch(
        &mut tree,
        4,
        now + Duration::from_secs(1),
        PointerPhase::Down,
        Offset::new(10., 20.),
    );
    dispatch(
        &mut tree,
        4,
        now + Duration::from_secs(1) + PointerGestureRecognizer::LONG_PRESS_TIMEOUT,
        PointerPhase::Move,
        Offset::new(10., 20.),
    );
    dispatch(
        &mut tree,
        4,
        now + Duration::from_secs(1)
            + PointerGestureRecognizer::LONG_PRESS_TIMEOUT
            + Duration::from_millis(1),
        PointerPhase::Move,
        Offset::new(10., 130.),
    );
    dispatch(
        &mut tree,
        4,
        now + Duration::from_secs(1)
            + PointerGestureRecognizer::LONG_PRESS_TIMEOUT
            + Duration::from_millis(2),
        PointerPhase::Up,
        Offset::new(10., 130.),
    );

    settle(
        &mut tree,
        now + Duration::from_secs(1) + PointerGestureRecognizer::LONG_PRESS_TIMEOUT,
        Size::new(100., 140.),
    );
    assert_eq!(order.order(), vec![1, 2, 3, 0]);
    assert_eq!(*starts.borrow(), vec![0]);
    assert_eq!(*reorders.borrow(), vec![(0, 3)]);
    assert_eq!(*ends.borrow(), vec![4]);
}

#[test]
fn box_reorderable_list_requires_an_enabled_listener_for_a_drag() {
    let order = {
        let list = ReorderableList::new(2, row)
            .item_extent(40.)
            .with_reorder_controller(incular_widgets::internal::SliverReorderController::new(2));
        let order = list.reorder_controller();
        let mut tree = WidgetTree::new();
        tree.mount(list.into()).unwrap();
        tree.layout(Constraints::tight(Size::new(100., 80.)))
            .expect("layout");
        let now = std::time::Instant::now();
        dispatch(&mut tree, 5, now, PointerPhase::Down, Offset::new(10., 20.));
        dispatch(
            &mut tree,
            5,
            now + Duration::from_millis(1),
            PointerPhase::Move,
            Offset::new(10., 65.),
        );
        dispatch(
            &mut tree,
            5,
            now + Duration::from_millis(2),
            PointerPhase::Up,
            Offset::new(10., 65.),
        );
        order.order()
    };
    assert_eq!(order, vec![0, 1]);

    let disabled = ReorderableDragStartListener::new(0, row(0)).enabled(false);
    let list = ReorderableList::new(2, move |index| {
        if index == 0 {
            disabled.clone()
        } else {
            ReorderableDragStartListener::new(index, row(index))
        }
    })
    .item_extent(40.);
    let order = list.reorder_controller();
    let mut tree = WidgetTree::new();
    tree.mount(list.into()).unwrap();
    tree.layout(Constraints::tight(Size::new(100., 80.)))
        .expect("layout");
    let now = std::time::Instant::now();
    dispatch(&mut tree, 6, now, PointerPhase::Down, Offset::new(10., 20.));
    dispatch(
        &mut tree,
        6,
        now + Duration::from_millis(1),
        PointerPhase::Move,
        Offset::new(10., 80.),
    );
    dispatch(
        &mut tree,
        6,
        now + Duration::from_millis(2),
        PointerPhase::Up,
        Offset::new(10., 80.),
    );
    assert_eq!(order.order(), vec![0, 1]);
}

/// gestures-006: the long-press deadline fires on a frame tick (before any
/// movement), as it does in a running app, and the drag must still start.
/// Flutter's `ReorderableDelayedDragStartListener` is one
/// `DelayedMultiDragGestureRecognizer` with the `kLongPressTimeout` delay.
#[test]
fn delayed_listener_starts_reorder_when_deadline_fires_on_frame() {
    let starts = Rc::new(RefCell::new(Vec::new()));
    let list = ReorderableList::new(4, |index| {
        ReorderableDelayedDragStartListener::new(index, row(index))
    })
    .item_extent(40.)
    .on_reorder_start({
        let starts = starts.clone();
        move |index| starts.borrow_mut().push(index)
    });
    let order = list.reorder_controller();
    let mut tree = WidgetTree::new();
    tree.mount(list.into()).unwrap();
    tree.layout(Constraints::tight(Size::new(100., 140.)))
        .expect("layout");

    let now = std::time::Instant::now();
    let hold = PointerGestureRecognizer::LONG_PRESS_TIMEOUT;
    dispatch(&mut tree, 5, now, PointerPhase::Down, Offset::new(10., 20.));
    // A frame lands after the deadline; the timer path accepts the drag.
    tree.pump_gesture_timers(now + hold + Duration::from_millis(1));
    assert_eq!(*starts.borrow(), vec![0]);
    dispatch(
        &mut tree,
        5,
        now + hold + Duration::from_millis(2),
        PointerPhase::Move,
        Offset::new(10., 130.),
    );
    dispatch(
        &mut tree,
        5,
        now + hold + Duration::from_millis(3),
        PointerPhase::Up,
        Offset::new(10., 130.),
    );
    settle(&mut tree, now + hold, Size::new(100., 140.));
    assert_eq!(order.order(), vec![1, 2, 3, 0]);
}

#[test]
fn drop_index_follows_the_proxy_geometry_not_the_pointer_row() {
    // Flutter 3.41.7 widgets/reorderable_list.dart _dragUpdateItems: row 0
    // (60 px) dragged down 150 px has its proxy at 150..210. Row 2 (120..180)
    // claims the slot because the proxy's start lies in its leading half, so
    // the insertion index is 2 (harness gestures__reorderable_list_long_press
    // reports onReorderEnd(2)), although the pointer ends over row 2's end.
    let ends = Rc::new(RefCell::new(Vec::new()));
    let reorders = Rc::new(RefCell::new(Vec::new()));
    let list = ReorderableList::new(3, |index| {
        ReorderableDelayedDragStartListener::new(
            index,
            Widget::box_(Size::new(100., 60.), Color::rgba(index as u8, 0, 0, 255)),
        )
    })
    .item_extent(60.)
    .on_reorder_end({
        let ends = ends.clone();
        move |index| ends.borrow_mut().push(index)
    })
    .on_reorder({
        let reorders = reorders.clone();
        move |from, to| reorders.borrow_mut().push((from, to))
    });
    let order = list.reorder_controller();
    let mut tree = WidgetTree::new();
    tree.mount(list.into()).unwrap();
    tree.layout(Constraints::tight(Size::new(100., 600.)))
        .expect("layout");

    let now = std::time::Instant::now();
    let hold = PointerGestureRecognizer::LONG_PRESS_TIMEOUT;
    dispatch(&mut tree, 5, now, PointerPhase::Down, Offset::new(10., 30.));
    tree.pump_gesture_timers(now + hold + Duration::from_millis(1));
    dispatch(
        &mut tree,
        5,
        now + hold + Duration::from_millis(2),
        PointerPhase::Move,
        Offset::new(10., 180.),
    );
    dispatch(
        &mut tree,
        5,
        now + hold + Duration::from_millis(3),
        PointerPhase::Up,
        Offset::new(10., 180.),
    );
    assert_eq!(*ends.borrow(), vec![2]);
    assert!(reorders.borrow().is_empty());
    settle(&mut tree, now + hold, Size::new(100., 600.));
    assert_eq!(*reorders.borrow(), vec![(0, 2)]);
    assert_eq!(order.order(), vec![1, 0, 2]);
}

/// gestures-006: Flutter 3.41.7 widgets/reorderable_list.dart. The dragged
/// row is the proxy (`_DragItemProxy`) and follows the drag; the rows it
/// passes move aside over 250 ms with `Curves.easeInOut`
/// (`_ReorderableItemState.updateForGap`); the release animates the proxy
/// into its slot (`_DragInfo.end` reverses `_proxyAnimation`) and only then
/// reports `onReorder` (`_dropCompleted`). Values from the harness scenario
/// gestures__reorderable_list_long_press (row 1 at 59.517 one frame after the
/// gap starts moving).
#[test]
fn reorder_drag_moves_a_proxy_opens_a_gap_and_reports_after_the_drop() {
    let ends = Rc::new(RefCell::new(Vec::new()));
    let reorders = Rc::new(RefCell::new(Vec::new()));
    let list = ReorderableList::new(3, |index| {
        ReorderableDelayedDragStartListener::new(index, keyed_row(index))
    })
    .item_extent(60.)
    .on_reorder_end({
        let ends = ends.clone();
        move |index| ends.borrow_mut().push(index)
    })
    .on_reorder({
        let reorders = reorders.clone();
        move |from, to| reorders.borrow_mut().push((from, to))
    });
    let order = list.reorder_controller();
    let size = Size::new(100., 600.);
    let mut tree = WidgetTree::new();
    tree.mount(list.into()).unwrap();
    tree.layout(Constraints::tight(size)).expect("layout");

    let now = std::time::Instant::now();
    let hold = PointerGestureRecognizer::LONG_PRESS_TIMEOUT;
    dispatch(&mut tree, 7, now, PointerPhase::Down, Offset::new(10., 30.));
    tree.pump_gesture_timers(now + hold);
    let frame = now + hold + Duration::from_millis(16);
    dispatch(
        &mut tree,
        7,
        frame - Duration::from_millis(1),
        PointerPhase::Move,
        Offset::new(10., 180.),
    );
    let _ = tree.tick_animations(frame);
    tree.layout(Constraints::tight(size)).expect("layout");
    assert!(
        (row_y(&tree, 0) - 150.).abs() < 0.01,
        "the proxy follows the drag"
    );
    assert!(
        (row_y(&tree, 1) - 60.).abs() < 0.01,
        "the gap starts moving next frame"
    );
    assert!((row_y(&tree, 2) - 120.).abs() < 0.01);

    let next = frame + Duration::from_millis(16);
    let _ = tree.tick_animations(next);
    tree.layout(Constraints::tight(size)).expect("layout");
    assert!(
        (row_y(&tree, 1) - 59.517).abs() < 0.01,
        "{}",
        row_y(&tree, 1)
    );

    dispatch(
        &mut tree,
        7,
        next + Duration::from_millis(1),
        PointerPhase::Up,
        Offset::new(10., 180.),
    );
    assert_eq!(*ends.borrow(), vec![2]);
    let drop = next + Duration::from_millis(32);
    let _ = tree.tick_animations(drop);
    tree.layout(Constraints::tight(size)).expect("layout");
    let landing = row_y(&tree, 0);
    assert!(
        landing > 60. && landing < 150.,
        "the proxy drops toward 60: {landing}"
    );
    assert!(reorders.borrow().is_empty(), "onReorder waits for the drop");

    settle(&mut tree, drop, size);
    assert_eq!(*reorders.borrow(), vec![(0, 2)]);
    assert_eq!(order.order(), vec![1, 0, 2]);
    // `_dragReset`: the gaps reset and the builder (by index) fills the
    // slots again.
    for index in 0..3 {
        assert!((row_y(&tree, index) - 60. * index as f32).abs() < 0.01);
    }
}

#[test]
fn box_reorderable_passes_dimensioned_extents_down_to_intrinsic_children() {
    let extents = [10., 20., 30., 40., 50.];
    let seen = Rc::new(RefCell::new(Vec::new()));
    let list = ReorderableList::new(extents.len(), |index| {
        Widget::from(incular_widgets::Text::new(format!("Item {index}")))
            .with_key(incular_widgets::internal::Key::Value(1000 + index as u64))
    })
    .item_extent_builder_with_dimensions({
        let seen = seen.clone();
        move |index, dimensions| {
            seen.borrow_mut().push((index, dimensions));
            Some(extents[index])
        }
    })
    .on_reorder_item(|_, _| {});
    let mut tree = WidgetTree::new();
    tree.mount(
        incular_widgets::Directionality::new(incular_widgets::TextDirection::Ltr, list).into(),
    )
    .unwrap();
    assert!(seen.borrow().is_empty());
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();

    let mut top = 0.;
    for (index, extent) in extents.into_iter().enumerate() {
        let id = tree
            .element_with_key(&incular_widgets::internal::Key::Value(1000 + index as u64))
            .expect("text is mounted");
        assert_eq!(tree.element_bounds(id).unwrap().size.height, extent);
        assert_eq!(row_y(&tree, index), top);
        top += extent;
    }
    let seen = seen.borrow();
    assert_eq!(seen.len(), 5);
    for (index, &(called_index, dimensions)) in seen.iter().enumerate() {
        assert_eq!(called_index, index);
        assert_eq!(dimensions.viewport_main_axis_extent, 600.);
        assert_eq!(dimensions.cross_axis_extent, 800.);
        assert_eq!(dimensions.scroll_offset, 0.);
        assert_eq!(dimensions.preceding_scroll_extent, 0.);
    }
}

#[test]
fn reorder_revises_varied_slot_geometry_after_a_pointer_drop() {
    let extents = Rc::new(RefCell::new(vec![10., 20., 30., 40., 50.]));
    let seen = Rc::new(RefCell::new(Vec::new()));
    let list = ReorderableList::new(5, |index| {
        ReorderableDragStartListener::new(index, keyed_row(index))
    })
    .item_extent_builder_with_dimensions({
        let extents = extents.clone();
        let seen = seen.clone();
        move |index, dimensions| {
            let extent = extents.borrow()[index] + (dimensions.cross_axis_extent - 100.) / 10.;
            seen.borrow_mut().push((index, extent));
            Some(extent)
        }
    })
    .on_reorder_item({
        let extents = extents.clone();
        move |from, to| {
            let mut extents = extents.borrow_mut();
            let extent = extents.remove(from);
            extents.insert(to, extent);
        }
    });
    let order = list.reorder_controller();
    let mut tree = WidgetTree::new();
    tree.mount(list.into()).unwrap();
    let size = Size::new(100., 180.);
    tree.layout(Constraints::tight(size)).unwrap();
    assert_eq!(row_y(&tree, 4), 100.);

    let now = std::time::Instant::now();
    for (ms, phase, y) in [
        (0, PointerPhase::Down, 5.),
        (1, PointerPhase::Move, 9.),
        (2, PointerPhase::Move, 165.),
        (3, PointerPhase::Up, 165.),
    ] {
        dispatch(
            &mut tree,
            1,
            now + Duration::from_millis(ms),
            phase,
            Offset::new(10., y),
        );
    }
    assert_eq!(order.order(), [0, 1, 2, 3, 4]);
    settle(&mut tree, now + Duration::from_millis(3), size);
    assert_eq!(order.order(), [1, 2, 3, 4, 0]);
    assert_eq!(*extents.borrow(), [20., 30., 40., 50., 10.]);
    assert_eq!(row_y(&tree, 4), 140.);
    assert_eq!(
        &seen.borrow()[seen.borrow().len() - 5..],
        &[(0, 20.), (1, 30.), (2, 40.), (3, 50.), (4, 10.)]
    );

    tree.layout(Constraints::tight(Size::new(200., 180.)))
        .unwrap();
    assert_eq!(row_y(&tree, 3), 120.);
}

#[test]
fn reorderable_fixed_and_prototype_extents_override_each_texts_requested_height() {
    use incular_widgets::{Directionality, SizedBox, Text, TextDirection};

    for prototype in [false, true] {
        let list = ReorderableList::new(3, |index| {
            SizedBox::new().height(20. + index as f32 * 10.).child(
                ReorderableDragStartListener::new(
                    index,
                    Widget::from(Text::new(index.to_string()))
                        .with_key(incular_widgets::internal::Key::Value(1000 + index as u64)),
                ),
            )
        })
        .on_reorder_item(|_, _| {});
        let list = if prototype {
            list.prototype_item(SizedBox::new().height(30.).child(Text::new("3")))
        } else {
            list.item_extent(30.)
        };
        let mut tree = WidgetTree::new();
        tree.mount(Directionality::new(TextDirection::Ltr, list).into())
            .unwrap();
        tree.layout(Constraints::tight(Size::new(800., 600.)))
            .unwrap();
        for index in 0..3 {
            let id = tree
                .element_with_key(&incular_widgets::internal::Key::Value(1000 + index as u64))
                .expect("intrinsic text is mounted");
            assert_eq!(tree.element_bounds(id).unwrap().size.height, 30.);
        }
    }
}

#[test]
fn raw_reorderable_keeps_the_second_rows_position_during_a_small_drag() {
    use incular_widgets::{
        CustomScrollView, Directionality, SizedBox, Sliver, SliverReorderableList, Text,
        TextDirection,
    };

    for mode in 0..3 {
        let started = Rc::new(RefCell::new(Vec::new()));
        let list = SliverReorderableList::new(5, |index| {
            let row = SizedBox::new().height(100.).child(
                Widget::from(Text::new(index.to_string()))
                    .with_key(incular_widgets::internal::Key::Value(1000 + index as u64)),
            );
            ReorderableDragStartListener::new(index, row)
        })
        .on_reorder_item(|_, _| {})
        .on_reorder_start({
            let started = started.clone();
            move |index| started.borrow_mut().push(index)
        });
        let list = match mode {
            1 => list.prototype_item(
                SizedBox::new()
                    .height(100.)
                    .width(100.)
                    .child(Text::new("prototype")),
            ),
            2 => list.item_extent(100.),
            _ => list,
        };
        let slivers: Vec<Box<dyn Sliver>> = vec![Box::new(list)];
        let scroll = CustomScrollView::new(slivers);
        let mut tree = WidgetTree::new();
        tree.mount(Directionality::new(TextDirection::Ltr, scroll).into())
            .unwrap();
        let size = Size::new(800., 600.);
        tree.layout(Constraints::tight(size)).unwrap();
        assert_eq!(row_y(&tree, 1), 100.);
        let now = std::time::Instant::now();
        dispatch(
            &mut tree,
            1,
            now,
            PointerPhase::Down,
            Offset::new(400., 50.),
        );
        let hold = PointerGestureRecognizer::LONG_PRESS_TIMEOUT;
        let at = now + hold;
        tree.pump_gesture_timers(at);
        dispatch(&mut tree, 1, at, PointerPhase::Move, Offset::new(400., 70.));
        let _ = tree.tick_animations(at);
        assert_eq!(
            *started.borrow(),
            [0],
            "mode {mode} must actually start a drag"
        );
        tree.layout(Constraints::tight(size)).unwrap();
        assert_eq!(row_y(&tree, 1), 100., "mode {mode}");
        dispatch(
            &mut tree,
            1,
            at + Duration::from_millis(1),
            PointerPhase::Up,
            Offset::new(400., 70.),
        );
        settle(&mut tree, at + Duration::from_millis(1), size);
        assert_eq!(row_y(&tree, 1), 100., "mode {mode} after release");
    }
}

#[test]
fn zero_count_builds_no_reorder_rows_and_leaves_neighboring_slivers_at_exact_offsets() {
    use incular_widgets::{
        CustomScrollView, SizedBox, Sliver, SliverReorderableList, SliverToBoxAdapter,
    };
    let calls = Rc::new(RefCell::new(Vec::new()));
    let empty = SliverReorderableList::new(0, {
        let calls = calls.clone();
        move |index| {
            calls.borrow_mut().push(index);
            keyed_row(index)
        }
    })
    .on_reorder_item(|_, _| {});
    let slivers: Vec<Box<dyn Sliver>> = vec![
        Box::new(SliverToBoxAdapter::new(
            Widget::from(SizedBox::new().height(50.)).with_key("before"),
        )),
        Box::new(empty),
        Box::new(SliverToBoxAdapter::new(
            Widget::from(SizedBox::new().height(50.)).with_key("after"),
        )),
    ];
    let mut tree = WidgetTree::new();
    tree.mount(CustomScrollView::new(slivers).into()).unwrap();
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    for (key, y) in [("before", 0.), ("after", 50.)] {
        let id = tree.element_with_key(&key.into()).unwrap();
        let bounds = tree.element_bounds(id).unwrap();
        assert_eq!(bounds.origin.y, y);
        assert_eq!(bounds.size.height, 50.);
    }
    assert!(calls.borrow().is_empty());
}

#[test]
fn reorderable_zero_count_never_reads_items_or_creates_a_scroll_range() {
    let rejected_signed_value = usize::try_from(-1_i32);
    assert!(rejected_signed_value.is_err());
    let scroll = ScrollController::new();
    let list = ReorderableList::new(usize::try_from(0_i32).unwrap(), |_| -> Widget {
        panic!("the item builder must not run for an empty reorderable list")
    })
    .controller(scroll.clone());
    let order = list.reorder_controller();
    let mut tree = WidgetTree::new();
    tree.mount(list.into()).unwrap();
    tree.layout(Constraints::tight(Size::new(100., 160.)))
        .unwrap();
    assert!(order.order().is_empty());
    assert_eq!(scroll.max_offset(), 0.);
    assert_eq!(scroll.viewport_extent(), 160.);
}

#[test]
fn reorderable_and_both_drag_listeners_layout_at_zero_area() {
    use incular_widgets::{Center, Directionality, SizedBox, Text, TextDirection};
    let list: Widget = ReorderableList::new(3, |_| Text::new("X"))
        .on_reorder_item(|_, _| {})
        .into();
    let immediate: Widget = ReorderableDragStartListener::new(1, Text::new("X")).into();
    let delayed: Widget = ReorderableDelayedDragStartListener::new(1, Text::new("X")).into();
    for surface in [list, immediate, delayed] {
        let root = Directionality::new(
            TextDirection::Ltr,
            Center::new(SizedBox::from_size(Size::ZERO).child(surface.with_key("zero"))),
        );
        let mut tree = WidgetTree::new();
        tree.mount(root.into()).unwrap();
        tree.layout(Constraints::tight(Size::new(800., 600.)))
            .unwrap();
        let zero = tree.element_with_key(&"zero".into()).unwrap();
        assert_eq!(tree.element_bounds(zero).unwrap().size, Size::ZERO);
    }
}

#[test]
fn same_reorder_listener_handles_two_touch_drags_and_releases_both() {
    let list = ReorderableList::new(3, |index| {
        ReorderableDragStartListener::new(index, Widget::box_(Size::new(100., 100.), Color::BLACK))
    })
    .on_reorder_item(|_, _| {});
    let order = list.reorder_controller();
    let mut tree = WidgetTree::new();
    tree.mount(list.into()).unwrap();
    let size = Size::new(800., 600.);
    tree.layout(Constraints::tight(size)).unwrap();
    let now = std::time::Instant::now();
    let start = Offset::new(8., 8.);
    let end = Offset::new(8., 108.);
    for pointer in [1, 2] {
        dispatch(&mut tree, pointer, now, PointerPhase::Down, start);
    }
    let at = now + PointerGestureRecognizer::LONG_PRESS_TIMEOUT;
    tree.pump_gesture_timers(at);
    for pointer in [1, 2] {
        dispatch(&mut tree, pointer, at, PointerPhase::Move, end);
    }
    settle(&mut tree, at, size);
    let release = at + Duration::from_millis(401);
    for pointer in [1, 2] {
        dispatch(&mut tree, pointer, release, PointerPhase::Up, end);
    }
    settle(&mut tree, release, size);
    let mut items = order.order();
    items.sort_unstable();
    assert_eq!(items, [0, 1, 2]);
    assert!(tree.hit_test(Offset::new(8., 10.)).is_some());
}

#[test]
fn removing_a_sliver_reorderable_during_an_active_drag_drops_its_proxy() {
    use incular_widgets::{
        Column, CustomScrollView, Expanded, GestureDetector, HitTestBehavior, Sliver,
        SliverReorderableList,
    };
    use std::cell::Cell;

    let revision = Rc::new(Cell::new(0_u64));
    let shown = Rc::new(Cell::new(false));
    let started = Rc::new(Cell::new(0));
    let completed = Rc::new(Cell::new(0));
    let root = Widget::stateful_builder(revision.clone(), {
        let started = started.clone();
        let completed = completed.clone();
        move |_| {
            let toggle = |visible| {
                let revision = revision.clone();
                let shown = shown.clone();
                GestureDetector::new(Widget::box_(Size::new(800., 40.), Color::BLACK))
                    .behavior(HitTestBehavior::Opaque)
                    .on_tap(move || {
                        shown.set(visible);
                        revision.set(revision.get() + 1);
                    })
            };
            if !shown.get() {
                return toggle(true).into();
            }
            let list = SliverReorderableList::new(5, |index| {
                ReorderableDragStartListener::new(index, keyed_row(index))
            })
            .on_reorder_start({
                let started = started.clone();
                move |_| started.set(started.get() + 1)
            })
            .on_reorder_item({
                let completed = completed.clone();
                move |_, _| completed.set(completed.get() + 1)
            });
            let children: Vec<Box<dyn Sliver>> = vec![Box::new(list)];
            Column::new([
                Widget::from(Expanded::new(CustomScrollView::new(children))),
                Widget::from(toggle(false)),
            ])
            .into()
        }
    });
    let mut tree = WidgetTree::new();
    tree.mount(root).unwrap();
    let size = Size::new(800., 600.);
    tree.layout(Constraints::tight(size)).unwrap();
    let frame_at = std::time::Instant::now();
    let send = |tree: &mut WidgetTree, pointer, ms, phase, y| {
        dispatch(
            tree,
            pointer,
            frame_at + Duration::from_millis(ms),
            phase,
            Offset::new(10., y),
        );
    };
    for (ms, phase) in [(0, PointerPhase::Down), (1, PointerPhase::Up)] {
        send(&mut tree, 1, ms, phase, 10.);
    }
    tree.layout(Constraints::tight(size)).unwrap();
    assert_eq!(row_y(&tree, 0), 0.);
    send(&mut tree, 1, 2, PointerPhase::Down, 20.);
    send(&mut tree, 1, 100, PointerPhase::Move, 220.);
    tree.layout(Constraints::tight(size)).unwrap();
    assert_eq!(started.get(), 1);
    for (ms, phase) in [(101, PointerPhase::Down), (102, PointerPhase::Up)] {
        send(&mut tree, 2, ms, phase, 580.);
    }
    tree.layout(Constraints::tight(size)).unwrap();
    assert!(
        tree.element_with_key(&incular_widgets::internal::Key::Value(1000))
            .is_none()
    );
    send(&mut tree, 1, 103, PointerPhase::Up, 220.);
    settle(&mut tree, frame_at + Duration::from_millis(103), size);
    assert_eq!(completed.get(), 0, "removed rows cannot report a late drop");
}

#[test]
fn scoped_eight_pixel_touch_slop_starts_and_drops_the_first_shifting_row() {
    use incular_config::{DeviceGestureSettings, RuntimeEnvironment};
    use incular_widgets::{
        CustomScrollView, Directionality, MediaQuery, SizedBox, Sliver, SliverReorderableList,
        Text, TextDirection,
    };

    let moved = Rc::new(RefCell::new(Vec::new()));
    let started = Rc::new(RefCell::new(Vec::new()));
    let list = SliverReorderableList::new(5, |index| {
        Widget::from(
            SizedBox::new()
                .height(100.)
                .child(ReorderableDragStartListener::new(
                    index,
                    Text::new(format!("item {index}")),
                )),
        )
        .with_key(index as u64)
    })
    .on_reorder_start({
        let started = started.clone();
        move |index| started.borrow_mut().push(index)
    })
    .on_reorder_item({
        let moved = moved.clone();
        move |from, to| moved.borrow_mut().push((from, to))
    });
    let order = list.reorder_controller();
    let slivers: Vec<Box<dyn Sliver>> = vec![Box::new(list)];
    let scene = Directionality::new(
        TextDirection::Ltr,
        MediaQuery::new(
            RuntimeEnvironment {
                gesture_settings: DeviceGestureSettings::new(Some(8.)),
                ..Default::default()
            },
            CustomScrollView::new(slivers),
        ),
    );
    let size = Size::new(800., 600.);
    let mut tree = WidgetTree::new();
    tree.mount(scene.into()).unwrap();
    tree.layout(Constraints::tight(size)).unwrap();
    let start = std::time::Instant::now();
    let touch = |tree: &mut WidgetTree, ms, phase, y| {
        let _ = tree.dispatch_pointer_gesture_in_window(
            0,
            0,
            incular_widgets::PointerDeviceKind::Touch,
            PointerEvent {
                pointer: 1,
                time: start + Duration::from_millis(ms),
                position: Offset::new(400., y),
                phase,
            },
        );
    };
    touch(&mut tree, 0, PointerPhase::Down, 50.);
    let _ = tree.pump_gesture_timers(start + Duration::from_millis(100));
    touch(&mut tree, 100, PointerPhase::Move, 60.);
    tree.layout(Constraints::tight(size)).unwrap();
    assert_eq!(*started.borrow(), [0], "ten pixels clears the scoped slop");
    touch(&mut tree, 116, PointerPhase::Move, 100.);
    tree.layout(Constraints::tight(size)).unwrap();
    touch(&mut tree, 132, PointerPhase::Up, 100.);
    settle(&mut tree, start + Duration::from_millis(132), size);
    assert_eq!(*moved.borrow(), [(0, 1)]);
    assert_eq!(order.order(), [1, 0, 2, 3, 4]);
}

#[test]
fn reorder_listener_enable_flag_controls_exact_half_row_drops() {
    use incular_widgets::{Directionality, SizedBox, Text, TextDirection};

    let size = Size::new(800., 600.);
    for delayed in [false, true] {
        for enabled in [false, true] {
            let callbacks = Rc::new(RefCell::new(Vec::new()));
            let items = Rc::new(RefCell::new(vec![0, 1, 2, 3, 4]));
            let list = ReorderableList::new(5, {
                let items = items.clone();
                move |index| {
                    let item = items.borrow()[index];
                    let label = Widget::from(Text::new(format!("item {item}")))
                        .with_key(1000 + item as u64);
                    let listener: Widget = if delayed {
                        ReorderableDelayedDragStartListener::new(index, label)
                            .enabled(enabled)
                            .into()
                    } else {
                        ReorderableDragStartListener::new(index, label)
                            .enabled(enabled)
                            .into()
                    };
                    Widget::from(SizedBox::new().height(100.).child(listener)).with_key(item as u64)
                }
            })
            .on_reorder_item({
                let callbacks = callbacks.clone();
                let items = items.clone();
                move |from, to| {
                    callbacks.borrow_mut().push((from, to));
                    let mut items = items.borrow_mut();
                    let item = items.remove(from);
                    items.insert(to, item);
                }
            });
            let mut tree = WidgetTree::new();
            tree.mount(Directionality::new(TextDirection::Ltr, list).into())
                .unwrap();
            tree.layout(Constraints::tight(size)).unwrap();
            let key = incular_widgets::internal::Key::Value(1000);
            let start = row_center(&tree, &key);
            let now = std::time::Instant::now();
            dispatch(&mut tree, 1, now, PointerPhase::Down, start);
            let held = now
                + if delayed || !enabled {
                    PointerGestureRecognizer::LONG_PRESS_TIMEOUT
                } else {
                    Duration::from_millis(100)
                };
            let _ = tree.pump_gesture_timers(held);
            let end = start + Offset::new(0., 50.);
            dispatch(&mut tree, 1, held, PointerPhase::Move, end);
            tree.layout(Constraints::tight(size)).unwrap();
            let released = held + Duration::from_millis(16);
            dispatch(&mut tree, 1, released, PointerPhase::Up, end);
            settle(&mut tree, released, size);
            let case = format!("delayed={delayed}, enabled={enabled}");
            if enabled {
                assert_eq!(*callbacks.borrow(), [(0, 1)], "{case}");
                assert_eq!(*items.borrow(), [1, 0, 2, 3, 4], "{case}");
            } else {
                assert!(callbacks.borrow().is_empty(), "{case}");
                assert_eq!(*items.borrow(), [0, 1, 2, 3, 4], "{case}");
            }
            assert_eq!(row_y(&tree, 0), if enabled { 100. } else { 0. }, "{case}");
        }
    }
}

fn row_center(tree: &WidgetTree, key: &incular_widgets::internal::Key) -> Offset {
    let element = tree.element_with_key(key).expect("row label is mounted");
    let (transform, _) = tree
        .element_geometry(element)
        .expect("row label is laid out");
    let size = tree.element_bounds(element).unwrap().size;
    transform.transform_point(Offset::new(size.width / 2., size.height / 2.))
}

#[test]
fn sliver_reorderable_releases_fixed_height_items_at_reference_drop_positions() {
    use incular_config::CrossAxisAlignment;
    use incular_widgets::internal::Key;
    use incular_widgets::{
        CustomScrollView, Directionality, Row, SizedBox, Sliver, SliverReorderableList, Text,
        TextDirection,
    };

    let list = SliverReorderableList::new(8, |index| {
        let label = Widget::from(Text::new(format!("item {index}"))).with_key(1000 + index as u64);
        let content = Row::new([label]).cross_axis_alignment(CrossAxisAlignment::Start);
        Widget::from(
            SizedBox::new()
                .height(100.)
                .child(ReorderableDragStartListener::new(index, content)),
        )
        .with_key(index as u64)
    });
    let order = list.reorder_controller();
    let slivers: Vec<Box<dyn Sliver>> = vec![Box::new(list)];
    let mut tree = WidgetTree::new();
    tree.mount(Directionality::new(TextDirection::Ltr, CustomScrollView::new(slivers)).into())
        .unwrap();
    let size = Size::new(800., 600.);
    tree.layout(Constraints::tight(size)).unwrap();

    let normal = [0, 1, 2, 3, 4, 5, 6, 7];
    let check = |tree: &WidgetTree, expected: [usize; 8]| {
        assert_eq!(order.order(), expected);
        for (slot, item) in expected.into_iter().enumerate() {
            let center = row_center(tree, &Key::Value(1000 + item as u64));
            assert_eq!(row_y(tree, item), 100. * slot as f32);
            let label = tree
                .element_with_key(&Key::Value(1000 + item as u64))
                .unwrap();
            assert_eq!(
                tree.hit_test(center) == tree.render_id(label),
                slot < 6,
                "only the first six labels are hit-testable: item {item}, slot {slot}"
            );
        }
    };
    check(&tree, normal);

    let now = std::time::Instant::now();
    for (step, (item, delta, expected)) in [
        (None, Offset::new(12., 60.), normal),
        (Some(0), Offset::new(0., 51.), [1, 0, 2, 3, 4, 5, 6, 7]),
        (Some(0), Offset::new(0., -51.), normal),
        (Some(1), Offset::new(0., 151.), [0, 2, 3, 1, 4, 5, 6, 7]),
        (Some(1), Offset::new(0., -200.), normal),
    ]
    .into_iter()
    .enumerate()
    {
        let start = item.map_or(Offset::new(12., 50.), |item| {
            row_center(&tree, &Key::Value(1000 + item as u64))
        });
        let now = now + Duration::from_millis(1000 * step as u64);
        dispatch(&mut tree, 1, now, PointerPhase::Down, start);
        let moved = now + Duration::from_millis(100);
        let _ = tree.pump_gesture_timers(moved);
        dispatch(&mut tree, 1, moved, PointerPhase::Move, start + delta);
        tree.layout(Constraints::tight(size)).unwrap();
        let released = moved + Duration::from_millis(100);
        let _ = tree.tick_animations(released);
        tree.layout(Constraints::tight(size)).unwrap();
        dispatch(&mut tree, 1, released, PointerPhase::Up, start + delta);
        settle(&mut tree, released, size);
        check(&tree, expected);
    }
}

#[test]
fn sliver_reorder_proxy_preserves_ambient_text_and_icon_paint() {
    use incular_config::CrossAxisAlignment;
    use incular_rendering::{Brush, PaintCommand, Path};
    use incular_text::TextStyle;
    use incular_widgets::internal::Key;
    use incular_widgets::{
        CustomScrollView, DefaultTextStyle, Directionality, Icon, IconTheme, Row, SizedBox, Sliver,
        SliverReorderableList, Text, TextDirection,
    };

    let blue = Color::rgba(0, 0, 255, 255);
    let size = Size::new(800., 600.);
    let list = SliverReorderableList::new(1, |index| {
        let mut path = Path::builder();
        path.move_to(Offset::new(2., 8.));
        path.line_to(Offset::new(22., 8.));
        path.line_to(Offset::new(22., 16.));
        path.line_to(Offset::new(2., 16.));
        path.close();
        let label = Widget::from(Text::new("item 0")).with_key(1000_u64);
        let icon = Icon::new(path.build());
        let row = Row::new([label, icon.into()]).cross_axis_alignment(CrossAxisAlignment::Start);
        Widget::from(
            SizedBox::new()
                .height(100.)
                .child(ReorderableDragStartListener::new(index, row)),
        )
        .with_key(0_u64)
    });
    let slivers: Vec<Box<dyn Sliver>> = vec![Box::new(list)];
    let content = DefaultTextStyle::new(
        TextStyle::new().color(Color::WHITE),
        IconTheme::new(CustomScrollView::new(slivers)).color(blue),
    );
    let mut tree = WidgetTree::new();
    tree.mount(Directionality::new(TextDirection::Ltr, content).into())
        .unwrap();
    tree.layout(Constraints::tight(size)).unwrap();
    let check = |tree: &mut WidgetTree, y| {
        assert_eq!(row_y(tree, 0), y);
        let paint = tree.paint();
        let mut text = Vec::new();
        let mut icons = Vec::new();
        for command in paint.expanded().commands() {
            match command {
                PaintCommand::GlyphRun { color, .. } => text.push(*color),
                PaintCommand::FillPath {
                    brush: Brush::Solid(color),
                    ..
                } => icons.push(*color),
                _ => {}
            }
        }
        assert_eq!(text, [Color::WHITE]);
        icons
    };
    let before = check(&mut tree, 0.);
    let start = row_center(&tree, &Key::Value(1000));
    let move_at = std::time::Instant::now();
    dispatch(&mut tree, 1, move_at, PointerPhase::Down, start);
    let held = move_at + Duration::from_millis(100);
    let _ = tree.pump_gesture_timers(held);
    let end = start + Offset::new(0., 50.);
    dispatch(&mut tree, 1, held, PointerPhase::Move, end);
    let released = held + Duration::from_millis(100);
    let _ = tree.tick_animations(released);
    tree.layout(Constraints::tight(size)).unwrap();
    let during = check(&mut tree, 50.);
    dispatch(&mut tree, 1, released, PointerPhase::Up, end);
    settle(&mut tree, released, size);
    let after = check(&mut tree, 0.);
    assert_eq!(
        [before, during, after],
        [vec![blue], vec![blue], vec![blue]]
    );
}

#[test]
fn reorder_drag_keeps_a_safe_area_nested_shrinkwrapped_list_laid_out() {
    use incular_config::{EdgeInsets, RuntimeEnvironment};
    use incular_scroll::ScrollPhysics;
    use incular_widgets::internal::Key;
    use incular_widgets::{Column, Directionality, ListView, MediaQuery, Text, TextDirection};

    let list = ReorderableList::new(10, |index| {
        let lines = [0_u64, 1, 2].map(|line| {
            Widget::from(Text::new("Other data")).with_key(1000 + index as u64 * 3 + line)
        });
        let nested = ListView::new(lines)
            .shrink_wrap(true)
            .physics(ScrollPhysics::clamping());
        Widget::from(ReorderableDragStartListener::new(
            index,
            Column::new([nested]),
        ))
        .with_key(index as u64)
    })
    .on_reorder_item(|_, _| {});
    let size = Size::new(800., 600.);
    let scope = MediaQuery::new(
        RuntimeEnvironment {
            safe_insets: EdgeInsets::only(0., 50., 0., 0.),
            ..Default::default()
        },
        list,
    );
    let mut tree = WidgetTree::new();
    tree.mount(Directionality::new(TextDirection::Ltr, scope).into())
        .unwrap();
    tree.layout(Constraints::tight(size)).unwrap();
    let key = Key::Value(0);
    let item = tree.element_with_key(&key).unwrap();
    let bounds = tree.element_bounds(item).unwrap();
    let original = row_y(&tree, 0);
    let start = row_center(&tree, &key);
    let now = std::time::Instant::now();
    dispatch(&mut tree, 1, now, PointerPhase::Down, start);
    let held = now + Duration::from_millis(100);
    let _ = tree.pump_gesture_timers(held);
    dispatch(
        &mut tree,
        1,
        held,
        PointerPhase::Move,
        start + Offset::new(0., 50.),
    );
    settle(&mut tree, held, size);
    assert_eq!(tree.element_with_key(&key), Some(item));
    assert_eq!(tree.element_bounds(item).unwrap().size, bounds.size);
    assert_eq!(row_y(&tree, 0), original + 50.);
    assert!(row_y(&tree, 1) > row_y(&tree, 0));
    assert!(row_y(&tree, 2) > row_y(&tree, 1));
}

#[test]
fn reorder_builders_support_controller_only_and_select_the_last_callback() {
    use incular_widgets::{
        CustomScrollView, Directionality, Sliver, SliverReorderableList, TextDirection,
    };

    let size = Size::new(800., 600.);
    for boxed in [false, true] {
        // A configured callback explicitly replaces the older convention.
        for legacy_last in [None, Some(false), Some(true)] {
            let trace = Rc::new(RefCell::new(Vec::new()));
            let legacy_trace = trace.clone();
            let adjusted_trace = trace.clone();
            let legacy = move |from, to| legacy_trace.borrow_mut().push(("legacy", from, to));
            let adjusted = move |from, to| adjusted_trace.borrow_mut().push(("adjusted", from, to));
            let (widget, order) = if boxed {
                let list = ReorderableList::new(3, callback_row);
                let list = match legacy_last {
                    None => list,
                    Some(false) => list.on_reorder(legacy).on_reorder_item(adjusted),
                    Some(true) => list.on_reorder_item(adjusted).on_reorder(legacy),
                };
                let order = list.reorder_controller();
                (Widget::from(list), order)
            } else {
                let list = SliverReorderableList::new(3, callback_row);
                let list = match legacy_last {
                    None => list,
                    Some(false) => list.on_reorder(legacy).on_reorder_item(adjusted),
                    Some(true) => list.on_reorder_item(adjusted).on_reorder(legacy),
                };
                let order = list.reorder_controller();
                let slivers: Vec<Box<dyn Sliver>> = vec![Box::new(list)];
                (Widget::from(CustomScrollView::new(slivers)), order)
            };
            let mut tree = WidgetTree::new();
            tree.mount(Directionality::new(TextDirection::Ltr, widget).into())
                .unwrap();
            tree.layout(Constraints::tight(size)).unwrap();
            let now = std::time::Instant::now();
            let held = now + Duration::from_millis(100);
            let released = held + Duration::from_millis(16);
            dispatch(&mut tree, 1, now, PointerPhase::Down, Offset::new(10., 50.));
            let _ = tree.pump_gesture_timers(held);
            dispatch(
                &mut tree,
                1,
                held,
                PointerPhase::Move,
                Offset::new(10., 100.),
            );
            tree.layout(Constraints::tight(size)).unwrap();
            dispatch(
                &mut tree,
                1,
                released,
                PointerPhase::Up,
                Offset::new(10., 100.),
            );
            settle(&mut tree, released, size);
            assert_eq!(order.order(), [1, 0, 2]);
            let expected: &[_] = match legacy_last {
                None => &[],
                Some(false) => &[("adjusted", 0, 1)],
                Some(true) => &[("legacy", 0, 2)],
            };
            assert_eq!(&*trace.borrow(), expected);
        }
    }
}

#[test]
fn reorder_builders_select_one_extent_mode_instead_of_combining_them() {
    use incular_widgets::{
        CustomScrollView, Directionality, SizedBox, Sliver, SliverReorderableList, Text,
        TextDirection,
    };

    let size = Size::new(800., 600.);
    for boxed in [false, true] {
        for prototype_last in [false, true] {
            let rows = |index: usize| {
                let label =
                    Widget::from(Text::new(format!("item {index}"))).with_key(1000 + index as u64);
                Widget::from(
                    SizedBox::new()
                        .height(20. + 10. * index as f32)
                        .child(label),
                )
                .with_key(index as u64)
            };
            let prototype = || SizedBox::new().height(42.);
            let widget = if boxed {
                let list = ReorderableList::new(3, rows);
                if prototype_last {
                    Widget::from(list.item_extent(30.).prototype_item(prototype()))
                } else {
                    Widget::from(list.prototype_item(prototype()).item_extent(30.))
                }
            } else {
                let list = SliverReorderableList::new(3, rows);
                let list = if prototype_last {
                    list.item_extent(30.).prototype_item(prototype())
                } else {
                    list.prototype_item(prototype()).item_extent(30.)
                };
                let slivers: Vec<Box<dyn Sliver>> = vec![Box::new(list)];
                Widget::from(CustomScrollView::new(slivers))
            };
            let mut tree = WidgetTree::new();
            tree.mount(Directionality::new(TextDirection::Ltr, widget).into())
                .unwrap();
            tree.layout(Constraints::tight(size)).unwrap();
            let expected = if prototype_last { 42. } else { 30. };
            for index in 0..3 {
                assert_eq!(row_y(&tree, index), expected * index as f32);
                let key = incular_widgets::internal::Key::Value(1000 + index as u64);
                let item = tree.element_with_key(&key).unwrap();
                assert_eq!(tree.element_bounds(item).unwrap().size.height, expected);
            }
        }
    }
}

fn animated_reorder_tree(
    count: usize,
    reverse: bool,
) -> (WidgetTree, incular_widgets::SliverReorderController) {
    use incular_config::CrossAxisAlignment;
    use incular_widgets::{
        CustomScrollView, Directionality, Row, SizedBox, Sliver, SliverReorderableList, Text,
        TextDirection,
    };

    let list = SliverReorderableList::new(count, |index| {
        let label = Widget::from(Text::new(format!("item {index}"))).with_key(1000 + index as u64);
        let row = Row::new([label]).cross_axis_alignment(CrossAxisAlignment::Start);
        Widget::from(
            SizedBox::new()
                .height(100.)
                .child(ReorderableDragStartListener::new(index, row)),
        )
        .with_key(index as u64)
    });
    let order = list.reorder_controller();
    let slivers: Vec<Box<dyn Sliver>> = vec![Box::new(list)];
    let mut tree = WidgetTree::new();
    tree.mount(
        Directionality::new(
            TextDirection::Ltr,
            CustomScrollView::new(slivers).reverse(reverse),
        )
        .into(),
    )
    .unwrap();
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    (tree, order)
}

#[test]
fn reversed_sliver_drop_moves_toward_the_target_without_a_jump() {
    use incular_widgets::internal::Key;
    let size = Size::new(800., 600.);
    for (delta, target, next) in [(-50., 400., 500.), (50., 500., 400.)] {
        let (mut tree, order) = animated_reorder_tree(8, true);
        assert_eq!(row_y(&tree, 0), 500.);
        assert_eq!(row_y(&tree, 1), 400.);
        assert_eq!(row_y(&tree, 2), 300.);
        let start = row_center(&tree, &Key::Value(1000));
        let down = std::time::Instant::now();
        let moved = down + Duration::from_millis(100);
        dispatch(&mut tree, 1, down, PointerPhase::Down, start);
        let _ = tree.pump_gesture_timers(moved);
        let drag_position = start + Offset::new(0., delta);
        dispatch(&mut tree, 1, moved, PointerPhase::Move, drag_position);
        settle(&mut tree, moved, size);
        let released = moved + Duration::from_millis(401);
        dispatch(&mut tree, 1, released, PointerPhase::Up, drag_position);
        let _ = tree.tick_animations(released);
        tree.layout(Constraints::tight(size)).unwrap();

        let initial = 500. + delta;
        assert_eq!(row_y(&tree, 0), initial, "delta={delta}");
        assert_eq!(row_y(&tree, 1), next, "delta={delta}");
        assert_eq!(row_y(&tree, 2), 300., "delta={delta}");
        let mut previous = initial;
        for elapsed in [10, 135, 235] {
            let now = released + Duration::from_millis(elapsed);
            let _ = tree.tick_animations(now);
            tree.layout(Constraints::tight(size)).unwrap();
            let y = row_y(&tree, 0);
            assert!(
                y > target && y < previous,
                "delta={delta}, {elapsed}ms: y={y}"
            );
            previous = y;
        }
        settle(&mut tree, released + Duration::from_millis(235), size);
        assert_eq!(row_y(&tree, 0), target);
        if delta < 0. {
            assert_eq!(order.order(), [1, 0, 2, 3, 4, 5, 6, 7]);
        } else {
            assert_eq!(order.order(), [0, 1, 2, 3, 4, 5, 6, 7]);
        }
    }
}

#[test]
fn reorder_drop_near_starting_edge_matches_overshoot_and_undershoot() {
    use incular_widgets::internal::Key;

    let size = Size::new(800., 600.);
    for (reverse, back) in [(false, 110.), (false, 90.), (true, 110.), (true, 90.)] {
        let (mut tree, _order) = animated_reorder_tree(3, reverse);
        let (item, initial, neighbor) = if reverse {
            (2, 300., 400.)
        } else {
            (0, 0., 100.)
        };
        assert_eq!(row_y(&tree, item), initial);
        assert_eq!(row_y(&tree, 1), neighbor);
        let start = row_center(&tree, &Key::Value(1000 + item as u64));
        let now = std::time::Instant::now();
        dispatch(&mut tree, 1, now, PointerPhase::Down, start);
        let out = now + Duration::from_millis(100);
        let _ = tree.pump_gesture_timers(out);
        dispatch(
            &mut tree,
            1,
            out,
            PointerPhase::Move,
            start + Offset::new(0., 100.),
        );
        settle(&mut tree, out, size);

        let returned = out + Duration::from_millis(401);
        let point = start + Offset::new(0., 100. - back);
        dispatch(&mut tree, 1, returned, PointerPhase::Move, point);
        let _ = tree.tick_animations(returned);
        tree.layout(Constraints::tight(size)).unwrap();
        assert_eq!(row_y(&tree, item), initial + 100. - back);
        assert_eq!(row_y(&tree, 1), if reverse { 300. } else { 100. });

        let released = returned + Duration::from_millis(1);
        dispatch(&mut tree, 1, released, PointerPhase::Up, point);
        let _ = tree.tick_animations(released);
        tree.layout(Constraints::tight(size)).unwrap();
        let _ = tree.tick_animations(released + Duration::from_millis(200));
        tree.layout(Constraints::tight(size)).unwrap();
        let y = row_y(&tree, item);
        let matches = match (reverse, back == 110.) {
            (false, true) => y < 50.,
            (false, false) => y < 10.,
            (true, true) => y > 350.,
            (true, false) => (y - 300.).abs() <= 10.,
        };
        assert!(
            matches,
            "reverse={reverse}, final movement=-{back}, sampled y={y}"
        );
    }
}

#[test]
fn interrupting_a_reorder_gap_does_not_jump_its_neighbor() {
    use incular_widgets::internal::Key;

    let size = Size::new(800., 600.);
    let (mut tree, order) = animated_reorder_tree(3, false);
    assert_eq!(row_y(&tree, 0), 0.);
    assert_eq!(row_y(&tree, 1), 100.);
    let start = row_center(&tree, &Key::Value(1000));
    let down = std::time::Instant::now();
    dispatch(&mut tree, 1, down, PointerPhase::Down, start);
    let mut time = down + Duration::from_millis(100);
    let _ = tree.pump_gesture_timers(time);
    let mut y = 0.;
    let mut step = |tree: &mut WidgetTree, delta| {
        y += delta;
        dispatch(
            tree,
            1,
            time,
            PointerPhase::Move,
            start + Offset::new(0., y),
        );
        time += Duration::from_millis(50);
        let _ = tree.tick_animations(time);
        tree.layout(Constraints::tight(size)).unwrap();
    };
    for _ in 0..6 {
        step(&mut tree, 10.);
    }
    let before = row_center(&tree, &Key::Value(1001)).y;
    step(&mut tree, -10.);
    let after = row_center(&tree, &Key::Value(1001)).y;
    assert!(
        (before - after).abs() <= 5.,
        "the gap jumped from {before} to {after}"
    );
    for _ in 0..5 {
        step(&mut tree, -10.);
    }
    dispatch(&mut tree, 1, time, PointerPhase::Up, start);
    settle(&mut tree, time, size);
    assert_eq!(order.order(), [0, 1, 2]);
}

#[test]
fn reversed_box_can_drop_the_last_index_back_at_the_tail() {
    use incular_config::EdgeInsets;
    use incular_widgets::internal::Key;
    use incular_widgets::{ConstrainedBox, Directionality, Padding, Text, TextDirection};

    let size = Size::new(800., 600.);
    let items = Rc::new(RefCell::new(vec![1, 2, 3, 4, 5]));
    let list = ReorderableList::new(5, {
        let items = items.clone();
        move |index| {
            let value = items.borrow()[index];
            let text =
                Widget::from(Text::new(format!("Item {value}"))).with_key(1000 + index as u64);
            let tile = ConstrainedBox::new(
                Constraints::new(0., f32::INFINITY, 56., f32::INFINITY),
                Padding::new(EdgeInsets::symmetric(16., 4.), text),
            );
            Widget::from(ReorderableDragStartListener::new(index, tile))
                .with_key(Key::String(index.to_string()))
        }
    })
    .reverse(true)
    .on_reorder_item({
        let items = items.clone();
        move |from, to| {
            let mut items = items.borrow_mut();
            let item = items.remove(from);
            items.insert(to, item);
        }
    });
    let mut tree = WidgetTree::new();
    tree.mount(Directionality::new(TextDirection::Ltr, list).into())
        .unwrap();
    tree.layout(Constraints::tight(size)).unwrap();
    let start = row_center(&tree, &Key::Value(1004));
    let down = std::time::Instant::now();
    dispatch(&mut tree, 1, down, PointerPhase::Down, start);
    let held = down + PointerGestureRecognizer::LONG_PRESS_TIMEOUT;
    let _ = tree.pump_gesture_timers(held);
    let end = start + Offset::new(0., -50.);
    dispatch(&mut tree, 1, held, PointerPhase::Move, end);
    let released = held + Duration::from_millis(16);
    let _ = tree.tick_animations(released);
    tree.layout(Constraints::tight(size)).unwrap();
    assert_eq!(row_center(&tree, &Key::Value(1004)), end);
    dispatch(&mut tree, 1, released, PointerPhase::Up, end);
    settle(&mut tree, released, size);
    assert_eq!(*items.borrow(), [1, 2, 3, 4, 5]);
    assert_eq!(row_center(&tree, &Key::Value(1004)), start);
}

#[test]
fn horizontal_reorder_does_not_expose_an_offscreen_fourth_row_when_a_gap_opens() {
    use incular_widgets::internal::Key;
    use incular_widgets::{
        Builder, CustomScrollView, Directionality, SizedBox, Sliver, SliverReorderableList, Text,
        TextDirection,
    };

    let size = Size::new(800., 600.);
    let item_width = size.width / 2. - 20.;
    let list = SliverReorderableList::new(4, move |index| {
        Widget::from(ReorderableDragStartListener::new(
            index,
            Builder::new(move |_| {
                SizedBox::new()
                    .width(item_width)
                    .child(Widget::from(Text::new(index.to_string())).with_key(1000 + index as u64))
                    .into()
            }),
        ))
        .with_key(index as u64)
    })
    .on_reorder_item(|_, _| {});
    let slivers: Vec<Box<dyn Sliver>> = vec![Box::new(list)];
    let scroll = CustomScrollView::new(slivers)
        .scroll_direction(Axis::Horizontal)
        .cache_extent(0.);
    let mut tree = WidgetTree::new();
    tree.mount(Directionality::new(TextDirection::Ltr, scroll).into())
        .unwrap();
    tree.layout(Constraints::tight(size)).unwrap();
    let hit = |tree: &WidgetTree, item: usize| {
        let Some(id) = tree.element_with_key(&Key::Value(1000 + item as u64)) else {
            return false;
        };
        let (transform, _) = tree.element_geometry(id).unwrap();
        let corner = transform.transform_point(Offset::ZERO);
        tree.hit_test(corner) == tree.render_id(id)
    };
    assert!(hit(&tree, 2));
    assert!(!hit(&tree, 3));

    let start = row_center(&tree, &Key::Value(1000));
    let down = std::time::Instant::now();
    dispatch(&mut tree, 1, down, PointerPhase::Down, start);
    let held = down + PointerGestureRecognizer::LONG_PRESS_TIMEOUT;
    let _ = tree.pump_gesture_timers(held);
    let end = start + Offset::new(20., 0.);
    dispatch(&mut tree, 1, held, PointerPhase::Move, end);
    let released = held + Duration::from_millis(16);
    let _ = tree.tick_animations(released);
    tree.layout(Constraints::tight(size)).unwrap();
    assert_eq!(row_center(&tree, &Key::Value(1000)), end);
    assert!(!hit(&tree, 3));
    dispatch(&mut tree, 1, released, PointerPhase::Up, end);
    settle(&mut tree, released, size);
}

#[test]
fn reorder_edge_autoscroll_uses_velocity_and_keeps_proxy_at_the_pointer() {
    use incular_scroll::ScrollPhysics;
    use incular_widgets::internal::Key;
    use incular_widgets::{
        CustomScrollView, Directionality, Sliver, SliverReorderableList, TextDirection,
    };

    let run = |velocity: f32, never_scrollable, reverse, cache_extent: f32| {
        let size = Size::new(800., 600.);
        let controller = ScrollController::new();
        let list =
            SliverReorderableList::new(10, callback_row).auto_scroller_velocity_scalar(velocity);
        let slivers: Vec<Box<dyn Sliver>> = vec![Box::new(list)];
        let mut view = CustomScrollView::new(slivers)
            .controller(controller.clone())
            .reverse(reverse)
            .cache_extent(cache_extent);
        if never_scrollable {
            view = view.physics(ScrollPhysics::NEVER_SCROLLABLE);
        }
        let mut tree = WidgetTree::new();
        tree.mount(Directionality::new(TextDirection::Ltr, view).into())
            .unwrap();
        tree.layout(Constraints::tight(size)).unwrap();
        assert_eq!(controller.offset(), 0.);

        let key = Key::Value(0);
        let row = tree.element_with_key(&key).unwrap();
        let start = row_center(&tree, &key);
        let sign = if reverse { -1. } else { 1. };
        let edge = start + Offset::new(0., sign * 500.);
        let past_edge = edge + Offset::new(0., sign * 50.);
        let t0 = std::time::Instant::now();
        dispatch(&mut tree, 1, t0, PointerPhase::Down, start);
        dispatch(
            &mut tree,
            1,
            t0 + Duration::from_millis(1),
            PointerPhase::Move,
            edge,
        );
        let frame = |tree: &mut WidgetTree, elapsed| {
            let _ = tree.tick_animations(t0 + Duration::from_millis(elapsed));
            tree.layout(Constraints::tight(size)).unwrap();
        };
        for t in [1, 52, 103, 154, 205] {
            frame(&mut tree, t);
        }
        assert_eq!(controller.offset(), 0., "touching the edge is not enough");

        dispatch(
            &mut tree,
            1,
            t0 + Duration::from_millis(206),
            PointerPhase::Move,
            past_edge,
        );
        frame(&mut tree, 206);
        let cadence = if velocity > 0. {
            (1000. / velocity).round() as u64
        } else {
            50
        };
        let steps = 600_u64.div_ceil(cadence);
        for step in 1..=steps {
            frame(&mut tree, 206 + step * (cadence + 1));
        }
        let offset = controller.offset();
        assert_eq!(
            tree.element_with_key(&key),
            Some(row),
            "the proxy remains mounted even outside the cache"
        );
        assert_eq!(row_center(&tree, &key), past_edge);
        let up = 207 + steps * (cadence + 1);
        dispatch(
            &mut tree,
            1,
            t0 + Duration::from_millis(up),
            PointerPhase::Up,
            past_edge,
        );
        for t in [up, up + 50, up + 100, up + 300] {
            frame(&mut tree, t);
        }
        assert_eq!(controller.offset(), offset, "release stops auto-scroll");
        assert!(!controller.is_scrolling());
        offset
    };

    let fast = run(20., false, false, 250.);
    let slow = run(5., false, false, 250.);
    assert_eq!((fast, slow, fast / slow), (240., 60., 4.));
    assert_eq!(run(20., false, true, 0.), fast);
    assert_eq!(run(20., true, false, 250.), 0.);
    assert_eq!(run(0., false, false, 250.), 0.);
}

#[test]
fn reorder_proxy_decorator_lifts_and_fades_only_the_mounted_dragged_row() {
    use incular_rendering::PaintCommand;
    use incular_widgets::internal::Key;
    use incular_widgets::{
        AnimatedBuilder, CustomScrollView, Directionality, Opacity, SizedBox, Sliver,
        SliverReorderableList, Text, TextDirection,
    };

    let calls = Rc::new(RefCell::new(Vec::new()));
    let decorator_key = Key::from("reordered-fade");
    let list = SliverReorderableList::new(4, |index| {
        let label = Widget::from(Text::new(format!("item {index}"))).with_key(1000 + index as u64);
        Widget::from(
            SizedBox::new()
                .height(100.)
                .child(ReorderableDragStartListener::new(index, label)),
        )
        .with_key(index as u64)
    })
    .proxy_decorator({
        let calls = calls.clone();
        let key = decorator_key.clone();
        move |child, index, animation| {
            calls.borrow_mut().push((index, animation.clone()));
            let read = animation.clone();
            Widget::from(
                AnimatedBuilder::new(animation, move |_, child| {
                    Opacity::new(1. - read.value() * 0.5, child.expect("dragged row")).into()
                })
                .child(child),
            )
            .with_key(key.clone())
        }
    });
    let slivers: Vec<Box<dyn Sliver>> = vec![Box::new(list)];
    let mut tree = WidgetTree::new();
    tree.mount(Directionality::new(TextDirection::Ltr, CustomScrollView::new(slivers)).into())
        .unwrap();
    let size = Size::new(800., 600.);
    tree.layout(Constraints::tight(size)).unwrap();
    let label_key = Key::Value(1000);
    let original = tree.element_with_key(&label_key).unwrap();
    assert!(tree.element_with_key(&decorator_key).is_none());
    let start = row_center(&tree, &label_key);
    let down = std::time::Instant::now();
    dispatch(&mut tree, 1, down, PointerPhase::Down, start);
    let moved = down + Duration::from_millis(100);
    let _ = tree.pump_gesture_timers(moved);
    let end = start + Offset::new(0., 50.);
    dispatch(&mut tree, 1, moved, PointerPhase::Move, end);
    let frame = |tree: &mut WidgetTree, at| {
        let _ = tree.tick_animations(at);
        tree.layout(Constraints::tight(size)).unwrap();
        tree.paint()
            .expanded()
            .commands()
            .iter()
            .filter_map(|cmd| match cmd {
                PaintCommand::PushOpacity { alpha, .. } => Some(*alpha),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let initial = frame(&mut tree, moved);
    assert!(tree.element_with_key(&decorator_key).is_some());
    assert_eq!(tree.element_with_key(&label_key), Some(original));
    assert_eq!(calls.borrow().len(), 1);
    assert_eq!(calls.borrow()[0].0, 0);
    assert_eq!(calls.borrow()[0].1.value(), 0.);
    assert!(initial.iter().all(|&opacity| opacity == 1.));
    // OpacityLayer publishes Flutter's 8-bit `getAlphaFromOpacity`.
    let alpha = |opacity: f32| (opacity * 255.).round() / 255.;
    assert_eq!(
        frame(&mut tree, moved + Duration::from_millis(125)),
        [alpha(0.75)]
    );
    assert_eq!(
        frame(&mut tree, moved + Duration::from_millis(250)),
        [alpha(0.5)]
    );
    assert_eq!(tree.element_with_key(&label_key), Some(original));
    let released = moved + Duration::from_millis(300);
    dispatch(&mut tree, 1, released, PointerPhase::Up, end);
    let _ = frame(&mut tree, released);
    assert_eq!(
        frame(&mut tree, released + Duration::from_millis(125)),
        [alpha(0.75)]
    );
    let restored_opacity = frame(&mut tree, released + Duration::from_millis(250));
    assert!(restored_opacity.iter().all(|&opacity| opacity == 1.));
    let _ = frame(&mut tree, released + Duration::from_millis(251));
    assert!(tree.element_with_key(&decorator_key).is_none());
    assert_eq!(tree.element_with_key(&label_key), Some(original));
}

#[test]
fn reorder_proxy_respects_the_nearest_drag_boundary() {
    use incular_config::{Alignment, EdgeInsets};
    use incular_widgets::internal::Key;
    use incular_widgets::{
        Align, CustomScrollView, Directionality, DragBoundary, Padding, SizedBox, Sliver,
        SliverReorderableList, Text, TextDirection,
    };

    let list = SliverReorderableList::new(5, |index| {
        let label = Widget::from(Text::new(index.to_string())).with_key(1000 + index as u64);
        Widget::from(ReorderableDragStartListener::new(index, label)).with_key(index as u64)
    })
    .on_reorder_item(|_, _| {});
    let slivers: Vec<Box<dyn Sliver>> = vec![Box::new(list)];
    let area = Padding::new(
        EdgeInsets::only(0., 100., 0., 0.),
        SizedBox::new()
            .height(300.)
            .child(DragBoundary::new(CustomScrollView::new(slivers))),
    );
    let mut tree = WidgetTree::new();
    tree.mount(
        Directionality::new(TextDirection::Ltr, Align::new(Alignment::TOP_LEFT, area)).into(),
    )
    .unwrap();
    let size = Size::new(800., 600.);
    tree.layout(Constraints::tight(size)).unwrap();
    let _ = tree.paint();
    let key = Key::Value(1000);
    let label = tree.element_with_key(&key).unwrap();
    let height = tree.element_bounds(label).unwrap().size.height;
    assert_eq!(row_y(&tree, 0), 100.);
    let t0 = std::time::Instant::now();
    for (pass, delta) in [-400., 800.].into_iter().enumerate() {
        let start = row_center(&tree, &key);
        let down = t0 + Duration::from_secs(pass as u64 * 2);
        dispatch(&mut tree, 1, down, PointerPhase::Down, start);
        let held = down + PointerGestureRecognizer::LONG_PRESS_TIMEOUT;
        let _ = tree.pump_gesture_timers(held);
        let end = start + Offset::new(0., delta);
        dispatch(&mut tree, 1, held, PointerPhase::Move, end);
        settle(&mut tree, held, size);
        if delta < 0. {
            assert_eq!(row_y(&tree, 0), 100.);
        } else {
            assert!((row_y(&tree, 0) + height - 400.).abs() < 0.001);
        }
        let release = held + Duration::from_millis(401);
        dispatch(&mut tree, 1, release, PointerPhase::Up, end);
        settle(&mut tree, release, size);
        let _ = tree.paint();
    }
}

#[test]
fn varied_extent_reorders_land_at_the_exact_slot_on_both_axes() {
    use incular_widgets::internal::Key;
    use incular_widgets::{
        Builder, CustomScrollView, Directionality, SizedBox, Sliver, SliverReorderableList, Text,
        TextDirection,
    };

    let viewport = Size::new(800., 600.);
    let sizes = [20., 50., 30., 80., 100., 30.];
    for (from, to) in [(3, 1), (3, 3), (3, 5), (0, 5), (5, 0)] {
        for axis in [Axis::Vertical, Axis::Horizontal] {
            for reverse in [false, true] {
                let list = SliverReorderableList::new(sizes.len(), move |index| {
                    Widget::from(ReorderableDragStartListener::new(
                        index,
                        Builder::new(move |_| {
                            let text = Widget::from(Text::new(index.to_string()))
                                .with_key(1000 + index as u64);
                            let mut box_ = SizedBox::new();
                            box_ = if axis == Axis::Vertical {
                                box_.height(sizes[index])
                            } else {
                                box_.width(sizes[index])
                            };
                            box_.child(text).into()
                        }),
                    ))
                    .with_key(index as u64)
                })
                .on_reorder_item(|_, _| {});
                let slivers: Vec<Box<dyn Sliver>> = vec![Box::new(list)];
                let view = CustomScrollView::new(slivers)
                    .scroll_direction(axis)
                    .reverse(reverse);
                let mut tree = WidgetTree::new();
                tree.mount(Directionality::new(TextDirection::Ltr, view).into())
                    .unwrap();
                tree.layout(Constraints::tight(viewport)).unwrap();
                let key = Key::Value(1000 + from as u64);
                let visual_position = |tree: &WidgetTree| {
                    let id = tree.element_with_key(&key).unwrap();
                    tree.element_geometry(id)
                        .unwrap()
                        .0
                        .transform_point(Offset::ZERO)
                };
                let mut other = sizes.to_vec();
                let extent = other.remove(from);
                let slot: f32 = other[..to].iter().sum();
                let edge = if axis == Axis::Vertical {
                    viewport.height
                } else {
                    viewport.width
                };
                let landing = if reverse { edge - slot - extent } else { slot };
                let target = if axis == Axis::Vertical {
                    Offset::new(0., landing)
                } else {
                    Offset::new(landing, 0.)
                };
                let delta = target - visual_position(&tree);

                let start = row_center(&tree, &key);
                let t0 = std::time::Instant::now();
                dispatch(&mut tree, 1, t0, PointerPhase::Down, start);
                let frame = |tree: &mut WidgetTree, now| {
                    let _ = tree.tick_animations(now);
                    tree.layout(Constraints::tight(viewport)).unwrap();
                };
                for step in 1..=60 {
                    let now = t0 + Duration::from_micros(1_000_000 * step / 60);
                    let fraction = step as f32 / 60.;
                    let point = start + Offset::new(delta.x * fraction, delta.y * fraction);
                    dispatch(&mut tree, 1, now, PointerPhase::Move, point);
                    frame(&mut tree, now);
                }
                let released = t0 + Duration::from_secs(1);
                dispatch(&mut tree, 1, released, PointerPhase::Up, start + delta);
                frame(&mut tree, released);
                let begin = visual_position(&tree);
                frame(&mut tree, released + Duration::from_millis(125));
                let halfway = visual_position(&tree);
                let expected = Offset::new((begin.x + target.x) / 2., (begin.y + target.y) / 2.);
                assert!(
                    (halfway.x - expected.x).abs() < 0.001
                        && (halfway.y - expected.y).abs() < 0.001,
                    "midpoint {axis:?}, reverse={reverse}, {from}->{to}: {halfway:?}, expected {expected:?}"
                );
                frame(&mut tree, released + Duration::from_millis(250));
                assert_eq!(
                    visual_position(&tree),
                    target,
                    "endpoint {axis:?}, reverse={reverse}, {from}->{to}"
                );
                settle(&mut tree, released + Duration::from_millis(250), viewport);
            }
        }
    }
}

#[test]
fn moving_a_reorder_proxy_does_not_change_retained_row_layout_constraints() {
    use incular_widgets::internal::Key;
    use incular_widgets::{
        CustomScrollView, Directionality, LayoutBuilder, SizedBox, Sliver, SliverReorderableList,
        Text, TextDirection,
    };
    use std::collections::BTreeMap;

    let seen = Rc::new(RefCell::new(BTreeMap::new()));
    let list = SliverReorderableList::new(5, {
        let seen = seen.clone();
        move |index| {
            let seen = seen.clone();
            Widget::from(LayoutBuilder::new(move |_, limits| {
                seen.borrow_mut().insert(index, limits);
                let label =
                    Widget::from(Text::new(index.to_string())).with_key(1000 + index as u64);
                SizedBox::new()
                    .height(100.)
                    .child(ReorderableDragStartListener::new(index, label))
                    .into()
            }))
            .with_key(index as u64)
        }
    })
    .on_reorder_item(|_, _| {});
    let slivers: Vec<Box<dyn Sliver>> = vec![Box::new(list)];
    let view = CustomScrollView::new(slivers);
    let mut tree = WidgetTree::new();
    let size = Size::new(800., 600.);
    tree.mount(Directionality::new(TextDirection::Ltr, view).into())
        .unwrap();
    tree.layout(Constraints::tight(size)).unwrap();
    let prior = std::mem::take(&mut *seen.borrow_mut());
    assert_eq!(prior.len(), 5);
    let key = Key::Value(1000);
    let element = tree.element_with_key(&key).unwrap();
    let initial_size = tree.element_bounds(element).unwrap().size;
    let start = row_center(&tree, &key);
    let t0 = std::time::Instant::now();
    dispatch(&mut tree, 1, t0, PointerPhase::Down, start);
    let held = t0 + PointerGestureRecognizer::LONG_PRESS_TIMEOUT;
    let _ = tree.pump_gesture_timers(held);
    let moved = start + Offset::new(0., 20.);
    dispatch(&mut tree, 1, held, PointerPhase::Move, moved);
    let release = held + Duration::from_millis(1);
    let _ = tree.tick_animations(release);
    tree.layout(Constraints::tight(size)).unwrap();
    assert_eq!(tree.element_with_key(&key), Some(element));
    assert_eq!(tree.element_bounds(element).unwrap().size, initial_size);
    assert_eq!(row_center(&tree, &key), moved);
    assert!(
        seen.borrow().is_empty(),
        "moving the retained row does not rerun an unchanged LayoutBuilder"
    );
    dispatch(&mut tree, 1, release, PointerPhase::Up, moved);
    settle(&mut tree, release, size);
}

fn callback_row(index: usize) -> Widget {
    Widget::from(incular_widgets::SizedBox::new().height(100.).child(
        ReorderableDragStartListener::new(index, Widget::box_(Size::new(120., 100.), Color::BLACK)),
    ))
    .with_key(index as u64)
}

#[test]
fn sliver_reorderable_finds_retained_builder_keys_on_rebuild_not_initial_layout() {
    use incular_widgets::internal::Key;
    use incular_widgets::{
        CustomScrollView, Directionality, Sliver, SliverReorderableList, TextDirection,
    };

    let calls = Rc::new(RefCell::new(Vec::new()));
    let scene = |count| {
        let list = SliverReorderableList::new(count, |index| {
            Widget::box_(Size::new(800., 2000.), Color::BLACK)
                .with_key(Key::String(index.to_string()))
        })
        .find_child_index_callback({
            let calls = calls.clone();
            move |key| {
                calls.borrow_mut().push(key.clone());
                None
            }
        });
        let slivers: Vec<Box<dyn Sliver>> = vec![Box::new(list)];
        Widget::from(Directionality::new(
            TextDirection::Ltr,
            CustomScrollView::new(slivers),
        ))
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(7)).unwrap();
    let size = Size::new(800., 600.);
    tree.layout(Constraints::tight(size)).unwrap();
    assert!(calls.borrow().is_empty());
    let key = Key::String("0".into());
    let first = tree.element_with_key(&key).expect("first item");

    tree.update(root, scene(77)).unwrap();
    tree.layout(Constraints::tight(size)).unwrap();
    assert_eq!(*calls.borrow(), std::slice::from_ref(&key));
    assert_eq!(tree.element_with_key(&key), Some(first));
    assert_eq!(tree.element_bounds(first).unwrap().size.height, 2000.);
}

#[test]
fn sliver_reorderable_uses_builder_key_mapping_to_move_retained_elements() {
    use incular_widgets::internal::Key;
    use incular_widgets::{
        CustomScrollView, Directionality, Sliver, SliverReorderableList, TextDirection,
    };

    let scene = |items: [usize; 3], remap: bool| {
        let list = SliverReorderableList::new(items.len(), move |index| {
            let item = items[index];
            Widget::box_(Size::new(100., 40. + 20. * item as f32), Color::BLACK)
                .with_key(item as u64)
        })
        .find_child_index_callback(move |key| {
            if !remap {
                return None;
            }
            items
                .iter()
                .position(|&item| *key == Key::Value(item as u64))
        });
        let slivers: Vec<Box<dyn Sliver>> = vec![Box::new(list)];
        Widget::from(Directionality::new(
            TextDirection::Ltr,
            CustomScrollView::new(slivers),
        ))
    };
    let mut tree = WidgetTree::new();
    let size = Size::new(100., 240.);
    let root = tree.mount(scene([0, 1, 2], true)).unwrap();
    tree.layout(Constraints::tight(size)).unwrap();
    let before = [0, 1, 2].map(|item| tree.element_with_key(&Key::Value(item)).unwrap());

    tree.update(root, scene([2, 0, 1], true)).unwrap();
    tree.layout(Constraints::tight(size)).unwrap();
    for (item, y) in [(0, 80.), (1, 120.), (2, 0.)] {
        let element = tree.element_with_key(&Key::Value(item as u64)).unwrap();
        assert_eq!(element, before[item], "the row's actual element must move");
        let (transform, _) = tree.element_geometry(element).unwrap();
        assert_eq!(transform.transform_point(Offset::ZERO).y, y);
        assert_eq!(
            tree.element_bounds(element).unwrap().size.height,
            40. + 20. * item as f32
        );
    }

    tree.update(root, scene([0, 2, 1], false)).unwrap();
    tree.layout(Constraints::tight(size)).unwrap();
    for item in [0, 2] {
        assert_ne!(
            tree.element_with_key(&Key::Value(item as u64)),
            Some(before[item])
        );
    }
    assert_eq!(tree.element_with_key(&Key::Value(1)), Some(before[1]));
}

#[test]
fn box_and_sliver_reorders_report_legacy_and_adjusted_indices_in_both_directions() {
    use incular_widgets::{
        CustomScrollView, Directionality, Sliver, SliverReorderableList, TextDirection,
    };

    for boxed in [false, true] {
        for legacy in [false, true] {
            let moves = Rc::new(RefCell::new(Vec::new()));
            let trace = moves.clone();
            let note = move |from, to| trace.borrow_mut().push((from, to));
            let (widget, order) = if boxed {
                let list = ReorderableList::new(5, callback_row).item_extent(100.);
                let list = if legacy {
                    list.on_reorder(note)
                } else {
                    list.on_reorder_item(note)
                };
                let order = list.reorder_controller();
                (Widget::from(list), order)
            } else {
                let list = SliverReorderableList::new(5, callback_row).item_extent(100.);
                let list = if legacy {
                    list.on_reorder(note)
                } else {
                    list.on_reorder_item(note)
                };
                let order = list.reorder_controller();
                let slivers: Vec<Box<dyn Sliver>> = vec![Box::new(list)];
                (Widget::from(CustomScrollView::new(slivers)), order)
            };
            let size = Size::new(800., 600.);
            let mut tree = WidgetTree::new();
            tree.mount(Directionality::new(TextDirection::Ltr, widget).into())
                .unwrap();
            tree.layout(Constraints::tight(size)).unwrap();
            let initial = std::time::Instant::now();
            for (pass, from, to, expected) in [
                (0, 50., 100., [1, 0, 2, 3, 4]),
                (1, 150., 100., [0, 1, 2, 3, 4]),
            ] {
                let start = initial + Duration::from_millis(900 * pass);
                let half = start + Duration::from_millis(100);
                let up = half + Duration::from_millis(17);
                dispatch(
                    &mut tree,
                    1,
                    start,
                    PointerPhase::Down,
                    Offset::new(10., from),
                );
                let _ = tree.pump_gesture_timers(half);
                dispatch(&mut tree, 1, half, PointerPhase::Move, Offset::new(10., to));
                tree.layout(Constraints::tight(size)).unwrap();
                dispatch(&mut tree, 1, up, PointerPhase::Up, Offset::new(10., to));
                settle(&mut tree, up, size);
                assert_eq!(
                    order.order(),
                    expected,
                    "box={boxed} legacy={legacy} drag={pass}"
                );
                assert_eq!(moves.borrow().len(), pass as usize + 1);
            }
            assert_eq!(*moves.borrow(), [(0, if legacy { 2 } else { 1 }), (1, 0)]);
        }
    }
}

#[test]
fn box_and_sliver_start_at_the_live_slot_and_end_at_the_insertion_boundary() {
    use incular_widgets::{
        CustomScrollView, Directionality, Sliver, SliverReorderableList, TextDirection,
    };

    for boxed in [false, true] {
        let starts = Rc::new(RefCell::new(Vec::new()));
        let ends = Rc::new(RefCell::new(Vec::new()));
        let start_trace = starts.clone();
        let end_trace = ends.clone();
        let start = move |index| start_trace.borrow_mut().push(index);
        let end = move |index| end_trace.borrow_mut().push(index);
        let (widget, order) = if boxed {
            let list = ReorderableList::new(8, callback_row)
                .item_extent(100.)
                .on_reorder_start(start)
                .on_reorder_end(end)
                .on_reorder_item(|_, _| {});
            let order = list.reorder_controller();
            (Widget::from(list), order)
        } else {
            let list = SliverReorderableList::new(8, callback_row)
                .item_extent(100.)
                .on_reorder_start(start)
                .on_reorder_end(end)
                .on_reorder_item(|_, _| {});
            let order = list.reorder_controller();
            let slivers: Vec<Box<dyn Sliver>> = vec![Box::new(list)];
            (Widget::from(CustomScrollView::new(slivers)), order)
        };
        let size = Size::new(800., 600.);
        let mut tree = WidgetTree::new();
        tree.mount(Directionality::new(TextDirection::Ltr, widget).into())
            .unwrap();
        tree.layout(Constraints::tight(size)).unwrap();
        let now = std::time::Instant::now();
        for (pass, from, to, start_index, end_index) in [(0, 50., 370., 0, 3), (1, 250., 70., 2, 0)]
        {
            let early = now + Duration::from_millis(900 * pass);
            let start = early + Duration::from_millis(100);
            let motion = start + Duration::from_millis(16);
            let up = motion + Duration::from_millis(17);
            dispatch(
                &mut tree,
                1,
                early,
                PointerPhase::Down,
                Offset::new(10., from),
            );
            let _ = tree.pump_gesture_timers(start);
            dispatch(
                &mut tree,
                1,
                start,
                PointerPhase::Move,
                Offset::new(10., from + 20.),
            );
            assert_eq!(
                starts.borrow().last(),
                Some(&start_index),
                "box={boxed} drag={pass}"
            );
            assert_eq!(ends.borrow().len(), pass as usize);
            dispatch(
                &mut tree,
                1,
                motion,
                PointerPhase::Move,
                Offset::new(10., to),
            );
            tree.layout(Constraints::tight(size)).unwrap();
            dispatch(&mut tree, 1, up, PointerPhase::Up, Offset::new(10., to));
            settle(&mut tree, up, size);
            assert_eq!(ends.borrow().last(), Some(&end_index), "box={boxed}");
            if pass == 0 {
                assert_eq!(order.position_of(0), Some(2));
            }
        }
        assert_eq!(order.position_of(0), Some(0));
    }
}
