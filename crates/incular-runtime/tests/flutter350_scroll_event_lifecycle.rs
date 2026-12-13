//! Mounted comparison with Flutter 3.50.0's widgets/scroll_events_test.dart.
use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_config::{Constraints, RuntimeEnvironment};
use incular_core::{
    Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase, Size, time::Instant,
};
use incular_runtime::Runtime;
use incular_scroll::{ScrollAnimationCompletion, ScrollNotificationType as Kind};
use incular_widgets::{
    Curve, NotificationListener, RawPointerEvent, ScrollController, SingleChildScrollView, SizedBox,
};

use Kind::{End, Start, Update};

struct Scene {
    runtime: Runtime,
    controller: ScrollController,
    events: Rc<RefCell<Vec<Kind>>>,
    time: Instant,
}

impl Scene {
    fn mount() -> Self {
        Self::mount_child(SizedBox::new().width(1000.).height(1000.))
    }

    fn mount_child(child: impl Into<incular_widgets::Widget>) -> Self {
        let events = Rc::new(RefCell::new(Vec::new()));
        let controller = ScrollController::new();
        let child = SingleChildScrollView::new(child).controller(controller.clone());
        let widget = NotificationListener::new(child).on_notification({
            let events = events.clone();
            move |event| {
                if matches!(event.kind, Start | Update | End) {
                    events.borrow_mut().push(event.kind);
                }
                false
            }
        });
        let mut runtime = Runtime::new(widget.into()).unwrap();
        runtime.set_environment(RuntimeEnvironment {
            viewport: Size::new(800., 600.),
            scale_factor: 3.,
            ..Default::default()
        });
        let mut scene = Self {
            runtime,
            controller,
            events,
            time: Instant::now(),
        };
        scene.pump(0);
        scene.expect(&[]);
        assert_eq!(scene.controller.max_offset(), 400.);
        scene
    }

    fn pump(&mut self, millis: u64) {
        self.time += Duration::from_millis(millis);
        self.runtime
            .run_frame_at(Constraints::tight(Size::new(800., 600.)), self.time)
            .unwrap();
    }

    fn expect(&self, expected: &[Kind]) {
        assert_eq!(
            self.events.borrow().as_slice(),
            expected,
            "offset: {}",
            self.controller.offset()
        );
    }

    fn transitions(&self, expected: &[Kind]) {
        let got: Vec<_> = self
            .events
            .borrow()
            .iter()
            .copied()
            .filter(|event| *event != Update)
            .collect();
        assert_eq!(got, expected, "offset: {}", self.controller.offset());
    }

    fn contact(&mut self, id: u64, phase: PointerPhase, point: Offset, time: Instant) {
        let _ = self.runtime.handle_raw_pointer_event(RawPointerEvent::new(
            id,
            0,
            PointerDeviceKind::Touch,
            if phase == PointerPhase::Up {
                0
            } else {
                PRIMARY_POINTER_BUTTON
            },
            point,
            phase,
            time,
        ));
    }

    fn fling(&mut self, id: u64, direction: f32) {
        // Flutter's WidgetTester.flingFrom uses 51 equally spaced move
        // samples at 500 logical px/s along a 50px-by-50px diagonal.
        let point = Offset::new(100., 100.);
        let down = self.time;
        self.contact(id, PointerPhase::Down, point, down);
        let micros_per_sample = (2.0_f64).sqrt() * 2_000.;
        let mut last_pump = 0.0;
        for index in 0..=50 {
            let sample = micros_per_sample * f64::from(index);
            let coordinate = direction * index as f32;
            self.contact(
                id,
                PointerPhase::Move,
                point + Offset::new(coordinate, coordinate),
                down + Duration::from_micros(sample.round() as u64),
            );
            let next = sample + micros_per_sample;
            if next - last_pump > 16_000. {
                self.time += Duration::from_micros((next - last_pump).trunc() as u64);
                self.pump(0);
                last_pump = next;
            }
        }
        self.contact(
            id,
            PointerPhase::Up,
            point + Offset::new(direction * 50., direction * 50.),
            down + Duration::from_micros((micros_per_sample * 51.).round() as u64),
        );
    }

