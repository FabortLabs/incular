//! Compare the pinned Flutter standalone arena, including its held sweep.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use incular_core::{DragStartBehavior, Offset, PointerPhase, time::Instant};
use incular_gestures::{
    DoubleTapGestureRecognizer, GestureAction, GestureArenaClient, GestureArenaKey,
    GestureArenaManager, GestureArenaRegistration, GestureCallbacks, GestureDecision,
    GestureDisposition, GestureRecognizer, PointerDeviceKind, PointerGestureRecognizer,
    RawPointerEvent, TapAndDragGestureRecognizer,
};

struct Combined(RefCell<TapAndDragGestureRecognizer>);

impl GestureArenaClient for Combined {
    fn accept_gesture(&self, key: GestureArenaKey) {
        self.0
            .borrow_mut()
            .accept_gesture(key.pointer_id().unwrap());
    }

    fn reject_gesture(&self, key: GestureArenaKey) {
        self.0
            .borrow_mut()
            .reject_gesture(key.pointer_id().unwrap());
    }
}

struct SimpleTap {
    recognizer: RefCell<PointerGestureRecognizer>,
    release: Cell<Option<GestureAction>>,
    tracked: Cell<Option<u64>>,
    winner: Cell<bool>,
    registering: Cell<Option<RawPointerEvent>>,
    trace_registration: RefCell<Option<GestureArenaRegistration>>,
}

impl SimpleTap {
    fn new(callbacks: GestureCallbacks) -> Self {
        Self {
            recognizer: RefCell::new(PointerGestureRecognizer::new(callbacks)),
            release: Cell::new(None),
            tracked: Cell::new(None),
            winner: Cell::new(false),
            registering: Cell::new(None),
            trace_registration: RefCell::new(None),
        }
    }

    fn register(
        self: &Rc<Self>,
        arena: &GestureArenaManager,
        key: GestureArenaKey,
        down: RawPointerEvent,
    ) -> GestureArenaRegistration {
        assert_eq!(down.phase, PointerPhase::Down);
        assert_eq!(key.pointer_id(), Some(down.pointer));
        self.registering.set(Some(down));
        let result = arena.add(key, self.clone());
        self.registering.set(None);
        self.trace_registration.replace(Some(result.clone()));
        result
    }

    fn dispatch_accepted(&self, action: GestureAction) {
        let recognizer = self.recognizer.borrow();
        let registration = self.trace_registration.borrow().clone();
        if let Some(registration) = registration {
            recognizer.dispatch_in_arena(action, &registration);
        } else {
            recognizer.dispatch(action);
        }
    }

    fn route(&self, entry: &GestureArenaRegistration, event: RawPointerEvent) {
        if event.phase == PointerPhase::Down {
            self.tracked.set(Some(event.pointer));
            self.release.set(None);
            self.winner.set(false);
        }
        let decision = self.recognizer.borrow_mut().observe_raw(event);
        match decision {
            GestureDecision::Accept(action) if self.winner.get() => self.dispatch_accepted(action),
            GestureDecision::Accept(action) => self.release.set(Some(action)),
            GestureDecision::Reject | GestureDecision::Cancelled => {
                entry.resolve(GestureDisposition::Rejected);
            }
            GestureDecision::Pending => {}
        }
    }
}

impl GestureArenaClient for SimpleTap {
    fn describe_for_trace(&self, _: GestureArenaKey) -> Option<String> {
        let mut state = self.recognizer.borrow().tap_diagnostics();
        if let Some(event) = self.registering.get() {
            state.buttons = Some(event.buttons);
        }
        Some(state.to_string())
    }

    fn accept_gesture(&self, key: GestureArenaKey) {
        if key.pointer_id() != self.tracked.get() {
            return;
        }
        self.winner.set(true);
        if let Some(action) = self.release.take() {
            self.dispatch_accepted(action);
        } else {
            self.recognizer
                .borrow_mut()
                .accept_tap_on_arena_close(key.pointer_id().unwrap());
        }
    }

    fn reject_gesture(&self, key: GestureArenaKey) {
        if key.pointer_id() == self.tracked.get() {
            self.release.set(None);
            self.recognizer.borrow_mut().reject();
        }
    }
}

