//! The pinned GestureDetector drag and standalone double-tap fixtures.
use incular_config::{Constraints, TextDirection};
use incular_core::{
    Color, DragStartBehavior, InputEvent, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind,
    PointerPhase, PointerSampleMetadata, Size, time::Instant,
};
use incular_runtime::Runtime;
use incular_widgets::{Directionality, GestureDetector, Widget};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

struct Fixture {
    runtime: Runtime,
    start: Instant,
}

impl Fixture {
    fn new(widget: impl Into<Widget>) -> Self {
        let scene = Directionality::new(TextDirection::Ltr, widget);
        let mut f = Self {
            runtime: Runtime::new(scene.into()).unwrap(),
            start: Instant::now(),
        };
        f.frame(0);
        f
    }

    fn frame(&mut self, millis: u64) {
        self.runtime
            .run_frame_at(
                Constraints::tight(Size::new(800., 600.)),
                self.start + Duration::from_millis(millis),
            )
            .unwrap();
    }

    fn event(&mut self, pointer: u64, time: u64, phase: PointerPhase, position: Offset) {
        self.device_event(pointer, time, PointerDeviceKind::Touch, phase, position);
    }

    fn device_event(
        &mut self,
        pointer: u64,
        time: u64,
        kind: PointerDeviceKind,
        phase: PointerPhase,
        position: Offset,
    ) {
        let _ = self.runtime.handle_input_at(
            InputEvent::PointerWithMetadata {
                pointer,
                device: 0,
                kind,
                buttons: if phase == PointerPhase::Up {
                    0
                } else {
                    PRIMARY_POINTER_BUTTON
                },
                button: (phase != PointerPhase::Move).then_some(PRIMARY_POINTER_BUTTON),
                sample: PointerSampleMetadata::default(),
                phase,
                position,
            },
            self.start + Duration::from_millis(time),
        );
    }

    fn update(&mut self, widget: impl Into<Widget>, millis: u64) {
        let root = self.runtime.tree().root().unwrap();
        let scene = Directionality::new(TextDirection::Ltr, widget);
        self.runtime.schedule_update(root, scene.into()).unwrap();
        self.frame(millis);
    }

    fn tap(&mut self, pointer: u64, time: u64) {
        let point = Offset::new(400., 300.);
        self.event(pointer, time, PointerPhase::Down, point);
        self.event(pointer, time, PointerPhase::Up, point);
    }
}

fn hit_box() -> Widget {
    Widget::box_(Size::new(800., 600.), Color::rgba(0, 255, 0, 255))
}

#[derive(Clone, Debug, PartialEq)]
enum Drag {
    Start,
    Primary(f32),
    Pan(Offset),
    End,
    WrongAxis,
}

#[test]
fn an_uncontested_vertical_drag_starts_on_down_and_reports_one_pixel() {
    let history = Rc::new(RefCell::new(Vec::new()));
    let (starts, updates, ends) = (history.clone(), history.clone(), history.clone());
    let detector = GestureDetector::new(hit_box())
        .on_vertical_drag_start(move |_| starts.borrow_mut().push(Drag::Start))
        .on_vertical_drag_update(move |details| {
            updates
                .borrow_mut()
                .push(Drag::Primary(details.primary_delta.unwrap()))
        })
        .on_vertical_drag_end(move |_| ends.borrow_mut().push(Drag::End));
    let mut f = Fixture::new(detector);
    assert!(history.borrow().is_empty());
    f.event(7, 0, PointerPhase::Down, Offset::new(10., 10.));
    assert_eq!(*history.borrow(), [Drag::Start]);
    f.event(7, 1, PointerPhase::Move, Offset::new(10., 9.));
    assert_eq!(*history.borrow(), [Drag::Start, Drag::Primary(-1.)]);
    f.event(7, 2, PointerPhase::Up, Offset::new(10., 9.));
    assert_eq!(
        *history.borrow(),
        [Drag::Start, Drag::Primary(-1.), Drag::End]
    );
}

#[test]
fn two_competing_axis_gestures_can_reuse_the_same_pointer_id() {
    let history = Rc::new(RefCell::new(Vec::new()));
    let (updates, ends, wrong_update, wrong_end) = (
        history.clone(),
        history.clone(),
        history.clone(),
        history.clone(),
    );
    let detector = GestureDetector::new(hit_box())
        .drag_start_behavior(DragStartBehavior::Down)
        .on_vertical_drag_update(move |details| {
            updates
                .borrow_mut()
                .push(Drag::Primary(details.primary_delta.unwrap()))
        })
        .on_vertical_drag_end(move |_| ends.borrow_mut().push(Drag::End))
        .on_horizontal_drag_update(move |_| wrong_update.borrow_mut().push(Drag::WrongAxis))
        .on_horizontal_drag_end(move |_| wrong_end.borrow_mut().push(Drag::WrongAxis));
    let mut f = Fixture::new(detector);
    for time in [0, 10] {
        f.event(7, time, PointerPhase::Down, Offset::new(10., 10.));
        f.event(7, time + 1, PointerPhase::Move, Offset::new(10., 50.));
        f.event(7, time + 2, PointerPhase::Up, Offset::new(10., 50.));
    }
    let events = history.borrow();
    assert_eq!(events.iter().filter(|e| **e == Drag::End).count(), 2);
    assert!(!events.contains(&Drag::WrongAxis));
    assert_eq!(
        events
            .iter()
            .map(|e| match e {
                Drag::Primary(delta) => *delta,
                _ => 0.,
            })
            .sum::<f32>(),
        80.
    );
}

