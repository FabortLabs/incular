//! Mounted equivalents of Flutter's clamp_overscrolls_test.dart.

use std::time::Duration;

use incular_config::{Constraints, TargetPlatform, TextDirection};
use incular_core::{
    Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase, Size, time::Instant,
};
use incular_runtime::Runtime;
use incular_scroll::{ScrollController, ScrollPhysics};
use incular_widgets::{
    Column, CrossAxisAlignment, Directionality, Expanded, RawPointerEvent, SingleChildScrollView,
    SizedBox, Text, Widget,
};

struct Rig {
    runtime: Runtime,
    controller: ScrollController,
    now: Instant,
    pointer: u64,
}

impl Rig {
    fn new(physics: ScrollPhysics, initial: f32) -> Self {
        let controller = ScrollController::new().with_initial_scroll_offset(initial);
        let text_row = |name| -> Widget {
            let label = Widget::from(Text::new(name)).with_key(name);
            SizedBox::new().height(100.).child(label).into()
        };
        let column = Column::new([
            text_row("top"),
            Expanded::new(SizedBox::shrink()).into(),
            text_row("bottom"),
        ])
        .cross_axis_alignment(CrossAxisAlignment::Start);
        let view = SingleChildScrollView::new(SizedBox::new().height(650.).child(column))
            .physics(physics)
            .controller(controller.clone());
        let root = Directionality::new(TextDirection::Ltr, view);
        let root = Widget::environment_scope(TargetPlatform::Android, root.into());
        let mut rig = Self {
            runtime: Runtime::new(root).unwrap(),
            controller,
            now: Instant::now(),
            pointer: 0,
        };
        rig.frame(0);
        assert_eq!(
            (rig.controller.min_offset(), rig.controller.max_offset()),
            (0., 50.)
        );
        rig
    }

    fn frame(&mut self, elapsed_ms: u64) {
        self.now += Duration::from_millis(elapsed_ms);
        self.runtime
            .run_frame_at(Constraints::tight(Size::new(800., 600.)), self.now)
            .unwrap();
    }

    fn origin(&self, key: &str) -> Offset {
        let tree = self.runtime.tree();
        let element = tree.element_with_key(&key.into()).unwrap();
        tree.element_bounds(element).unwrap().origin
    }

    fn drag_from(&mut self, key: &str, dy: f32) {
        let start = self.origin(key);
        self.pointer += 1;
        for (phase, point, elapsed) in [
            (PointerPhase::Down, start, 1),
            (
                PointerPhase::Move,
                start + Offset::new(0., 18. * dy.signum()),
                20,
            ),
            (PointerPhase::Move, start + Offset::new(0., dy), 20),
            (PointerPhase::Up, start + Offset::new(0., dy), 20),
        ] {
            self.now += Duration::from_millis(elapsed);
            self.runtime.handle_raw_pointer_event(RawPointerEvent::new(
                self.pointer,
                self.pointer,
                PointerDeviceKind::Touch,
                if phase == PointerPhase::Up {
                    0
                } else {
                    PRIMARY_POINTER_BUTTON
                },
                point,
                phase,
                self.now,
            ));
        }
        self.frame(0);
    }
}

#[test]
fn clamping_never_paints_past_either_end_unlike_bouncing() {
    let mut bounce = Rig::new(ScrollPhysics::BOUNCING, 0.);
    assert_eq!(
        (bounce.origin("top").y, bounce.origin("bottom").y),
        (0., 550.)
    );
    bounce.drag_from("top", 400.);
    assert!(bounce.origin("top").y > 0.);
    bounce.frame(1000);
    bounce.drag_from("bottom", -400.);
    assert!(bounce.origin("bottom").y < 500.);

    let mut clamp = Rig::new(ScrollPhysics::CLAMPING, 0.);
    clamp.drag_from("top", 400.);
    assert_eq!(clamp.origin("top").y, 0.);
    clamp.frame(1000);
    clamp.drag_from("bottom", -400.);
    assert_eq!(clamp.origin("bottom").y, 500.);
}

#[test]
fn physical_drags_keep_clamped_position_at_either_boundary() {
    let mut bounce = Rig::new(ScrollPhysics::BOUNCING, 0.);
    bounce.drag_from("top", 400.);
    assert!(bounce.controller.offset() < 0.);
    bounce.frame(1000);
    bounce.drag_from("bottom", -400.);
    assert!(bounce.controller.offset() > 50.);

    let mut clamp = Rig::new(ScrollPhysics::CLAMPING, 0.);
    clamp.drag_from("top", 400.);
    assert_eq!(clamp.controller.offset(), 0.);
    clamp.frame(1000);
    clamp.drag_from("bottom", -400.);
    assert_eq!(clamp.controller.offset(), 50.);
}

#[test]
fn initial_pixels_are_clamped_before_the_first_published_frame() {
    for (initial, expected) in [(-400., 0.), (800., 50.)] {
        let rig = Rig::new(ScrollPhysics::CLAMPING, initial);
        assert_eq!(rig.controller.offset(), expected);
        assert_eq!(rig.origin("top").y, -expected);
    }
}

#[test]
fn jump_to_publishes_out_of_range_pixels_before_springing_to_the_clamp() {
    for (requested, expected) in [(-400., 0.), (800., 50.)] {
        let mut rig = Rig::new(ScrollPhysics::CLAMPING, 0.);
        assert!(rig.controller.jump_to(requested));
        rig.frame(0);
        assert_eq!(rig.controller.offset(), requested);
        assert_eq!(rig.origin("top").y, -requested);
        rig.frame(1000);
        assert_eq!(rig.controller.offset(), expected);
        assert_eq!(rig.origin("top").y, -expected);
    }
}
