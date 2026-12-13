//! Pinned Dismissible swipe cases exercised through a mounted, scrollable list.

use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

use incular_config::{Axis, Constraints, EdgeInsets, TextDirection};
use incular_core::{DragStartBehavior, Offset, PointerPhase, Size};
use incular_gestures::PointerEvent;
use incular_widgets::{
    Directionality, DismissDirection, DismissUpdateDetails, Dismissible, ListView, Padding,
    ScrollController, SizedBox, Text, UiFuture, Widget,
    internal::{ElementId, Key, WidgetTree},
};

const ITEMS: u32 = 9;
const VIEWPORT: Size = Size {
    width: 800.,
    height: 600.,
};
type Dismissals = Rc<RefCell<Vec<(u32, DismissDirection)>>>;
type Updates = Rc<RefCell<Vec<(u32, DismissUpdateDetails)>>>;

struct Confirmation {
    answer: Option<bool>,
    calls: Dismissals,
}

fn scale(delta: Offset, k: f32) -> Offset {
    Offset::new(delta.x * k, delta.y * k)
}

fn key(item: u32) -> Key {
    Key::from(u64::from(item))
}

fn label(item: u32) -> Key {
    Key::from(1_000_u64 + u64::from(item))
}

struct Scene {
    axis: Axis,
    direction: DismissDirection,
    threshold: Option<f32>,
    text_direction: TextDirection,
    controller: ScrollController,
    dismissals: Dismissals,
    updates: Updates,
    confirmation: Option<Confirmation>,
}

impl Scene {
    fn view(&self) -> Widget {
        let dismissed = self.dismissals.borrow();
        let children = (0..ITEMS)
            .filter(|item| !dismissed.iter().any(|(id, _)| id == item))
            .map(|item| {
                let log = self.dismissals.clone();
                let mut descriptor = Dismissible::new(
                    self.direction,
                    SizedBox::new()
                        .width(100.)
                        .height(100.)
                        .child(Widget::from(Text::new(item.to_string())).with_key(label(item))),
                    move |direction| {
                        let mut log = log.borrow_mut();
                        assert!(
                            !log.iter().any(|(id, _)| *id == item),
                            "dismissed {item} twice"
                        );
                        log.push((item, direction));
                    },
                )
                .drag_start_behavior(DragStartBehavior::Down)
                .on_update({
                    let updates = self.updates.clone();
                    move |details| updates.borrow_mut().push((item, details))
                });
                if let Some(confirmation) = &self.confirmation {
                    let calls = confirmation.calls.clone();
                    let answer = confirmation.answer;
                    descriptor = descriptor.confirm_dismiss_async(move |direction| {
                        calls.borrow_mut().push((item, direction));
                        UiFuture::value(answer)
                    });
                }
                if let Some(threshold) = self.threshold {
                    descriptor =
                        descriptor.dismiss_threshold(DismissDirection::StartToEnd, threshold);
                }
                Widget::from(descriptor).with_key(key(item))
            })
            .collect::<Vec<_>>();
        let list = ListView::new(children)
            .scroll_direction(self.axis)
            .drag_start_behavior(DragStartBehavior::Down)
            .item_extent(100.)
            .controller(self.controller.clone());
        Directionality::new(
            self.text_direction,
            Padding::new(EdgeInsets::all(10.), list),
        )
        .into()
    }
}

struct Fixture {
    scene: Scene,
    tree: WidgetTree,
    root: ElementId,
    time: Instant,
    ms: u64,
}

impl Fixture {
    fn new(axis: Axis, direction: DismissDirection, threshold: Option<f32>) -> Self {
        Self::with_text_direction(axis, direction, threshold, TextDirection::Ltr)
    }