#[test]
fn a_held_released_tap_yields_to_an_accepting_competitor_or_wins_after_rejection() {
    #[derive(Default)]
    struct Contestant(Cell<bool>);

    impl GestureArenaClient for Contestant {
        fn accept_gesture(&self, _key: GestureArenaKey) {
            self.0.set(true);
        }

        fn reject_gesture(&self, _key: GestureArenaKey) {}
    }

    for decision in [GestureDisposition::Accepted, GestureDisposition::Rejected] {
        let recognized = Rc::new(Cell::new(0));
        let single = Rc::new(SimpleTap::new(GestureCallbacks {
            on_tap: Some(Rc::new({
                let recognized = recognized.clone();
                move || recognized.set(recognized.get() + 1)
            })),
            ..GestureCallbacks::default()
        }));
        let other = Rc::new(Contestant::default());
        let arena = GestureArenaManager::new();
        let key = GestureArenaKey::pointer(0, 1);
        let single_entry = arena.add(key, single.clone());
        let other_entry = arena.add(key, other.clone());
        arena.hold(key);
        arena.close(key);
        assert_eq!(recognized.get(), 0);
        let now = Instant::now();
        for (phase, point) in [
            (PointerPhase::Down, Offset::new(10., 10.)),
            (PointerPhase::Up, Offset::new(11., 9.)),
        ] {
            single.route(
                &single_entry,
                RawPointerEvent::new(
                    1,
                    0,
                    PointerDeviceKind::Touch,
                    u32::from(phase == PointerPhase::Down),
                    point,
                    phase,
                    now,
                ),
            );
            assert_eq!(recognized.get(), 0);
        }
        arena.sweep(key);
        assert_eq!(recognized.get(), 0, "a held sweep must not emit a tap");
        other_entry.resolve(decision);
        arena.flush_deferred_resolutions();
        assert_eq!(other.0.get(), decision == GestureDisposition::Accepted);
        assert_eq!(
            recognized.get(),
            usize::from(decision == GestureDisposition::Rejected)
        );
    }
}

#[test]
fn the_first_combined_tap_waits_for_the_competing_double_tap_to_release_its_sweep() {
    let trace = Rc::new(RefCell::new(Vec::<String>::new()));
    let log = |label: &'static str| {
        let trace = trace.clone();
        move || trace.borrow_mut().push(label.to_owned())
    };
    let numbered = |label: &'static str| {
        let trace = trace.clone();
        move |count| trace.borrow_mut().push(format!("{label}#{count}"))
    };

    let requested = Rc::new(RefCell::new(Vec::new()));
    let requests = requested.clone();
    let down = numbered("down");
    let up = numbered("up");
    let start = numbered("panstart");
    let update = numbered("panupdate");
    let end = numbered("panend");
    let combined = Rc::new(Combined(RefCell::new(
        TapAndDragGestureRecognizer::pan()
            .drag_start_behavior(DragStartBehavior::Down)
            .eager_victory_on_drag(true)
            .max_consecutive_tap(3)
            .on_tap_down(move |d| down(d.consecutive_tap_count))
            .on_tap_up(move |d| up(d.consecutive_tap_count))
            .on_drag_start(move |d| start(d.consecutive_tap_count))
            .on_drag_update(move |d| update(d.consecutive_tap_count))
            .on_drag_end(move |d| end(d.consecutive_tap_count))
            .on_cancel(log("cancel"))
            .with_external_arena(move |pointer, disposition| {
                requests.borrow_mut().push((pointer, disposition));
                None
            }),
    )));
    let tap_down = log("tapdown");
    let tap_up = log("tapup");
    let single = Rc::new(SimpleTap::new(GestureCallbacks {
        on_tap_down: Some(Rc::new(move |_| tap_down())),
        on_tap_up: Some(Rc::new(move |_| tap_up())),
        on_tap_cancel: Some(Rc::new(log("tapscancel"))),
        ..GestureCallbacks::default()
    }));
    let double_down = log("doubletapdown");
    let double = DoubleTapGestureRecognizer::new()
        .on_double_tap_down(move |_| double_down())
        .on_double_tap(log("doubletapup"))
        .on_double_tap_cancel(log("doubletapcancel"));

    let arena = GestureArenaManager::new();
    let key = GestureArenaKey::pointer(0, 1);
    let time = Instant::now();
    let event = |phase, position| {
        RawPointerEvent::new(
            1,
            0,
            PointerDeviceKind::Touch,
            u32::from(phase == PointerPhase::Down),
            position,
            phase,
            time,
        )
    };
    let down = event(PointerPhase::Down, Offset::new(10., 10.));
    let up = event(PointerPhase::Up, Offset::new(11., 9.));
    let combined_entry = arena.add(key, combined.clone());
    let flush_combined = || {
        for (pointer, disposition) in requested.take() {
            assert_eq!(pointer, 1);
            combined_entry.resolve(disposition);
        }
    };
    combined.0.borrow_mut().add_pointer(down);
    flush_combined();
    let single_entry = arena.add(key, single.clone());
    assert!(double.add_pointer(&arena, key, down));
    arena.close(key);
    arena.flush_deferred_resolutions();

    for event in [down, up] {
        combined.0.borrow_mut().handle_event(event);
        flush_combined();
        single.route(&single_entry, event);
        double.route(key, event);
    }
    arena.sweep(key);
    assert!(
        trace.borrow().is_empty(),
        "the release must not settle a held arena"
    );
    for millis in [299, 300] {
        let now = time + Duration::from_millis(millis);
        combined.0.borrow_mut().poll(now);
        flush_combined();
        let _ = single.recognizer.borrow_mut().poll(now);
        double.advance_to(now);
        arena.flush_deferred_resolutions();
        if millis == 299 {
            assert!(trace.borrow().is_empty());
        }
    }
    assert_eq!(&*trace.borrow(), &["down#1", "up#1"]);
    assert!(double.deadline().is_none());
    assert!(single.release.get().is_none());
}

