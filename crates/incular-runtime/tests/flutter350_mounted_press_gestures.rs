//! Force and held-button callbacks through the actual retained gesture arena.

use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_config::{Alignment, Constraints};
use incular_core::{
    NormalizedPressure, Offset, PointerPhase, PointerSampleMetadata, Size, time::Instant,
};
use incular_runtime::Runtime;
use incular_widgets::{
    Align, ArenaGestureRecognizer, GestureDetector, GestureRecognizerFactoryWithHandlers,
    LongPressGestureRecognizer, PointerDeviceKind, RawGestureDetector, RawPointerEvent, SizedBox,
    Widget, internal::GestureCallbacks,
};

const POINT: Offset = Offset::new(400., 50.);
const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};
type Calls = Rc<RefCell<Vec<&'static str>>>;

fn record(log: &Calls, event: &'static str) -> impl Fn() + 'static {
    let log = log.clone();
    move || log.borrow_mut().push(event)
}

fn mount(child: impl Into<Widget>) -> (Runtime, Instant) {
    let scene = Align::new(
        Alignment::TOP_LEFT,
        SizedBox::new().width(800.).height(100.).child(child),
    );
    let mut runtime = Runtime::new(scene.into()).unwrap();
    let time = Instant::now();
    frame(&mut runtime, time);
    (runtime, time)
}

fn frame(runtime: &mut Runtime, time: Instant) {
    runtime
        .run_frame_at(Constraints::tight(VIEW), time)
        .unwrap();
}

fn event(
    runtime: &mut Runtime,
    time: Instant,
    phase: PointerPhase,
    buttons: u32,
    position: Offset,
    pressure: Option<f64>,
) {
    let sample = PointerSampleMetadata {
        pressure: pressure.and_then(NormalizedPressure::new),
        ..PointerSampleMetadata::EMPTY
    };
    let active = if phase == PointerPhase::Up {
        0
    } else {
        buttons
    };
    let change = matches!(phase, PointerPhase::Down | PointerPhase::Up).then_some(buttons);
    let raw = RawPointerEvent::new(
        1,
        0,
        PointerDeviceKind::Touch,
        active,
        position,
        phase,
        time,
    )
    .with_button(change)
    .with_sample(sample);
    let _ = runtime.handle_raw_pointer_event(raw);
}

#[test]
fn pressure_starts_peaks_updates_through_a_dip_and_releases_once() {
    let log = Calls::default();
    let on_start = record(&log, "start");
    let on_peak = record(&log, "peak");
    let on_update = record(&log, "update");
    let on_end = record(&log, "end");
    let detector = GestureDetector::default()
        .on_force_press_start(move |_| on_start())
        .on_force_press_peak(move |_| on_peak())
        .on_force_press_update(move |_| on_update())
        .on_force_press_end(move |_| on_end());
    let (mut runtime, time) = mount(detector);
    event(&mut runtime, time, PointerPhase::Down, 1, POINT, Some(0.));
    for (index, pressure) in [0.3, 0.5, 0.6, 0.7, 0.2, 0.3, 0.9].into_iter().enumerate() {
        event(
            &mut runtime,
            time + Duration::from_millis(index as u64 + 1),
            PointerPhase::Move,
            1,
            POINT,
            Some(pressure),
        );
        if index == 0 {
            assert!(log.borrow().is_empty());
        }
        if index == 1 {
            assert_eq!(log.borrow().as_slice(), ["start", "update"]);
        }
        if index == 5 {
            assert_eq!(
                log.borrow().as_slice(),
                ["start", "update", "update", "update", "update", "update"]
            );
        }
    }
    event(
        &mut runtime,
        time + Duration::from_millis(8),
        PointerPhase::Up,
        1,
        POINT,
        None,
    );
    assert_eq!(
        log.borrow().as_slice(),
        [
            "start", "update", "update", "update", "update", "update", "peak", "update", "end",
        ]
    );
}

#[test]
fn pressure_cannot_steal_the_gesture_after_a_long_press_or_horizontal_drag_wins() {
    for long_press in [false, true] {
        let log = Calls::default();
        let force = record(&log, "force");
        let detector = GestureDetector::default().on_force_press_start(move |_| force());
        let detector = if long_press {
            detector.on_long_press(record(&log, "hold"))
        } else {
            let drag = record(&log, "drag");
            detector.on_horizontal_drag_start(move |_| drag())
        };
        let (mut runtime, now) = mount(detector);
        event(&mut runtime, now, PointerPhase::Down, 1, POINT, Some(0.));
        event(
            &mut runtime,
            now + Duration::from_millis(16),
            PointerPhase::Move,
            1,
            POINT,
            Some(if long_press { 0.3 / 6. } else { 0.3 }),
        );
        assert!(log.borrow().is_empty());
        let pos = if long_press {
            POINT
        } else {
            POINT + Offset::new(100., 0.)
        };
        if long_press {
            frame(&mut runtime, now + Duration::from_millis(1500));
        } else {
            event(
                &mut runtime,
                now + Duration::from_millis(24),
                PointerPhase::Move,
                1,
                pos,
                None,
            );
        }
        let winner = if long_press { "hold" } else { "drag" };
        assert_eq!(log.borrow().as_slice(), [winner]);
        event(
            &mut runtime,
            now + Duration::from_millis(1520),
            PointerPhase::Move,
            1,
            pos,
            Some(if long_press { 0.5 / 6. } else { 0.5 }),
        );
        event(
            &mut runtime,
            now + Duration::from_millis(1540),
            PointerPhase::Up,
            1,
            pos,
            None,
        );
        assert_eq!(log.borrow().as_slice(), [winner]);
    }
}

#[test]
fn raw_long_press_up_occurs_on_release_for_each_button_not_at_the_deadline() {
    for buttons in [1, 2, 4] {
        let log = Calls::default();
        let callbacks = {
            let mut callbacks = GestureCallbacks::default();
            let up = Rc::new(record(&log, "up"));
            match buttons {
                1 => callbacks.on_long_press_up = Some(up),
                2 => callbacks.secondary.on_long_press_up = Some(up),
                4 => callbacks.tertiary.on_long_press_up = Some(up),
                _ => unreachable!(),
            }
            callbacks
        };
        let detector =
            RawGestureDetector::without_child().gesture(GestureRecognizerFactoryWithHandlers::new(
                move || {
                    ArenaGestureRecognizer::new(LongPressGestureRecognizer::new(callbacks.clone()))
                },
                |_| {},
            ));
        let (mut runtime, now) = mount(detector);
        event(&mut runtime, now, PointerPhase::Down, buttons, POINT, None);
        frame(&mut runtime, now + Duration::from_millis(1500));
        assert!(log.borrow().is_empty(), "{buttons}");
        event(
            &mut runtime,
            now + Duration::from_millis(1501),
            PointerPhase::Up,
            buttons,
            POINT,
            None,
        );
        assert_eq!(log.borrow().as_slice(), ["up"], "{buttons}");
    }
}

#[test]
fn one_detector_keeps_its_primary_and_secondary_holds_separate() {
    let log = Calls::default();
    let detector = GestureDetector::default()
        .on_long_press(record(&log, "primary"))
        .on_secondary_long_press(record(&log, "secondary"));
    let (mut runtime, now) = mount(detector);
    for (ms, buttons, expected) in [(0, 1, "primary"), (1800, 2, "secondary")] {
        let time = now + Duration::from_millis(ms);
        event(&mut runtime, time, PointerPhase::Down, buttons, POINT, None);
        frame(&mut runtime, time + Duration::from_millis(1500));
        event(
            &mut runtime,
            time + Duration::from_millis(1501),
            PointerPhase::Up,
            buttons,
            POINT,
            None,
        );
        assert_eq!(log.take(), [expected]);
    }
}

#[test]
fn competing_raw_hold_and_mounted_tap_follow_each_original_deadline() {
    use incular_widgets::HitTestBehavior;

    for buttons in [1, 2, 4] {
        let log = Calls::default();
        let mut hold = GestureCallbacks::default();
        let hold_callback = Rc::new(record(&log, "hold"));
        match buttons {
            1 => hold.on_long_press = Some(hold_callback),
            2 => hold.secondary.on_long_press = Some(hold_callback),
            4 => hold.tertiary.on_long_press = Some(hold_callback),
            _ => unreachable!(),
        }
        let tap = GestureDetector::default();
        let on_down = record(&log, "down");
        let on_tap = record(&log, "tap");
        let on_cancel = record(&log, "cancel");
        let tap = match buttons {
            1 => tap
                .on_tap_down(move |_| on_down())
                .on_tap(on_tap)
                .on_tap_cancel(on_cancel),
            2 => tap
                .on_secondary_tap_down(move |_| on_down())
                .on_secondary_tap(on_tap)
                .on_secondary_tap_cancel(on_cancel),
            4 => tap
                .on_tertiary_tap_down(move |_| on_down())
                .on_tertiary_tap_up(move |_| on_tap())
                .on_tertiary_tap_cancel(on_cancel),
            _ => unreachable!(),
        };
        let detector = RawGestureDetector::new(tap)
            .behavior(HitTestBehavior::Translucent)
            .gesture(GestureRecognizerFactoryWithHandlers::new(
                move || ArenaGestureRecognizer::new(LongPressGestureRecognizer::new(hold.clone())),
                |_| {},
            ));
        let (mut runtime, base) = mount(detector);
        for (begin, wait, expected) in [
            (0, 50, [0, 0, 0, 0]),
            (200, 100, [1, 1, 0, 0]),
            (450, 500, [1, 1, 0, 1]),
        ] {
            let time = base + Duration::from_millis(begin);
            let deadline = time + Duration::from_millis(wait);
            event(&mut runtime, time, PointerPhase::Down, buttons, POINT, None);
            frame(&mut runtime, deadline);
            let out = Offset::new(400., 300.);
            event(
                &mut runtime,
                deadline,
                PointerPhase::Move,
                buttons,
                out,
                None,
            );
            event(&mut runtime, deadline, PointerPhase::Up, buttons, out, None);
            let entries = log.take();
            let counts = ["down", "cancel", "tap", "hold"]
                .map(|tag| entries.iter().filter(|entry| **entry == tag).count());
            assert_eq!(counts, expected, "{buttons} {wait}ms {entries:?}");
        }
    }
}