    fn with_text_direction(
        axis: Axis,
        direction: DismissDirection,
        threshold: Option<f32>,
        text_direction: TextDirection,
    ) -> Self {
        let scene = Scene {
            axis,
            direction,
            threshold,
            text_direction,
            controller: ScrollController::new(),
            dismissals: Rc::new(RefCell::new(Vec::new())),
            updates: Rc::new(RefCell::new(Vec::new())),
            confirmation: None,
        };
        let mut tree = WidgetTree::new();
        let root = tree.mount(scene.view()).unwrap();
        tree.layout(Constraints::tight(VIEWPORT)).unwrap();
        assert!(
            scene.controller.max_offset() > 0.,
            "the parent must be scrollable"
        );
        Self {
            scene,
            tree,
            root,
            time: Instant::now(),
            ms: 0,
        }
    }

    fn center(&self, item: u32) -> Offset {
        let element = self.tree.element_with_key(&key(item)).expect("row exists");
        let bounds = self.tree.element_bounds(element).expect("row is laid out");
        bounds.origin + Offset::new(bounds.size.width / 2., bounds.size.height / 2.)
    }

    fn event(&mut self, phase: PointerPhase, location: Offset, after_ms: u64) {
        self.ms += after_ms;
        self.tree.dispatch_gesture(PointerEvent {
            pointer: 1,
            position: location,
            phase,
            time: self.time + Duration::from_millis(self.ms),
        });
    }

    fn drag(&mut self, item: u32, delta: Offset) {
        self.drag_input(item, delta);
        self.settle();
    }

    fn drag_input(&mut self, item: u32, delta: Offset) {
        let start = self.center(item) - scale(delta, 0.5);
        self.event(PointerPhase::Down, start, 20);
        self.event(PointerPhase::Move, start + scale(delta, 0.5), 200);
        self.event(PointerPhase::Move, start + delta, 250);
        self.event(PointerPhase::Up, start + delta, 200);
    }

    fn fling(&mut self, item: u32, delta: Offset, ends_at_press: bool) {
        self.fling_input(item, delta, ends_at_press);
        self.settle();
    }

    fn fling_input(&mut self, item: u32, delta: Offset, ends_at_press: bool) {
        let start = self.center(item);
        self.event(PointerPhase::Down, start, 20);
        let launch = if ends_at_press {
            let launch = start - delta;
            self.event(PointerPhase::Move, launch, 100);
            launch
        } else {
            start
        };
        // 30 pixels every 30 ms = 1000 px/s, matching the reference driver.
        for step in 1..=10 {
            self.event(
                PointerPhase::Move,
                launch + scale(delta, step as f32 / 10.),
                30,
            );
        }
        self.event(PointerPhase::Up, launch + delta, 0);
    }

    fn short_fling(&mut self, item: u32, delta: Offset) {
        let start = self.center(item);
        self.event(PointerPhase::Down, start, 20);
        let began = self.time + Duration::from_millis(self.ms);
        // Flutter's fling driver sends 50 samples at 1,000 px/s.
        // 30 px over those samples gives a 600 microsecond step.
        for step in 0..=50 {
            self.tree.dispatch_gesture(PointerEvent {
                pointer: 1,
                position: start + scale(delta, step as f32 / 50.),
                phase: PointerPhase::Move,
                time: began + Duration::from_micros(step * 600),
            });
        }
        self.tree.dispatch_gesture(PointerEvent {
            pointer: 1,
            position: start + delta,
            phase: PointerPhase::Up,
            time: began + Duration::from_micros(30_600),
        });
        self.ms += 31;
        self.frame(0);
        self.frame(300);
    }

    fn configure_confirmation(&mut self, answer: Option<bool>) -> Dismissals {
        let calls = Rc::new(RefCell::new(Vec::new()));
        self.scene.confirmation = Some(Confirmation {
            answer,
            calls: calls.clone(),
        });
        self.rebuild();
        calls
    }

    fn rebuild(&mut self) {
        self.tree.update(self.root, self.scene.view()).unwrap();
        self.tree.layout(Constraints::tight(VIEWPORT)).unwrap();
    }

    fn update_for(&self, item: u32) -> DismissUpdateDetails {
        self.scene
            .updates
            .borrow()
            .iter()
            .rev()
            .find(|(row, _)| *row == item)
            .expect("widget sent an update")
            .1
    }