#[test]
fn a_held_first_arena_does_not_prevent_the_lone_tap_on_a_second_pointer() {
    let count = Rc::new(Cell::new(0));
    let tapped = count.clone();
    let single = Rc::new(SimpleTap::new(GestureCallbacks {
        on_tap: Some(Rc::new(move || tapped.set(tapped.get() + 1))),
        ..GestureCallbacks::default()
    }));
    let double = DoubleTapGestureRecognizer::new()
        .on_double_tap(|| panic!("no second pointer was registered with double tap"));
    let arena = GestureArenaManager::new();
    let first_key = GestureArenaKey::pointer(0, 1);
    let second_key = GestureArenaKey::pointer(0, 2);
    let start = Instant::now();
    let sample = |pointer, millis, phase, x, y| {
        RawPointerEvent::new(
            pointer,
            0,
            PointerDeviceKind::Touch,
            u32::from(matches!(phase, PointerPhase::Down | PointerPhase::Move)),
            Offset::new(x, y),
            phase,
            start + Duration::from_millis(millis),
        )
    };
    let first_down = sample(1, 0, PointerPhase::Down, 10., 10.);
    assert!(double.add_pointer(&arena, first_key, first_down));
    let first_tap = arena.add(first_key, single.clone());
    arena.close(first_key);
    arena.flush_deferred_resolutions();
    for event in [first_down, sample(1, 0, PointerPhase::Up, 11., 9.)] {
        double.route(first_key, event);
        single.route(&first_tap, event);
    }
    arena.sweep(first_key);
    assert_eq!(count.get(), 0);

    let second_tap = arena.add(second_key, single.clone());
    arena.close(second_key);
    single.route(&second_tap, sample(2, 100, PointerPhase::Down, 12., 12.));
    arena.flush_deferred_resolutions();
    single.route(&second_tap, sample(2, 100, PointerPhase::Move, 12., 12.));
    single.route(&second_tap, sample(2, 100, PointerPhase::Up, 13., 11.));
    assert_eq!(count.get(), 1);
    arena.sweep(second_key);

    double.advance_to(start + Duration::from_millis(400));
    arena.flush_deferred_resolutions();
    assert_eq!(count.get(), 1);
    assert!(double.deadline().is_none());
}

