//! Flutter 3.50 ListView default control, cache and underflow fixtures.
use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

use incular_config::{Constraints, EdgeInsets};
use incular_core::{Color, Offset, PointerDeviceKind, PointerPhase, Size};
use incular_gestures::PointerEvent;
use incular_scroll::ScrollController;
use incular_widgets::{
    Builder, Center, Directionality, ListView, SizedBox, Text, TextDirection, Widget,
    internal::{Key, WidgetTree},
};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};

fn direction(child: impl Into<Widget>) -> Widget {
    Directionality::new(TextDirection::Ltr, child).into()
}

fn frame(tree: &mut WidgetTree, at: Instant) {
    tree.pump_scroll_flings(at, false);
    tree.layout(Constraints::tight(VIEW)).unwrap();
    tree.update_compositor(at).unwrap();
}

fn row_key(index: usize) -> Key {
    Key::Value(70200 + index as u64)
}

fn rows(count: usize) -> impl Iterator<Item = Widget> {
    (0..count).map(|index| Widget::from(Text::new(index.to_string())).with_key(row_key(index)))
}

fn visible(tree: &WidgetTree, count: usize) -> Vec<usize> {
    (0..count)
        .filter(|index| {
            tree.element_with_key(&row_key(*index))
                .and_then(|element| tree.element_bounds(element))
                .is_some_and(|rect| {
                    rect.origin.y < VIEW.height && rect.origin.y + rect.size.height > 0.
                })
        })
        .collect()
}

fn drag(tree: &mut WidgetTree, at: Instant, delta: f32) {
    for (phase, y, millis) in [
        (PointerPhase::Down, 300., 0),
        (PointerPhase::Move, 300. + delta / 2., 50),
        (PointerPhase::Move, 300. + delta, 100),
        (PointerPhase::Up, 300. + delta, 380),
    ] {
        tree.dispatch_pointer_gesture_in_window(
            0,
            1,
            PointerDeviceKind::Touch,
            PointerEvent {
                pointer: 1,
                phase,
                position: Offset::new(400., y),
                time: at + Duration::from_millis(millis),
            },
        );
    }
}

#[test]
fn empty_list_with_a_fixed_extent_in_center_is_still_a_real_viewport() {
    let controller = ScrollController::new();
    let list = ListView::new(rows(0))
        .item_extent(100.)
        .controller(controller.clone());
    let mut tree = WidgetTree::new();
    tree.mount(direction(Center::new(list))).unwrap();
    frame(&mut tree, Instant::now());
    assert!(controller.has_clients());
    assert_eq!(controller.metrics().viewport_dimension, 600.);
    assert_eq!(controller.max_offset(), 0.);
    assert!(tree.element_with_key(&row_key(0)).is_none());
}

#[test]
fn item_extent_propagates_to_the_child_and_visible_rows_follow_touch() {
    let controller = ScrollController::new();
    let list = ListView::new(
        (0..20)
            .map(|index| Widget::box_(Size::new(20., 1.), Color::WHITE).with_key(row_key(index))),
    )
    .item_extent(200.)
    .controller(controller.clone());
    let mut tree = WidgetTree::new();
    tree.mount(direction(list)).unwrap();
    let at = Instant::now();
    frame(&mut tree, at);
    let first = tree.element_with_key(&row_key(0)).unwrap();
    assert_eq!(tree.element_bounds(first).unwrap().size.height, 200.);
    assert_eq!(visible(&tree, 20), [0, 1, 2]);

    drag(&mut tree, at, -250.);
    frame(&mut tree, at + Duration::from_millis(400));
    assert_eq!(visible(&tree, 20), [1, 2, 3, 4]);

    let later = at + Duration::from_millis(500);
    drag(&mut tree, later, 200.);
    frame(&mut tree, later + Duration::from_millis(400));
    assert_eq!(visible(&tree, 20), [0, 1, 2, 3]);
}

#[test]
fn distant_fixed_extent_jumps_build_only_the_new_cache_window_on_layout() {
    let controller = ScrollController::new();
    let log = Rc::new(RefCell::new(Vec::new()));
    let list = ListView::new((0..20).map(|index| {
        let log = log.clone();
        Builder::new(move |_| {
            log.borrow_mut().push(index);
            Text::new(index.to_string()).into()
        })
    }))
    .item_extent(200.)
    .controller(controller.clone());
    let mut tree = WidgetTree::new();
    tree.mount(direction(list)).unwrap();
    let at = Instant::now();
    frame(&mut tree, at);
    assert_eq!(std::mem::take(&mut *log.borrow_mut()), [0, 1, 2, 3, 4]);

    controller.jump_to(2025.);
    assert!(log.borrow().is_empty());
    frame(&mut tree, at + Duration::from_millis(16));
    assert_eq!(
        std::mem::take(&mut *log.borrow_mut()),
        [8, 9, 10, 11, 12, 13, 14]
    );

    controller.jump_to(975.);
    assert!(log.borrow().is_empty());
    frame(&mut tree, at + Duration::from_millis(32));
    // Native reconciliation creates the same five elements in logical
    // order; Flutter creates them in reverse when walking cache backwards.
    assert_eq!(std::mem::take(&mut *log.borrow_mut()), [3, 4, 5, 6, 7]);
}