    fn frame(&mut self, after_ms: u64) {
        let before = self.scene.dismissals.borrow().len();
        self.ms += after_ms;
        self.tree
            .update_compositor(self.time + Duration::from_millis(self.ms))
            .unwrap();
        if self.scene.dismissals.borrow().len() != before {
            self.tree.update(self.root, self.scene.view()).unwrap();
        }
        self.tree.layout(Constraints::tight(VIEWPORT)).unwrap();
    }

    fn settle(&mut self) {
        for _ in 0..90 {
            self.frame(16);
        }
    }

    fn content_mounted(&self, item: u32) -> bool {
        self.tree.element_with_key(&label(item)).is_some()
    }

    fn expect(&self, expected: &[(u32, DismissDirection)]) {
        assert_eq!(self.scene.dismissals.borrow().as_slice(), expected);
        for &(item, _) in expected {
            assert!(
                self.tree.element_with_key(&key(item)).is_none(),
                "dismissed row {item} is still mounted"
            );
        }
        assert_eq!(
            self.scene.controller.offset(),
            0.,
            "competing scroll axis should not move"
        );
    }

    fn retained(&self, item: u32) {
        assert!(
            self.tree.element_with_key(&key(item)).is_some(),
            "row {item} was removed"
        );
    }
}

#[test]
fn horizontal_drags_dismiss_in_both_directions_without_scrolling_a_vertical_list() {
    let mut fixture = Fixture::new(Axis::Vertical, DismissDirection::Horizontal, None);
    fixture.drag(0, Offset::new(770., 0.));
    fixture.expect(&[(0, DismissDirection::StartToEnd)]);
    fixture.drag(1, Offset::new(-770., 0.));
    fixture.expect(&[
        (0, DismissDirection::StartToEnd),
        (1, DismissDirection::EndToStart),
    ]);
}

#[test]
fn horizontal_flings_dismiss_in_both_directions_without_moving_the_parent_list() {
    let mut fixture = Fixture::new(Axis::Vertical, DismissDirection::Horizontal, None);
    fixture.fling(0, Offset::new(300., 0.), false);
    fixture.expect(&[(0, DismissDirection::StartToEnd)]);
    fixture.fling(1, Offset::new(-300., 0.), false);
    fixture.expect(&[
        (0, DismissDirection::StartToEnd),
        (1, DismissDirection::EndToStart),
    ]);
}

#[test]
fn an_exact_zero_extent_does_not_fling_but_nonzero_extent_does() {
    let mut fixture = Fixture::new(Axis::Vertical, DismissDirection::Horizontal, Some(0.95));
    for delta in [Offset::new(300., 0.), Offset::new(-300., 0.)] {
        fixture.fling(0, delta, true);
        fixture.expect(&[]);
        fixture.retained(0);
    }
    fixture.fling(0, Offset::new(300., 0.), false);
    fixture.expect(&[(0, DismissDirection::StartToEnd)]);
    fixture.fling(1, Offset::new(-300., 0.), false);
    fixture.expect(&[
        (0, DismissDirection::StartToEnd),
        (1, DismissDirection::EndToStart),
    ]);
}

#[test]
fn vertical_drags_dismiss_in_both_directions_inside_a_horizontal_list() {
    let mut fixture = Fixture::new(Axis::Horizontal, DismissDirection::Vertical, None);
    fixture.drag(0, Offset::new(0., -570.));
    fixture.expect(&[(0, DismissDirection::Up)]);
    fixture.drag(1, Offset::new(0., 570.));
    fixture.expect(&[(0, DismissDirection::Up), (1, DismissDirection::Down)]);
}

#[test]
fn a_threshold_of_one_keeps_the_row_in_that_direction_even_when_flinging() {
    let mut fixture = Fixture::new(Axis::Vertical, DismissDirection::Horizontal, Some(1.0));
    fixture.fling(0, Offset::new(300., 0.), false);
    fixture.expect(&[]);
    fixture.retained(0);
    fixture.fling(0, Offset::new(-300., 0.), false);
    fixture.expect(&[(0, DismissDirection::EndToStart)]);
}