#[test]
fn two_downs_before_a_deferred_award_only_schedule_the_first_taps_deadline() {
    let trace = Rc::new(RefCell::new(Vec::new()));
    let record = |label| {
        let trace = trace.clone();
        Rc::new(move || trace.borrow_mut().push(label))
    };
    let down = record("down");
    let up = record("up");
    let tap = Rc::new(SimpleTap::new(GestureCallbacks {
        on_tap_down: Some(Rc::new(move |_| down())),
        on_tap_up: Some(Rc::new(move |_| up())),
        on_tap: Some(record("tap")),
        on_tap_cancel: Some(record("cancel")),
        ..GestureCallbacks::default()
    }));
    let arena = GestureArenaManager::new();
    let key = GestureArenaKey::pointer(0, 1);
    let entry = arena.add(key, tap.clone());
    let start = Instant::now();
    let event = |pointer, phase, x, y, ms| {
        RawPointerEvent::new(
            pointer,
            0,
            PointerDeviceKind::Touch,
            u32::from(phase == PointerPhase::Down),
            Offset::new(x, y),
            phase,
            start + Duration::from_millis(ms),
        )
    };
    tap.route(&entry, event(1, PointerPhase::Down, 10., 10., 0));
    arena.close(key);
    // The second contact reaches the recognizer before the first arena's
    // deferred award. It cannot become the primary press or arm a deadline.
    assert!(matches!(
        tap.recognizer
            .borrow_mut()
            .observe_raw(event(2, PointerPhase::Down, 30., 30., 1)),
        GestureDecision::Reject
    ));
    assert!(tap.recognizer.borrow().has_pending_deadline());
    assert!(trace.borrow().is_empty());
    tap.route(&entry, event(1, PointerPhase::Up, 11., 9., 2));
    arena.sweep(key);
    arena.flush_deferred_resolutions();
    assert_eq!(*trace.borrow(), ["down", "up", "tap"]);
    trace.borrow_mut().clear();

    let mut recognizer = tap.recognizer.borrow_mut();
    assert!(!recognizer.has_pending_deadline());
    assert!(matches!(
        recognizer.poll(start + Duration::from_millis(202)),
        GestureDecision::Pending
    ));
    assert!(trace.borrow().is_empty());
    assert!(matches!(
        recognizer.observe_raw(event(2, PointerPhase::Up, 31., 29., 203)),
        GestureDecision::Reject
    ));
    assert!(trace.borrow().is_empty());
}

#[test]
fn arena_and_tap_callback_traces_are_independent_and_keep_routing_order() {
    use incular_gestures::{
        GestureArenaTracePhase as Phase, GestureArenaWinCause, TapCallbackKind,
        TapCallbackTraceHandler, set_tap_callback_trace_handler,
    };

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Trace {
        Arena(Phase),
        Tap(TapCallbackKind),
    }

    struct RestoreTrace(Option<TapCallbackTraceHandler>);
    impl Drop for RestoreTrace {
        fn drop(&mut self) {
            set_tap_callback_trace_handler(self.0.take());
        }
    }

    for (arena_trace, callback_trace) in
        [(true, false), (false, true), (true, true), (false, false)]
    {
        let log = Rc::new(RefCell::new(Vec::new()));
        let arena = GestureArenaManager::new();
        let key = GestureArenaKey::pointer(0, 1);
        if arena_trace {
            let log = log.clone();
            arena.set_trace_handler(Some(Rc::new(move |event| {
                assert_eq!(event.key, key);
                log.borrow_mut().push(Trace::Arena(event.phase));
            })));
        }
        let trace = callback_trace.then(|| {
            let log = log.clone();
            Rc::new(move |kind| log.borrow_mut().push(Trace::Tap(kind))) as TapCallbackTraceHandler
        });
        let _trace = RestoreTrace(set_tap_callback_trace_handler(trace));
        let invoked = Rc::new(RefCell::new(Vec::new()));
        let down = Offset::new(10., 10.);
        let up = Offset::new(12., 8.);
        let tap = Rc::new(SimpleTap::new(GestureCallbacks {
            on_tap_down: Some(Rc::new({
                let invoked = invoked.clone();
                move |details| {
                    assert_eq!(details.global_position, down);
                    invoked.borrow_mut().push(TapCallbackKind::Down);
                }
            })),
            on_tap_up: Some(Rc::new({
                let invoked = invoked.clone();
                move |details| {
                    assert_eq!(details.global_position, up);
                    invoked.borrow_mut().push(TapCallbackKind::Up);
                }
            })),
            on_tap: Some(Rc::new({
                let invoked = invoked.clone();
                move || invoked.borrow_mut().push(TapCallbackKind::Tap)
            })),
            ..GestureCallbacks::default()
        }));
        assert!(log.borrow().is_empty());

        let entry = arena.add(key, tap.clone());
        let mut expected = Vec::new();
        if arena_trace {
            expected.extend([
                Trace::Arena(Phase::Opened),
                Trace::Arena(Phase::Added { member: 1 }),
            ]);
        }
        assert_eq!(*log.borrow(), expected);
        arena.close(key);
        if arena_trace {
            expected.push(Trace::Arena(Phase::Closed { members: 1 }));
        }
        assert_eq!(*log.borrow(), expected);

        let start = Instant::now();
        tap.route(
            &entry,
            RawPointerEvent::new(
                1,
                0,
                PointerDeviceKind::Touch,
                1,
                down,
                PointerPhase::Down,
                start,
            ),
        );
        tap.route(
            &entry,
            RawPointerEvent::new(
                1,
                0,
                PointerDeviceKind::Touch,
                0,
                up,
                PointerPhase::Up,
                start + Duration::from_millis(10),
            ),
        );
        assert_eq!(
            *log.borrow(),
            expected,
            "no arena result while routing input"
        );
        assert!(invoked.borrow().is_empty());

        arena.sweep(key);
        if arena_trace {
            expected.extend([
                Trace::Arena(Phase::Swept { members: 1 }),
                Trace::Arena(Phase::Winner {
                    member: 1,
                    cause: GestureArenaWinCause::Sweep,
                }),
            ]);
        }
        let callbacks = [
            TapCallbackKind::Down,
            TapCallbackKind::Up,
            TapCallbackKind::Tap,
        ];
        if callback_trace {
            expected.extend(callbacks.map(Trace::Tap));
        }
        assert_eq!(*log.borrow(), expected);
        assert_eq!(&*invoked.borrow(), &callbacks);
        arena.flush_deferred_resolutions();
        drop(tap);
        assert_eq!(*log.borrow(), expected);
    }
}