    fn animate(&self) -> ScrollAnimationCompletion {
        self.controller
            .animate_to_completion(100., Duration::from_secs(1), Curve::Linear)
    }

    fn halfway_trace(&mut self) -> ScrollAnimationCompletion {
        let completion = self.animate();
        assert!(!completion.is_complete());
        self.expect(&[Start]);
        self.pump(100);
        self.expect(&[Start]);
        self.pump(100);
        self.expect(&[Start, Update]);
        assert_eq!(self.controller.offset(), 10.);
        assert!(!completion.is_complete());
        completion
    }
}

#[test]
fn a_slow_drag_reports_start_before_moving_and_ends_on_release() {
    let mut scene = Scene::mount();
    let origin = Offset::new(100., 100.);
    scene.contact(1, PointerPhase::Down, origin, scene.time);
    scene.expect(&[Start]);
    scene.pump(1000);
    scene.expect(&[Start]);
    scene.contact(1, PointerPhase::Move, Offset::new(90., 90.), scene.time);
    scene.expect(&[Start, Update]);
    scene.pump(1000);
    scene.expect(&[Start, Update]);
    assert_eq!(scene.controller.offset(), 10.);
    scene.contact(1, PointerPhase::Up, Offset::new(90., 90.), scene.time);
    scene.expect(&[Start, Update, End]);
    scene.pump(1000);
    scene.expect(&[Start, Update, End]);
}

#[test]
fn animate_to_starts_before_the_first_frame_and_completes_after_end() {
    let mut scene = Scene::mount();
    let completion = scene.halfway_trace();
    scene.pump(1500);
    scene.expect(&[Start, Update, Update, End]);
    assert_eq!(scene.controller.offset(), 100.);
    assert!(completion.is_complete());
}

#[test]
fn jump_to_dispatches_the_entire_bracket_synchronously() {
    let mut scene = Scene::mount();
    assert!(scene.controller.jump_to(100.));
    scene.expect(&[Start, Update, End]);
    assert_eq!(scene.controller.offset(), 100.);
    scene.pump(0);
    scene.expect(&[Start, Update, End]);
}

#[test]
fn jump_to_ends_a_running_animation_before_its_own_bracket() {
    let mut scene = Scene::mount();
    let completion = scene.halfway_trace();
    assert!(scene.controller.jump_to(100.));
    scene.expect(&[Start, Update, End, Start, Update, End]);
    scene.pump(100);
    assert!(completion.is_complete());
    scene.expect(&[Start, Update, End, Start, Update, End]);
    scene.pump(1500);
    scene.expect(&[Start, Update, End, Start, Update, End]);
    assert_eq!(scene.controller.offset(), 100.);
}

#[test]
fn replacing_a_running_animation_does_not_end_the_existing_bracket() {
    let mut scene = Scene::mount();
    let old = scene.halfway_trace();
    let replacement = scene.animate();
    assert!(!replacement.is_complete());
    scene.expect(&[Start, Update]);
    scene.pump(100);
    scene.expect(&[Start, Update]);
    assert!(old.is_complete());
    assert!(!replacement.is_complete());
    scene.pump(1500);
    scene.expect(&[Start, Update, Update, End]);
    assert_eq!(scene.controller.offset(), 100.);
    assert!(replacement.is_complete());
}

fn verify_followup_fling(pause: bool) {
    let mut scene = Scene::mount();
    scene.fling(1, -1.);
    scene.pump(1000);
    scene.transitions(&[Start]);
    if pause {
        scene.pump(60_000);
    }
    scene.fling(2, -1.);
    scene.transitions(&[Start, End, Start]);
    scene.pump(1000);
    scene.pump(1000);
    scene.transitions(&[Start, End, Start, End]);
    assert!(scene.controller.offset() > 0.);
}