#[test]
fn flung_row_foreground_is_still_mounted_at_100_milliseconds() {
    let mut fixture = Fixture::new(Axis::Vertical, DismissDirection::Horizontal, None);
    for (item, delta) in [(0, -300.), (1, 300.)] {
        fixture.fling_input(item, Offset::new(delta, 0.), false);
        fixture.frame(0);
        fixture.frame(100);
        assert!(
            fixture.content_mounted(item),
            "row {item} has not finished sliding"
        );
    }
}

#[test]
fn flung_row_foreground_has_departed_at_300_milliseconds() {
    let mut fixture = Fixture::new(Axis::Vertical, DismissDirection::Horizontal, None);
    for (item, delta) in [(1, -300.), (0, 300.)] {
        fixture.fling_input(item, Offset::new(delta, 0.), false);
        fixture.frame(0);
        fixture.frame(300);
        assert!(
            !fixture.content_mounted(item),
            "row {item} has entered the collapse"
        );
    }
}

fn check_one_direction(
    axis: Axis,
    direction: DismissDirection,
    text_direction: TextDirection,
    accepts_positive: bool,
    fling: bool,
    multiple_rows: bool,
) {
    let mut fixture = Fixture::with_text_direction(axis, direction, None, text_direction);
    let sign = if accepts_positive { 1. } else { -1. };
    let extent = if fling {
        300.
    } else if axis == Axis::Vertical {
        770.
    } else {
        570.
    };
    let allowed = if axis == Axis::Vertical {
        Offset::new(sign * extent, 0.)
    } else {
        Offset::new(0., sign * extent)
    };
    let gesture = |f: &mut Fixture, item, delta| {
        if fling {
            f.fling(item, delta, false);
        } else {
            f.drag(item, delta);
        }
    };
    let count = if multiple_rows { 2 } else { 1 };
    for row in 0..count {
        gesture(&mut fixture, row, scale(allowed, -1.));
        fixture.expect(&[]);
        fixture.retained(row);
    }
    let mut dismissed = Vec::new();
    for row in 0..count {
        gesture(&mut fixture, row, allowed);
        dismissed.push((row, direction));
        fixture.expect(&dismissed);
    }
}

#[test]
fn left_and_right_drag_and_fling_respect_the_configured_reading_direction() {
    for (text_direction, direction, accepts_positive, multiple_rows) in [
        (
            TextDirection::Ltr,
            DismissDirection::EndToStart,
            false,
            true,
        ),
        (
            TextDirection::Ltr,
            DismissDirection::StartToEnd,
            true,
            false,
        ),
        (
            TextDirection::Rtl,
            DismissDirection::EndToStart,
            true,
            false,
        ),
        (
            TextDirection::Rtl,
            DismissDirection::StartToEnd,
            false,
            true,
        ),
    ] {
        for fling in [false, true] {
            check_one_direction(
                Axis::Vertical,
                direction,
                text_direction,
                accepts_positive,
                fling,
                multiple_rows,
            );
        }
    }
}

#[test]
fn up_and_down_drag_and_fling_reject_the_disallowed_direction() {
    for (direction, accepts_positive) in [
        (DismissDirection::Up, false),
        (DismissDirection::Down, true),
    ] {
        for fling in [false, true] {
            check_one_direction(
                Axis::Horizontal,
                direction,
                TextDirection::Ltr,
                accepts_positive,
                fling,
                false,
            );
        }
    }
}

#[test]
fn a_threshold_of_one_keeps_the_row_in_that_direction_even_on_a_full_drag() {
    let mut fixture = Fixture::new(Axis::Vertical, DismissDirection::Horizontal, Some(1.0));
    // Start just inside the row and pass its right edge. The whole row
    // extent has been dragged, so this exercises move completion as well.
    let start = fixture.center(0) - Offset::new(389.9, 0.);
    let end = start + Offset::new(780.1, 0.);
    fixture.event(PointerPhase::Down, start, 20);
    fixture.event(PointerPhase::Move, end, 500);
    fixture.event(PointerPhase::Up, end, 200);
    fixture.settle();
    fixture.expect(&[]);
    fixture.retained(0);
    fixture.drag(0, Offset::new(-770., 0.));
    fixture.expect(&[(0, DismissDirection::EndToStart)]);
}