#[test]
fn arena_console_reports_the_live_tap_description_in_the_original_trace() {
    let arena = GestureArenaManager::new();
    let key = GestureArenaKey::pointer(0, 1);
    let lines = Rc::new(RefCell::new(Vec::new()));
    arena.set_console_handler(Some(Rc::new({
        let lines = lines.clone();
        move |line| lines.borrow_mut().push(line.to_owned())
    })));
    let calls = Rc::new(Cell::new(0));
    let tap = Rc::new(SimpleTap::new(GestureCallbacks {
        on_tap_down: Some(Rc::new(|_| {})),
        on_tap_up: Some(Rc::new(|_| {})),
        on_tap: Some(Rc::new({
            let calls = calls.clone();
            move || calls.set(calls.get() + 1)
        })),
        on_tap_cancel: Some(Rc::new(|| {})),
        ..GestureCallbacks::default()
    }));
    assert!(lines.borrow().is_empty());

    let at = Instant::now();
    let down = RawPointerEvent::new(
        1,
        0,
        PointerDeviceKind::Touch,
        1,
        Offset::new(10., 10.),
        PointerPhase::Down,
        at,
    );
    let registration = tap.register(&arena, key, down);
    assert_eq!(
        lines.take(),
        [
            "Gesture arena 1    ❙ ★ Opening new gesture arena.",
            "Gesture arena 1    ❙ Adding: TapGestureRecognizer#00001(state: ready, button: 1)",
        ]
    );
    arena.close(key);
    assert_eq!(
        lines.take(),
        ["Gesture arena 1    ❙ Closing with 1 member."]
    );

    tap.route(&registration, down);
    assert!(lines.borrow().is_empty());
    tap.route(
        &registration,
        RawPointerEvent::new(
            1,
            0,
            PointerDeviceKind::Touch,
            0,
            Offset::new(12., 8.),
            PointerPhase::Up,
            at + Duration::from_millis(10),
        ),
    );
    assert!(lines.borrow().is_empty());
    assert_eq!(calls.get(), 0);

    arena.sweep(key);
    assert_eq!(
        lines.take(),
        [
            "Gesture arena 1    ❙ Sweeping with 1 member.",
            "Gesture arena 1    ❙ Winner: TapGestureRecognizer#00001(state: ready, finalPosition: Offset(12.0, 8.0), button: 1)",
        ]
    );
    assert_eq!(calls.get(), 1);
    arena.flush_deferred_resolutions();
    drop(tap);
    assert!(lines.borrow().is_empty());
}

