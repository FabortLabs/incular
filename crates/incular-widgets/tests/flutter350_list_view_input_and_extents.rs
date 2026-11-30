//! Input routing while a real lazy ListView is moving, and exact item-extent builds.
use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

use incular_config::{Axis, Constraints, RuntimeEnvironment, TextDirection};
use incular_core::{Offset, PointerDeviceKind, PointerPhase, Size};
use incular_gestures::PointerEvent;
use incular_scroll::{ScrollController, ScrollPhysics, SliverLayoutDimensions};
use incular_widgets::{
    Directionality, GestureDetector, ListView, SizedBox, Text, Widget,
    internal::{Key, WidgetTree},
};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};

fn row_key(index: usize) -> Key {
    Key::Value(82_100 + index as u64)
}

struct ListRig {
    tree: WidgetTree,
    controller: ScrollController,
    tapped: Rc<RefCell<Vec<usize>>>,
    base: Instant,
    clock: u64,
    pointer: u64,
    axis: Axis,
}

impl ListRig {
    fn new(axis: Axis) -> Self {
        let controller = ScrollController::new();
        let tapped = Rc::new(RefCell::new(Vec::new()));
        let mut list = ListView::builder(15, {
            let tapped = tapped.clone();
            move |index| {
                let tapped = tapped.clone();
                let text =
                    Widget::from(Text::new(format!("Item {index}"))).with_key(row_key(index));
                GestureDetector::new(SizedBox::square(100.).child(text))
                    .on_tap(move || tapped.borrow_mut().push(index))
            }
        })
        .scroll_direction(axis)
        .controller(controller.clone())
        .physics(ScrollPhysics::BOUNCING);
        if axis == Axis::Horizontal {
            list = list.item_extent(100.);
        }
        let mut tree = WidgetTree::new();
        tree.set_environment(RuntimeEnvironment {
            viewport: VIEW,
            scale_factor: 3.,
            ..Default::default()
        });
        tree.mount(Directionality::new(TextDirection::Ltr, list).into())
            .unwrap();
        let mut rig = Self {
            tree,
            controller,
            tapped,
            base: Instant::now(),
            clock: 0,
            pointer: 0,
            axis,
        };
        rig.pump(0);
        rig
    }

    fn pump(&mut self, elapsed_micros: u64) -> bool {
        self.clock += elapsed_micros;
        let at = self.base + Duration::from_micros(self.clock);
        let active = self.tree.pump_scroll_flings(at, false);
        self.tree.layout(Constraints::tight(VIEW)).unwrap();
        self.tree.update_compositor(at).unwrap();
        active
    }

    fn pointer(&mut self, phase: PointerPhase, point: Offset, stamp: u64) {
        if phase == PointerPhase::Down {
            self.pointer += 1;
        }
        self.tree.dispatch_pointer_gesture_in_window(
            0,
            1,
            PointerDeviceKind::Touch,
            PointerEvent {
                pointer: self.pointer,
                phase,
                position: point,
                time: self.base + Duration::from_micros(stamp),
            },
        );
    }

    fn fling(&mut self, distance: f32, speed: f32, frames: usize) {
        let center = Offset::new(400., 300.);
        let axis = self.axis;
        let delta = |v| match axis {
            Axis::Horizontal => Offset::new(v, 0.),
            Axis::Vertical => Offset::new(0., v),
        };
        let base = self.clock;
        let step = f64::from(distance.abs()) * 1e6 / (50. * f64::from(speed));
        self.pointer(PointerPhase::Down, center, base);
        let mut pumped = 0;
        for i in 0..=50 {
            let duration = (f64::from(i) * step).round() as u64;
            self.pointer(
                PointerPhase::Move,
                center + delta(distance * i as f32 / 50.),
                base + duration,
            );
            let next = (f64::from(i + 1) * step) as u64;
            if next - pumped > 16_000 {
                self.pump(next - pumped);
                pumped = next;
            }
        }
        let released = (51. * step).round() as u64;
        self.pointer(PointerPhase::Up, center + delta(distance), base + released);
        self.pump(released - pumped);
        for _ in 0..frames {
            self.pump(16_000);
        }
    }

    fn tap(&mut self, index: usize, expected: bool) {
        let label = self.tree.element_with_key(&row_key(index)).unwrap();
        let rect = self.tree.element_bounds(label).unwrap();
        let at = rect.origin + Offset::new(rect.size.width / 2., rect.size.height / 2.);
        assert!(
            (0. ..VIEW.width).contains(&at.x) && (0. ..VIEW.height).contains(&at.y),
            "row {index} tap falls outside the viewport: {at:?}"
        );
        self.pointer(PointerPhase::Down, at, self.clock);
        self.pointer(PointerPhase::Up, at, self.clock + 1);
        let log = std::mem::take(&mut *self.tapped.borrow_mut());
        assert_eq!(
            log,
            if expected { vec![index] } else { vec![] },
            "row {index} while at {}",
            self.controller.offset()
        );
    }

    fn settle(&mut self) {
        for _ in 0..=350 {
            if !self.pump(16_000) {
                return;
            }
        }
        panic!("ListView did not settle");
    }