#[test]
fn confirmation_distinguishes_true_false_and_none_in_both_directions() {
    for answer in [Some(true), Some(false), None] {
        let mut fixture = Fixture::new(Axis::Vertical, DismissDirection::Horizontal, None);
        let calls = fixture.configure_confirmation(answer);
        let mut expected = Vec::new();
        for (item, x, direction) in [
            (0, 300., DismissDirection::StartToEnd),
            (1, -300., DismissDirection::EndToStart),
        ] {
            fixture.fling(item, Offset::new(x, 0.), false);
            assert_eq!(calls.borrow().last(), Some(&(item, direction)));
            if answer == Some(true) {
                expected.push((item, direction));
            } else {
                fixture.retained(item);
                assert!(fixture.content_mounted(item));
            }
            fixture.expect(&expected);
        }
        assert_eq!(
            calls.borrow().len(),
            2,
            "exactly one confirmation per release"
        );
    }
}

#[test]
fn short_fast_drags_do_not_dismiss_rows_in_either_list_orientation() {
    for axis in [Axis::Horizontal, Axis::Vertical] {
        let mut fixture = Fixture::new(axis, DismissDirection::Horizontal, None);
        for (item, x) in [(0, -30.), (1, 30.)] {
            fixture.short_fling(item, Offset::new(x, 0.));
            assert!(
                fixture.content_mounted(item),
                "short fast motion dismissed row {item} in {axis:?}"
            );
            fixture.expect(&[]);
        }
    }
}

#[test]
fn rebuilds_between_drag_moves_do_not_assert_or_dismiss() {
    let mut fixture = Fixture::new(Axis::Horizontal, DismissDirection::Down, None);
    let element = fixture.tree.element_with_key(&label(0)).unwrap();
    let start = fixture.tree.element_bounds(element).unwrap().origin;
    fixture.event(PointerPhase::Down, start, 20);
    for step in 1..=4 {
        fixture.event(
            PointerPhase::Move,
            start + Offset::new(0., step as f32 * 5.),
            30,
        );
        fixture.rebuild();
    }
    fixture.event(PointerPhase::Up, start + Offset::new(0., 20.), 80);
    fixture.settle();
    fixture.expect(&[]);
    fixture.retained(0);
}

#[test]
fn on_update_tracks_progress_threshold_history_and_confirmation_rollback() {
    let mut fixture = Fixture::new(Axis::Horizontal, DismissDirection::Horizontal, None);
    fixture.drag_input(0, Offset::new(20., 0.));
    fixture.frame(0);
    assert!((fixture.update_for(0).progress - 0.2).abs() < 1e-6);

    fixture.fling(0, Offset::new(-300., 0.), false);
    fixture.expect(&[(0, DismissDirection::EndToStart)]);
    assert_eq!(
        fixture.update_for(0),
        DismissUpdateDetails {
            direction: DismissDirection::EndToStart,
            reached: true,
            previous_reached: true,
            progress: 1.,
        }
    );

    fixture.short_fling(1, Offset::new(30., 0.));
    fixture.retained(1);
    let returned = DismissUpdateDetails {
        direction: DismissDirection::StartToEnd,
        reached: false,
        previous_reached: false,
        progress: 0.,
    };
    assert_eq!(fixture.update_for(1), returned);

    fixture.fling(1, Offset::new(300., 0.), false);
    let removed = [
        (0, DismissDirection::EndToStart),
        (1, DismissDirection::StartToEnd),
    ];
    fixture.expect(&removed);
    assert_eq!(
        fixture.update_for(1),
        DismissUpdateDetails {
            direction: DismissDirection::StartToEnd,
            reached: true,
            previous_reached: true,
            progress: 1.,
        }
    );

    let calls = fixture.configure_confirmation(Some(false));
    fixture.fling(2, Offset::new(300., 0.), false);
    assert_eq!(
        calls.borrow().as_slice(),
        [(2, DismissDirection::StartToEnd)]
    );
    fixture.expect(&removed);
    fixture.retained(2);
    assert_eq!(fixture.update_for(2), returned);
}