#[test]
fn expanding_an_underfull_fixed_extent_list_materializes_new_rows() {
    let controller = ScrollController::new();
    let scene = |count| {
        direction(
            ListView::new(rows(count))
                .item_extent(100.)
                .controller(controller.clone()),
        )
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(0)).unwrap();
    let at = Instant::now();
    for (step, count) in [0usize, 2, 5].into_iter().enumerate() {
        if step > 0 {
            tree.update(root, scene(count)).unwrap();
        }
        frame(&mut tree, at + Duration::from_millis(step as u64 * 16));
        assert_eq!(visible(&tree, 6), (0..count).collect::<Vec<_>>());
        assert_eq!(controller.max_offset(), 0.);
    }
}

#[test]
fn the_cache_materializes_padded_content_even_at_zero_viewport_extent() {
    let child = Widget::from(Text::new("padded")).with_key(row_key(0));
    let list = ListView::new([child]).padding(EdgeInsets::all(8.));
    let mut tree = WidgetTree::new();
    tree.mount(direction(Center::new(
        SizedBox::new().width(0.).height(0.).child(list),
    )))
    .unwrap();
    frame(&mut tree, Instant::now());
    let padded = tree
        .element_with_key(&row_key(0))
        .expect("row is mounted within the cache");
    let bounds = tree.element_bounds(padded).unwrap();
    assert_eq!(bounds.origin, Offset::new(408., 308.));
}

#[test]
fn cache_size_does_not_force_or_suppress_a_viewport_paint_clip() {
    use incular_core::Rect;
    use incular_rendering::PaintCommand;

    for fixed in [false, true] {
        for overflow in [false, true] {
            let heights: &[f32] = match (fixed, overflow) {
                (_, false) => &[100.],
                (false, true) => &[90., 110., 80.],
                (true, true) => &[100., 100., 100.],
            };
            let list = ListView::new(heights.iter().enumerate().map(|(index, height)| {
                Widget::from(
                    SizedBox::new()
                        .height(*height)
                        .child(Widget::box_(Size::new(10., 10.), Color::WHITE)),
                )
                .with_key(row_key(index))
            }))
            .cache_extent(500.);
            let list = if fixed { list.item_extent(100.) } else { list };

            let mut tree = WidgetTree::new();
            tree.mount(direction(Center::new(
                SizedBox::new().height(200.).child(list),
            )))
            .unwrap();
            frame(&mut tree, Instant::now());
            let last = tree.element_with_key(&row_key(heights.len() - 1));
            assert!(last.is_some(), "all children are cached");
            let clips = tree
                .paint()
                .commands()
                .iter()
                .filter_map(|command| match command {
                    PaintCommand::PushClip { rect } => Some(*rect),
                    _ => None,
                })
                .collect::<Vec<_>>();
            let expected = Rect::from_origin_size(Offset::new(0., 200.), Size::new(800., 200.));
            if overflow {
                assert_eq!(clips, [expected], "fixed={fixed}");
            } else {
                assert!(clips.is_empty(), "fixed={fixed}: {clips:?}");
            }
        }
    }
}

#[test]
fn retained_list_position_publishes_the_new_dimension_for_each_axis() {
    use incular_config::Axis;

    let controller = ScrollController::new();
    let scene = |axis| {
        let content = ListView::new([SizedBox::square(50.)])
            .controller(controller.clone())
            .item_extent(50.)
            .scroll_direction(axis);
        direction(Center::new(
            SizedBox::new().width(100.).height(200.).child(content),
        ))
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(Axis::Horizontal)).unwrap();
    let at = Instant::now();
    for (step, (axis, extent)) in [
        (Axis::Horizontal, 100.),
        (Axis::Vertical, 200.),
        (Axis::Horizontal, 100.),
    ]
    .into_iter()
    .enumerate()
    {
        if step > 0 {
            tree.update(root, scene(axis)).unwrap();
        }
        frame(&mut tree, at + Duration::from_millis(step as u64 * 16));
        assert_eq!(controller.metrics().viewport_dimension, extent);
        assert_eq!(controller.metrics().axis, axis);
    }
}