#[test]
fn recognizer_console_logs_actual_callback_stages_with_or_without_the_arena_console() {
    use incular_gestures::GestureArenaConsoleHandler;

    for with_arena_console in [false, true] {
        let arena = GestureArenaManager::new();
        let key = GestureArenaKey::pointer(0, 1);
        let lines = Rc::new(RefCell::new(Vec::<String>::new()));
        let handler: GestureArenaConsoleHandler = Rc::new({
            let lines = lines.clone();
            move |line| lines.borrow_mut().push(line.to_owned())
        });
        arena.set_recognizer_console_handler(Some(handler.clone()));
        if with_arena_console {
            arena.set_console_handler(Some(handler));
        }
        let invoked = Rc::new(RefCell::new(Vec::new()));
        let recorder = |label| {
            let invoked = invoked.clone();
            let lines = lines.clone();
            move || {
                invoked
                    .borrow_mut()
                    .push((label, lines.borrow().last().cloned()))
            }
        };
        let down_callback = recorder("down");
        let up_callback = recorder("up");
        let tap = Rc::new(SimpleTap::new(GestureCallbacks {
            on_tap_down: Some(Rc::new(move |_| down_callback())),
            on_tap_up: Some(Rc::new(move |_| up_callback())),
            on_tap: Some(Rc::new(recorder("tap"))),
            on_tap_cancel: Some(Rc::new(recorder("cancel"))),
            ..GestureCallbacks::default()
        }));
        assert!(lines.borrow().is_empty());
        let now = Instant::now();
        let down = RawPointerEvent::new(
            1,
            0,
            PointerDeviceKind::Touch,
            1,
            Offset::new(10., 10.),
            PointerPhase::Down,
            now,
        );
        let entry = tap.register(&arena, key, down);
        let expected_opened: &[&str] = if with_arena_console {
            &[
                "Gesture arena 1    ❙ ★ Opening new gesture arena.",
                "Gesture arena 1    ❙ Adding: TapGestureRecognizer#00001(state: ready, button: 1)",
            ]
        } else {
            &[]
        };
        assert_eq!(lines.take(), expected_opened);
        arena.close(key);
        let expected_closed: &[&str] = if with_arena_console {
            &["Gesture arena 1    ❙ Closing with 1 member."]
        } else {
            &[]
        };
        assert_eq!(lines.take(), expected_closed);
        tap.route(&entry, down);
        assert!(lines.borrow().is_empty());
        tap.route(
            &entry,
            RawPointerEvent::new(
                1,
                0,
                PointerDeviceKind::Touch,
                0,
                Offset::new(12., 8.),
                PointerPhase::Up,
                now + Duration::from_millis(10),
            ),
        );
        assert!(lines.borrow().is_empty());
        assert!(invoked.borrow().is_empty());

        arena.sweep(key);
        let mut expected = Vec::new();
        if with_arena_console {
            expected.extend([
                "Gesture arena 1    ❙ Sweeping with 1 member.".to_owned(),
                "Gesture arena 1    ❙ Winner: TapGestureRecognizer#00001(state: ready, finalPosition: Offset(12.0, 8.0), button: 1)".to_owned(),
            ]);
        }
        let indent = if with_arena_console {
            "                   ❙ "
        } else {
            ""
        };
        let callback_lines = [
            format!(
                "{indent}TapGestureRecognizer#00001(state: ready, finalPosition: Offset(12.0, 8.0), button: 1) calling onTapDown callback."
            ),
            format!(
                "{indent}TapGestureRecognizer#00001(state: ready, won arena, finalPosition: Offset(12.0, 8.0), button: 1, sent tap down) calling onTapUp callback."
            ),
            format!(
                "{indent}TapGestureRecognizer#00001(state: ready, won arena, finalPosition: Offset(12.0, 8.0), button: 1, sent tap down) calling onTap callback."
            ),
        ];
        expected.extend(callback_lines.iter().cloned());
        assert_eq!(lines.take(), expected);
        assert_eq!(
            invoked.take(),
            ["down", "up", "tap"]
                .into_iter()
                .zip(callback_lines.map(Some))
                .collect::<Vec<_>>()
        );
        arena.flush_deferred_resolutions();
        drop(tap);
        assert!(lines.borrow().is_empty());
    }
}