#[test]
fn a_second_fling_interrupts_the_first_and_makes_a_separate_bracket() {
    verify_followup_fling(false);
}

#[test]
fn a_second_fling_after_idle_also_makes_a_separate_bracket() {
    verify_followup_fling(true);
}

#[test]
fn flinging_past_the_start_still_balances_start_and_end() {
    let mut scene = Scene::mount();
    scene.fling(1, 1.);
    for _ in 0..3 {
        scene.pump(1000);
    }
    assert_eq!(scene.events.borrow().first(), Some(&Start));
    assert_eq!(scene.events.borrow().last(), Some(&End));
    scene.transitions(&[Start, End]);
    assert_eq!(scene.controller.offset(), 0.);
}

#[test]
fn jumping_to_current_pixels_before_the_first_tick_only_ends_the_drive() {
    let mut scene = Scene::mount();
    let completion = scene.animate();
    assert!(scene.controller.is_scrolling());
    scene.expect(&[Start]);
    assert!(!scene.controller.jump_to(scene.controller.offset()));
    assert!(!scene.controller.is_scrolling());
    scene.expect(&[Start, End]);
    scene.pump(2000);
    scene.expect(&[Start, End]);
    assert!(completion.is_complete());
    assert_eq!(scene.controller.offset(), 0.);
}

#[test]
fn reduced_motion_lands_and_closes_an_already_announced_drive_once() {
    let mut scene = Scene::mount();
    let mut environment = scene.runtime.environment();
    environment.reduced_motion = true;
    assert!(scene.runtime.set_environment(environment));
    let completion = scene.animate();
    scene.expect(&[Start]);
    scene.pump(16);
    scene.expect(&[Start, Update, End]);
    assert!(completion.is_complete());
    assert!(!scene.controller.is_scrolling());
    assert_eq!(scene.controller.offset(), 100.);
    scene.pump(100);
    scene.expect(&[Start, Update, End]);
}

#[test]
fn touch_holds_an_announced_drive_before_its_first_tick() {
    let mut scene = Scene::mount();
    let point = Offset::new(100., 100.);
    let completion = scene.animate();
    scene.expect(&[Start]);
    scene.contact(1, PointerPhase::Down, point, scene.time);
    scene.expect(&[Start, End, Start]);
    scene.pump(2000);
    assert!(completion.is_complete());
    assert_eq!(scene.controller.offset(), 0.);
    scene.contact(1, PointerPhase::Up, point, scene.time);
    scene.expect(&[Start, End, Start, End]);
}

#[test]
fn the_stop_tap_does_not_reach_the_unpumped_drives_child() {
    use incular_widgets::{GestureDetector, HitTestBehavior};
    use std::cell::Cell;

    let taps = Rc::new(Cell::new(0));
    let content = GestureDetector::new(SizedBox::new().width(1000.).height(1000.))
        .behavior(HitTestBehavior::Opaque)
        .on_tap({
            let taps = taps.clone();
            move || taps.set(taps.get() + 1)
        });
    let mut scene = Scene::mount_child(content);
    let completion = scene.animate();
    let point = Offset::new(100., 100.);
    scene.contact(1, PointerPhase::Down, point, scene.time);
    scene.contact(
        1,
        PointerPhase::Up,
        point,
        scene.time + Duration::from_millis(1),
    );
    assert_eq!(
        taps.get(),
        0,
        "the contact holding a drive is not a child tap"
    );
    scene.pump(1000);
    assert!(completion.is_complete());
    assert_eq!(scene.controller.offset(), 0.);
    scene.contact(2, PointerPhase::Down, point, scene.time);
    scene.contact(
        2,
        PointerPhase::Up,
        point,
        scene.time + Duration::from_millis(1),
    );
    assert_eq!(
        taps.get(),
        1,
        "the child is interactive again after the hold"
    );
}
