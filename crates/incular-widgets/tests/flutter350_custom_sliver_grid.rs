//! Custom grid placement, pointer geometry, and a keyed shrinking cache.
use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

use incular_config::{Constraints, TextDirection};
use incular_core::{Offset, PointerDeviceKind, PointerPhase, Rect, Size};
use incular_gestures::PointerEvent;
use incular_widgets::{
    Center, CustomScrollView, Directionality, GestureDetector, HitTestBehavior, SizedBox, Sliver,
    SliverChildBuilderDelegate, SliverChildListDelegate, SliverGrid, SliverGridGeometry,
    SliverGridLayout, Text, Widget,
    internal::{Key, WidgetTree},
};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};

fn snap(tree: &mut WidgetTree, time: Instant) {
    tree.layout(Constraints::tight(VIEW)).unwrap();
    tree.update_compositor(time).unwrap();
}

fn grid_with(grid: SliverGrid) -> Widget {
    Directionality::new(
        TextDirection::Ltr,
        CustomScrollView::new([Box::new(grid) as Box<dyn Sliver>]),
    )
    .into()
}

struct Arbitrary;
impl SliverGridLayout for Arbitrary {
    fn min_child_index_for_scroll_offset(&self, _: f32) -> usize {
        0
    }
    fn max_child_index_for_scroll_offset(&self, _: f32) -> usize {
        2
    }
    fn geometry_for_child_index(&self, index: usize) -> SliverGridGeometry {
        SliverGridGeometry {
            scroll_offset: index as f32 * 100. + 300.,
            cross_axis_offset: 200.,
            main_axis_extent: 100.,
            cross_axis_extent: 100.,
        }
    }
    fn compute_max_scroll_offset(&self, _: usize) -> f32 {
        1000.
    }
}

fn tap(tree: &mut WidgetTree, at: Offset, time: Instant, pointer: u64) {
    for (phase, when) in [
        (PointerPhase::Down, time),
        (PointerPhase::Up, time + Duration::from_millis(5)),
    ] {
        tree.dispatch_pointer_gesture_in_window(
            0,
            1,
            PointerDeviceKind::Touch,
            PointerEvent {
                pointer,
                phase,
                position: at,
                time: when,
            },
        );
    }
}

#[test]
fn arbitrary_grid_builders_and_static_lists_route_taps_to_exact_tile_geometry() {
    for is_static in [false, true] {
        let log = Rc::new(RefCell::new(Vec::new()));
        let row = {
            let log = log.clone();
            move |index| {
                let log = log.clone();
                let label = if is_static {
                    ["First", "Second"][index]
                } else {
                    ["Index 0", "Index 1"][index]
                };
                Widget::from(
                    GestureDetector::new(Text::new(label))
                        .behavior(HitTestBehavior::Opaque)
                        .on_tap(move || log.borrow_mut().push(index)),
                )
                .with_key(Key::Value(index as u64))
            }
        };
        let grid = if is_static {
            SliverGrid::custom_layout(SliverChildListDelegate::new((0..2).map(row)), |_| Arbitrary)
        } else {
            SliverGrid::custom_layout(
                SliverChildBuilderDelegate::new(move |index| Some(row(index))).child_count(2),
                |_| Arbitrary,
            )
        };
        let mut tree = WidgetTree::new();
        tree.mount(grid_with(grid)).unwrap();
        let start = Instant::now();
        snap(&mut tree, start);
        for index in 0..2 {
            let element = tree.element_with_key(&Key::Value(index)).unwrap();
            let rect = tree.element_bounds(element).unwrap();
            assert_eq!(
                rect,
                Rect::from_origin_size(
                    Offset::new(200., 300. + index as f32 * 100.),
                    Size::new(100., 100.),
                )
            );
            tap(
                &mut tree,
                rect.origin + Offset::new(50., 50.),
                start + Duration::from_millis(index * 10),
                index + 1,
            );
        }
        assert_eq!(log.borrow().as_slice(), &[0, 1]);
        for (i, at) in [
            Offset::new(0., 600.),
            Offset::new(800., 0.),
            Offset::new(100., 100.),
            Offset::new(700., 500.),
        ]
        .into_iter()
        .enumerate()
        {
            tap(
                &mut tree,
                at,
                start + Duration::from_millis(20 + i as u64 * 10),
                i as u64 + 3,
            );
        }
        assert_eq!(log.borrow().as_slice(), &[0, 1]);
    }
}

struct Narrowed(bool);
impl SliverGridLayout for Narrowed {
    fn min_child_index_for_scroll_offset(&self, _: f32) -> usize {
        usize::from(self.0)
    }
    fn max_child_index_for_scroll_offset(&self, _: f32) -> usize {
        if self.0 { 1 } else { 5 }
    }
    fn geometry_for_child_index(&self, index: usize) -> SliverGridGeometry {
        SliverGridGeometry {
            scroll_offset: 0.,
            cross_axis_offset: 20. + 20. * index as f32,
            main_axis_extent: 20.,
            cross_axis_extent: 20.,
        }
    }
    fn compute_max_scroll_offset(&self, _: usize) -> f32 {
        200.
    }
}

#[test]
fn a_grid_replacement_narrows_cache_to_the_keyed_item_now_at_the_second_index() {
    let lookup = Rc::new(RefCell::new(Vec::new()));
    let scene = |replace| {
        let items: &[u64] = if replace {
            &[0, 2, 9, 10, 11, 12, 5]
        } else {
            &[0, 1, 2, 3, 4, 5]
        };
        let lookup = lookup.clone();
        let grid = SliverGrid::custom_layout(
            SliverChildBuilderDelegate::new(move |index| {
                let value = items[index];
                Some(
                    Widget::from(Center::new(Text::new(format!("item {value}"))))
                        .with_key(Key::Value(value)),
                )
            })
            .child_count(items.len()),
            move |_| Narrowed(replace),
        )
        .find_child_index_callback(move |key| {
            let Key::Value(value) = key else {
                return None;
            };
            lookup.borrow_mut().push(*value);
            items.iter().position(|item| item == value)
        });
        Center::new(SizedBox::square(200.).child(grid_with(grid))).into()
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(false)).unwrap();
    let at = Instant::now();
    snap(&mut tree, at);
    for value in 0..=5 {
        assert!(tree.element_with_key(&Key::Value(value)).is_some());
    }
    let two = tree.element_with_key(&Key::Value(2)).unwrap();
    assert_eq!(
        tree.element_bounds(two).unwrap().origin,
        Offset::new(360., 200.)
    );
    let replacement = scene(true);
    tree.update(root, replacement).unwrap();
    snap(&mut tree, at + Duration::from_millis(16));
    for value in [0, 1, 3, 4, 5, 9, 10, 11, 12] {
        assert!(
            tree.element_with_key(&Key::Value(value)).is_none(),
            "unexpected tile {value}"
        );
    }
    assert_eq!(tree.element_with_key(&Key::Value(2)), Some(two));
    assert_eq!(
        tree.element_bounds(two).unwrap().origin,
        Offset::new(340., 200.)
    );
    assert!(lookup.borrow().contains(&2));
}