#[test]
fn an_uncontested_pan_consumes_the_whole_diagonal_and_finishes() {
    let history = Rc::new(RefCell::new(Vec::new()));
    let (starts, updates, ends) = (history.clone(), history.clone(), history.clone());
    let detector = GestureDetector::new(hit_box())
        .on_pan_start(move |_| starts.borrow_mut().push(Drag::Start))
        .on_pan_update(move |details| updates.borrow_mut().push(Drag::Pan(details.delta)))
        .on_pan_end(move |_| ends.borrow_mut().push(Drag::End));
    let mut f = Fixture::new(detector);
    assert!(history.borrow().is_empty());
    f.event(1, 0, PointerPhase::Down, Offset::new(10., 10.));
    f.event(1, 1, PointerPhase::Move, Offset::new(30., 40.));
    f.event(1, 2, PointerPhase::Up, Offset::new(30., 40.));
    let events = history.borrow();
    assert_eq!(events.first(), Some(&Drag::Start));
    assert_eq!(events.last(), Some(&Drag::End));
    let total = events.iter().fold(Offset::ZERO, |acc, event| match event {
        Drag::Pan(delta) => Offset::new(acc.x + delta.x, acc.y + delta.y),
        _ => acc,
    });
    assert_eq!(total, Offset::new(20., 30.));
}

fn double_tap(down_only: bool) {
    let calls = Rc::new(Cell::new(0));
    let seen = calls.clone();
    let gesture = GestureDetector::new(hit_box());
    let gesture = if down_only {
        gesture.on_double_tap_down(move |_| seen.set(seen.get() + 1))
    } else {
        gesture.on_double_tap(move || seen.set(seen.get() + 1))
    };
    let mut f = Fixture::new(gesture);
    f.tap(1, 0);
    assert_eq!(calls.get(), 0);
    f.frame(40);
    let point = Offset::new(400., 300.);
    f.event(2, 40, PointerPhase::Down, point);
    assert_eq!(calls.get(), usize::from(down_only));
    f.event(2, 40, PointerPhase::Up, point);
    f.frame(400);
    assert_eq!(calls.get(), 1);
}

#[test]
fn double_tap_completion_runs_without_a_down_callback() {
    double_tap(false);
}

#[test]
fn double_tap_down_runs_without_a_completion_callback() {
    double_tap(true);
}

fn filtered_pan(
    log: &Rc<RefCell<Vec<Drag>>>,
    support: Option<PointerDeviceKind>,
) -> GestureDetector {
    let (starts, updates, ends) = (log.clone(), log.clone(), log.clone());
    let g = GestureDetector::new(hit_box())
        .on_pan_start(move |_| starts.borrow_mut().push(Drag::Start))
        .on_pan_update(move |d| updates.borrow_mut().push(Drag::Pan(d.delta)))
        .on_pan_end(move |_| ends.borrow_mut().push(Drag::End));
    if let Some(kind) = support {
        g.supported_devices([kind])
    } else {
        g
    }
}

fn device_gesture(f: &mut Fixture, pointer: u64, t: u64, kind: PointerDeviceKind) {
    f.device_event(pointer, t, kind, PointerPhase::Down, Offset::new(10., 10.));
    f.device_event(
        pointer,
        t + 1,
        kind,
        PointerPhase::Move,
        Offset::new(30., 40.),
    );
    f.device_event(
        pointer,
        t + 2,
        kind,
        PointerPhase::Up,
        Offset::new(30., 40.),
    );
}

fn complete_pan(log: &RefCell<Vec<Drag>>) {
    let events = log.borrow();
    assert_eq!(events.first(), Some(&Drag::Start));
    assert_eq!(events.last(), Some(&Drag::End));
    let total = events.iter().fold(Offset::ZERO, |acc, event| match event {
        Drag::Pan(delta) => Offset::new(acc.x + delta.x, acc.y + delta.y),
        _ => acc,
    });
    assert_eq!(total, Offset::new(20., 30.));
}

#[test]
fn a_mouse_only_detector_does_not_let_a_stylus_start_update_or_end() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let mut f = Fixture::new(filtered_pan(&log, Some(PointerDeviceKind::Mouse)));
    assert!(log.borrow().is_empty());
    device_gesture(&mut f, 1, 0, PointerDeviceKind::Mouse);
    complete_pan(&log);
    log.borrow_mut().clear();
    device_gesture(&mut f, 2, 10, PointerDeviceKind::Stylus);
    assert!(log.borrow().is_empty());
}

#[test]
fn changing_supported_devices_updates_the_retained_pan_path() {
    use PointerDeviceKind::{Mouse, Stylus, Unknown};
    let log = Rc::new(RefCell::new(Vec::new()));
    let mut f = Fixture::new(filtered_pan(&log, Some(Mouse)));
    device_gesture(&mut f, 1, 0, Mouse);
    complete_pan(&log);
    log.borrow_mut().clear();
    f.update(filtered_pan(&log, Some(Stylus)), 16);
    device_gesture(&mut f, 2, 16, Mouse);
    assert!(log.borrow().is_empty());
    device_gesture(&mut f, 3, 32, Stylus);
    complete_pan(&log);
    log.borrow_mut().clear();
    f.update(filtered_pan(&log, None), 48);
    device_gesture(&mut f, 4, 48, Unknown);
    complete_pan(&log);
}
