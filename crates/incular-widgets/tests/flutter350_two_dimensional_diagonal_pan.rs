use std::time::Duration;

use incular_config::Constraints;
use incular_core::{Color, Offset, PointerDeviceKind, PointerPhase, Size, time::Instant};
use incular_gestures::PointerEvent;
use incular_widgets::{
    DiagonalDragBehavior, ScrollController, TwoDimensionalChildDelegate, TwoDimensionalScrollView,
    Widget, internal::WidgetTree,
};

struct Pan {
    tree: WidgetTree,
    h: ScrollController,
    v: ScrollController,
    pointer: u64,
    position: Offset,
    stamp: Instant,
}

impl Pan {
    fn new(mode: DiagonalDragBehavior) -> Self {
        let delegate = TwoDimensionalChildDelegate::new(10, 10, |_| {
            Some(Widget::box_(Size::new(200.0, 200.0), Color::WHITE))
        });
        let mut view = TwoDimensionalScrollView::new(delegate, 200.0, 200.0);
        view.scrollable_mut().set_diagonal_drag_behavior(mode);
        let mut scene = Self {
            tree: WidgetTree::new(),
            h: view.scrollable().horizontal_controller(),
            v: view.scrollable().vertical_controller(),
            pointer: 0,
            position: Offset::ZERO,
            stamp: Instant::now(),
        };
        scene.tree.mount(view.into()).unwrap();
        scene.frame();
        scene
    }

    fn frame(&mut self) {
        self.tree
            .layout(Constraints::tight(Size::new(800.0, 600.0)))
            .unwrap();
        self.tree.update_compositor(self.stamp).unwrap();
    }

    fn send(&mut self, phase: PointerPhase) {
        self.send_timed(phase, 200);
    }

    fn send_timed(&mut self, phase: PointerPhase, milliseconds: u64) {
        self.stamp += Duration::from_millis(milliseconds);
        self.tree.dispatch_pointer_gesture_in_window(
            0,
            1,
            PointerDeviceKind::Touch,
            PointerEvent {
                pointer: self.pointer,
                position: self.position,
                phase,
                time: self.stamp,
            },
        );
        self.frame();
    }

    fn start_from_origin(&mut self) {
        self.h.jump_to(0.0);
        self.v.jump_to(0.0);
        self.frame();
        self.pointer += 1;
        self.position = Offset::new(400.0, 300.0);
        self.send(PointerPhase::Down);
    }

    fn drag(&mut self, dx: f32, dy: f32, expected: (f32, f32)) {
        self.position = self.position + Offset::new(dx, dy);
        self.send(PointerPhase::Move);
        assert_eq!(
            (self.h.offset(), self.v.offset()),
            expected,
            "move ({dx}, {dy})"
        );
    }

    fn release(&mut self) {
        self.send(PointerPhase::Up);
        assert!(!self.h.is_scrolling());
        assert!(!self.v.is_scrolling());
    }
}

#[test]
fn event_weighted_pan_locks_once_until_each_contact_is_released() {
    let mut scene = Pan::new(DiagonalDragBehavior::WeightedEvent);
    for moves in [
        vec![(0.0, -50.0, (0.0, 50.0)), (-30.0, -15.0, (0.0, 65.0))],
        vec![
            (-50.0, -50.0, (50.0, 50.0)),
            (-20.0, -50.0, (50.0, 100.0)),
            (-30.0, -30.0, (50.0, 130.0)),
        ],
        vec![(-50.0, 0.0, (50.0, 0.0)), (-15.0, -30.0, (65.0, 0.0))],
        vec![
            (-50.0, -50.0, (50.0, 50.0)),
            (-50.0, -20.0, (100.0, 50.0)),
            (-30.0, -30.0, (130.0, 50.0)),
        ],
    ] {
        scene.start_from_origin();
        for (dx, dy, expected) in moves {
            scene.drag(dx, dy, expected);
        }
        scene.release();
    }
}

#[test]
fn continuous_weighting_can_change_axis_and_unlock_for_a_diagonal() {
    let mut scene = Pan::new(DiagonalDragBehavior::WeightedContinuous);
    scene.start_from_origin();
    for (dx, dy, expected) in [
        (0.0, -50.0, (0.0, 50.0)),
        (-15.0, -50.0, (0.0, 100.0)),
        (-50.0, -15.0, (50.0, 100.0)),
        (-50.0, -50.0, (100.0, 150.0)),
    ] {
        scene.drag(dx, dy, expected);
    }
    scene.release();
}

#[test]
fn free_pan_delivers_every_component_without_a_dominant_axis() {
    let mut scene = Pan::new(DiagonalDragBehavior::Free);
    scene.start_from_origin();
    for (dx, dy, expected) in [
        (0.0, -50.0, (0.0, 50.0)),
        (-15.0, -50.0, (15.0, 100.0)),
        (-50.0, -15.0, (65.0, 115.0)),
        (-50.0, -50.0, (115.0, 165.0)),
    ] {
        scene.drag(dx, dy, expected);
    }
    scene.release();
}

#[test]
fn diagonal_release_can_fling_both_axis_activities() {
    let mut scene = Pan::new(DiagonalDragBehavior::Free);
    scene.start_from_origin();
    for _ in 0..5 {
        scene.position = scene.position + Offset::new(-25.0, -19.0);
        scene.send_timed(PointerPhase::Move, 8);
    }
    let before = (scene.h.offset(), scene.v.offset());
    assert_eq!(before, (125.0, 95.0));
    scene.send_timed(PointerPhase::Up, 8);
    assert!(scene.h.is_scrolling());
    assert!(scene.v.is_scrolling());
    for elapsed in [16, 32, 48] {
        scene
            .tree
            .pump_scroll_flings(scene.stamp + Duration::from_millis(elapsed), false);
    }
    assert!(scene.h.offset() > before.0);
    assert!(scene.v.offset() > before.1);
}

#[test]
fn both_axis_activities_follow_the_surviving_touch_and_finish_together() {
    let mut scene = Pan::new(DiagonalDragBehavior::Free);
    scene.start_from_origin();
    let original = scene.pointer;
    scene.drag(-50.0, -50.0, (50.0, 50.0));
    let original_at = scene.position;

    scene.pointer += 1;
    let newer = scene.pointer;
    scene.position = Offset::new(400.0, 300.0);
    scene.send(PointerPhase::Down);
    scene.drag(-30.0, -30.0, (80.0, 80.0));
    let newer_at = scene.position;

    scene.pointer = original;
    scene.position = original_at;
    scene.drag(-25.0, -25.0, (80.0, 80.0));
    let original_at = scene.position;

    scene.pointer = newer;
    scene.position = newer_at;
    scene.send(PointerPhase::Up);
    assert!(scene.h.is_scrolling());
    assert!(scene.v.is_scrolling());

    scene.pointer = original;
    scene.position = original_at;
    scene.drag(-20.0, -20.0, (100.0, 100.0));
    scene.release();
}

#[test]
fn a_jump_on_the_horizontal_axis_ends_the_whole_captured_pan() {
    let mut scene = Pan::new(DiagonalDragBehavior::Free);
    scene.start_from_origin();
    scene.drag(-50.0, -50.0, (50.0, 50.0));
    assert!(scene.h.jump_to(20.0));
    scene.drag(-40.0, -40.0, (20.0, 50.0));
    scene.release();
}