    fn jump(&mut self, offset: f32) {
        assert!(self.controller.jump_to(offset));
        self.pump(0);
        assert_eq!(self.controller.offset(), offset);
    }
}

#[test]
fn taps_reach_vertical_list_rows_while_rebounding_at_the_leading_edge() {
    let mut rig = ListRig::new(Axis::Vertical);
    rig.tap(0, true);
    rig.fling(80., 1000., 5);
    assert!(rig.controller.offset() < 0.);
    rig.tap(1, true);
    rig.settle();
    assert_eq!(rig.controller.offset(), 0.);
    rig.tap(2, true);

    rig.jump(101.);
    rig.tap(3, true);
    rig.settle();
    rig.fling(500., 5000., 5);
    assert!(rig.controller.offset() < 0.);
    rig.tap(2, true);
    rig.pump(16_000);
    rig.tap(2, true);
    rig.settle();
    rig.tap(2, true);
}

#[test]
fn a_mid_list_fling_absorbs_only_the_touch_that_stops_it() {
    let mut rig = ListRig::new(Axis::Vertical);
    rig.jump(101.);
    rig.tap(3, true);
    rig.fling(100., 1000., 1);
    let held = rig.controller.offset();
    assert!((0. ..101.).contains(&held), "not a mid-list offset: {held}");
    rig.tap(2, false);
    rig.pump(16_000);
    assert_eq!(rig.controller.offset(), held);
    rig.settle();
    assert_eq!(rig.controller.offset(), held);
    rig.tap(2, true);
}

#[test]
fn taps_reach_horizontal_list_rows_while_past_the_trailing_edge() {
    let mut rig = ListRig::new(Axis::Horizontal);
    rig.tap(3, true);
    rig.fling(-500., 10000., 5);
    let max = rig.controller.max_offset();
    assert_eq!(max, 700.);
    assert!(rig.controller.offset() > max);
    rig.tap(14, true);
    rig.settle();
    assert_eq!(rig.controller.offset(), max);
    rig.tap(14, true);
}

#[test]
fn extent_callback_reports_the_live_scroll_geometry_and_builds_only_new_rows() {
    let controller = ScrollController::new();
    let dimensions = Rc::new(RefCell::new(Vec::new()));
    let built = Rc::new(RefCell::new(Vec::new()));
    let list = ListView::builder(200, {
        let built = built.clone();
        move |index| {
            built.borrow_mut().push(index);
            Widget::from(Text::new(format!("Item {index}"))).with_key(row_key(index))
        }
    })
    .item_extent_builder_with_dimensions({
        let dimensions = dimensions.clone();
        move |_, state| {
            dimensions.borrow_mut().push(state);
            Some(100.)
        }
    })
    .controller(controller.clone());
    let mut tree = WidgetTree::new();
    tree.mount(Directionality::new(TextDirection::Ltr, list).into())
        .unwrap();
    let time = Instant::now();
    for (step, (offset, new_rows)) in [
        (0., 0..=8),
        (10000., 97..=108),
        (5000., 47..=58),
        (4700., 44..=46),
        (5300., 56..=61),
    ]
    .into_iter()
    .enumerate()
    {
        if step != 0 {
            assert!(controller.jump_to(offset));
            assert!(built.borrow().is_empty());
        }
        tree.layout(Constraints::tight(VIEW)).unwrap();
        tree.update_compositor(time + Duration::from_millis(step as u64 * 16))
            .unwrap();
        let observed = dimensions
            .borrow()
            .last()
            .copied()
            .expect("live dimensions");
        assert_eq!(
            observed,
            SliverLayoutDimensions {
                scroll_offset: offset,
                preceding_scroll_extent: 0.,
                viewport_main_axis_extent: 600.,
                cross_axis_extent: 800.,
            }
        );
        let first = (offset / 100.) as usize;
        let visible = (0..200)
            .filter(|index| {
                tree.element_with_key(&row_key(*index))
                    .and_then(|node| tree.element_bounds(node))
                    .is_some_and(|r| r.origin.y < VIEW.height && r.origin.y + r.size.height > 0.)
            })
            .collect::<Vec<_>>();
        assert_eq!(visible, (first..first + 6).collect::<Vec<_>>());
        let mut observed = std::mem::take(&mut *built.borrow_mut());
        observed.sort_unstable();
        assert_eq!(observed, new_rows.collect::<Vec<_>>(), "at {offset}");
    }
}

#[cfg(debug_assertions)]
#[test]
fn incompatible_fixed_prototype_and_computed_extents_are_rejected() {
    let extent = |_, _| Some(100.);
    let list = || ListView::builder(10, |_| SizedBox::shrink());
    for conflicting in [
        std::panic::catch_unwind(|| {
            let _ = list()
                .item_extent_builder_with_dimensions(extent)
                .item_extent(100.);
        }),
        std::panic::catch_unwind(|| {
            let _ = list()
                .item_extent_builder_with_dimensions(extent)
                .prototype_item(SizedBox::shrink());
        }),
        std::panic::catch_unwind(|| {
            let _ = list().item_extent(100.).prototype_item(SizedBox::shrink());
        }),
    ] {
        assert!(conflicting.is_err());
    }
}
