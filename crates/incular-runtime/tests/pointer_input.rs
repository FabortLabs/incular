use incular_config::{Constraints, RuntimeEnvironment};
use incular_core::{
    InputEvent, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase,
    SECONDARY_POINTER_BUTTON, Size,
};
use incular_platform::{
    CursorGrabMode, NativeOperationCompletion, PlatformEvent, PlatformOperationError, WindowEvent,
    WindowOperation, WindowOptions,
};
use incular_runtime::{Application, NativeOperationCompletionStatus, NativeWindowCommand};
use incular_widgets::internal::ActionSurface;
use incular_widgets::{
    Color, ListView, Listener, MouseCursor, MouseRegion, ScrollController, Widget,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Instant,
};

fn app(root: Widget) -> Application {
    let retained = root.clone();
    let mut application = Application::new_with_options(
        WindowOptions {
            initial_logical_size: Size::new(100., 40.),
            ..WindowOptions::new("pointer test")
        },
        move |_| retained.clone(),
    )
    .expect("application");
    let id = application.primary_window();
    let _ = application.take_native_window_commands();
    application
        .run_window_frame_at(id, Constraints::tight(Size::new(100., 40.)), Instant::now())
        .expect("initial frame");
    let _ = application.take_native_window_commands();
    application
}

fn pointer(
    application: &mut Application,
    phase: PointerPhase,
    buttons: u32,
    button: Option<u32>,
    position: Offset,
) {
    pointer_of(
        application,
        PointerDeviceKind::Mouse,
        phase,
        buttons,
        button,
        position,
    );
}

/// A touch contact: Flutter's default `ScrollBehavior.dragDevices` drag
/// scroll views with touch, not with a mouse.
fn touch(
    application: &mut Application,
    phase: PointerPhase,
    buttons: u32,
    button: Option<u32>,
    position: Offset,
) {
    pointer_of(
        application,
        PointerDeviceKind::Touch,
        phase,
        buttons,
        button,
        position,
    );
}

/// A fast upward touch drag released while still moving, so the release
/// flings toward the end of a scrollable.
///
/// The velocity tracker stamps samples with the wall clock when they are
/// handled, and its degree-2 least-squares fit reads an uneven burst
/// (several moves at once, then a pause) as a hard deceleration. Under
/// scheduler load that fit can even flip the release velocity's sign.
/// Each position is therefore derived from the elapsed wall time, which
/// keeps every sample on one constant-velocity line however long the
/// sleeps actually take. A late wake-up only spaces the samples further
/// apart; the release still waits for a move past the touch slop. The
/// pointer is captured by the drag, so it may keep moving above the
/// window's top edge.
fn touch_fling_up(application: &mut Application) {
    use std::time::Duration;
    const START: f32 = 39.;
    // The 18 px touch slop must be crossed by a move, not by the release.
    const SLOP_CROSSED: f32 = START - 19.;
    // Release after enough travel past the slop for a stable fit.
    const RELEASE: f32 = -40.;
    // 2 px/ms: 2000 px/s, inside the fling velocity limits.
    const PIXELS_PER_MILLISECOND: f32 = 2.;
    const SAMPLE_INTERVAL: Duration = Duration::from_millis(2);
    let started = Instant::now();
    let position = || {
        let elapsed = started.elapsed().as_secs_f32() * 1000.;
        Offset::new(50., START - PIXELS_PER_MILLISECOND * elapsed)
    };
    touch(
        application,
        PointerPhase::Down,
        PRIMARY_POINTER_BUTTON,
        Some(PRIMARY_POINTER_BUTTON),
        Offset::new(50., START),
    );
    let mut dragging = false;
    loop {
        std::thread::sleep(SAMPLE_INTERVAL);
        let point = position();
        if dragging && point.y <= RELEASE {
            touch(
                application,
                PointerPhase::Up,
                0,
                Some(PRIMARY_POINTER_BUTTON),
                point,
            );
            return;
        }
        touch(
            application,
            PointerPhase::Move,
            PRIMARY_POINTER_BUTTON,
            None,
            point,
        );
        dragging |= point.y <= SLOP_CROSSED;
    }
}

fn pointer_of(
    application: &mut Application,
    kind: PointerDeviceKind,
    phase: PointerPhase,
    buttons: u32,
    button: Option<u32>,
    position: Offset,
) {
    let id = application.primary_window();
    application.handle_window_event(WindowEvent::platform(
        id,
        PlatformEvent::Input(InputEvent::PointerWithMetadata {
            pointer: 0,
            device: 11,
            kind,
            buttons,
            button,
            sample: incular_core::PointerSampleMetadata::default(),
            phase,
            position,
        }),
    ));
}

#[test]
fn secondary_click_never_activates_an_ordinary_button() {
    let hits = Rc::new(Cell::new(0));
    let button = ActionSurface::new("ordinary")
        .size(Size::new(100., 40.))
        .on_press({
            let hits = hits.clone();
            move || hits.set(hits.get() + 1)
        });
    let mut application = app(incular_widgets::Directionality::new(
        incular_widgets::TextDirection::Ltr,
        button,
    )
    .into());
    let point = Offset::new(20., 20.);

    pointer(
        &mut application,
        PointerPhase::Down,
        SECONDARY_POINTER_BUTTON,
        Some(SECONDARY_POINTER_BUTTON),
        point,
    );
    pointer(
        &mut application,
        PointerPhase::Up,
        0,
        Some(SECONDARY_POINTER_BUTTON),
        point,
    );
    assert_eq!(hits.get(), 0);

    pointer(
        &mut application,
        PointerPhase::Down,
        PRIMARY_POINTER_BUTTON,
        Some(PRIMARY_POINTER_BUTTON),
        point,
    );
    pointer(
        &mut application,
        PointerPhase::Up,
        0,
        Some(PRIMARY_POINTER_BUTTON),
        point,
    );
    assert_eq!(hits.get(), 1);
}

#[test]
fn secondary_chord_does_not_restart_or_finish_primary_press() {
    let hits = Rc::new(Cell::new(0));
    let button = ActionSurface::new("ordinary")
        .size(Size::new(100., 40.))
        .on_press({
            let hits = hits.clone();
            move || hits.set(hits.get() + 1)
        });
    let mut application = app(incular_widgets::Directionality::new(
        incular_widgets::TextDirection::Ltr,
        button,
    )
    .into());
    let point = Offset::new(20., 20.);

    pointer(
        &mut application,
        PointerPhase::Down,
        PRIMARY_POINTER_BUTTON,
        Some(PRIMARY_POINTER_BUTTON),
        point,
    );
    pointer(
        &mut application,
        PointerPhase::Down,
        PRIMARY_POINTER_BUTTON | SECONDARY_POINTER_BUTTON,
        Some(SECONDARY_POINTER_BUTTON),
        point,
    );
    pointer(
        &mut application,
        PointerPhase::Move,
        PRIMARY_POINTER_BUTTON | SECONDARY_POINTER_BUTTON,
        None,
        Offset::new(30., 20.),
    );
    pointer(
        &mut application,
        PointerPhase::Up,
        PRIMARY_POINTER_BUTTON,
        Some(SECONDARY_POINTER_BUTTON),
        Offset::new(30., 20.),
    );
    assert_eq!(
        hits.get(),
        0,
        "secondary release cannot complete the primary press"
    );
    pointer(
        &mut application,
        PointerPhase::Up,
        0,
        Some(PRIMARY_POINTER_BUTTON),
        Offset::new(30., 20.),
    );
    assert_eq!(hits.get(), 1);
}

#[test]
fn raw_listener_receives_changed_secondary_button_and_full_chord() {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let listener =
        Listener::new(Widget::box_(Size::new(100., 40.), Color::WHITE)).on_pointer_down({
            let seen = seen.clone();
            move |event| seen.borrow_mut().push((event.buttons, event.button))
        });
    let mut application = app(listener.into());

    pointer(
        &mut application,
        PointerPhase::Down,
        PRIMARY_POINTER_BUTTON,
        Some(PRIMARY_POINTER_BUTTON),
        Offset::new(10., 10.),
    );
    pointer(
        &mut application,
        PointerPhase::Down,
        PRIMARY_POINTER_BUTTON | SECONDARY_POINTER_BUTTON,
        Some(SECONDARY_POINTER_BUTTON),
        Offset::new(10., 10.),
    );
    assert_eq!(
        &*seen.borrow(),
        &[
            (PRIMARY_POINTER_BUTTON, Some(PRIMARY_POINTER_BUTTON)),
            (
                PRIMARY_POINTER_BUTTON | SECONDARY_POINTER_BUTTON,
                Some(SECONDARY_POINTER_BUTTON)
            ),
        ]
    );
}

#[test]
fn cursor_enter_move_exit_resolves_and_clears_effective_cursor() {
    let mut application = app(
        MouseRegion::new(Widget::box_(Size::new(100., 40.), Color::WHITE))
            .cursor(MouseCursor::Click)
            .into(),
    );
    let id = application.primary_window();
    assert_eq!(
        application.window_mouse_cursor(id),
        Some(MouseCursor::Basic)
    );

    pointer(&mut application, PointerPhase::Enter, 0, None, Offset::ZERO);
    assert_eq!(
        application.window_mouse_cursor(id),
        Some(MouseCursor::Basic)
    );
    pointer(
        &mut application,
        PointerPhase::Move,
        0,
        None,
        Offset::new(10., 10.),
    );
    assert_eq!(
        application.window_mouse_cursor(id),
        Some(MouseCursor::Click)
    );
    pointer(
        &mut application,
        PointerPhase::Exit,
        0,
        None,
        Offset::new(10., 10.),
    );
    assert_eq!(
        application.window_mouse_cursor(id),
        Some(MouseCursor::Basic)
    );
}

#[test]
fn cursor_grab_uses_result_bearing_native_operation_contract() {
    let mut application = app(Widget::box_(Size::new(100., 40.), Color::WHITE));
    let id = application.primary_window();
    let handle = application.window_handle(id).expect("window handle");
    let mut request = handle
        .set_cursor_grab(CursorGrabMode::Locked)
        .expect("enqueue cursor lock");
    let command = application
        .take_native_window_commands()
        .into_iter()
        .find_map(|command| match command {
            NativeWindowCommand::Operate(command)
                if command.operation == WindowOperation::SetCursorGrab(CursorGrabMode::Locked) =>
            {
                Some(command)
            }
            _ => None,
        })
        .expect("cursor lock native command");
    assert_eq!(command.request_id, Some(request.id()));
    assert_eq!(
        application.complete_native_operation(NativeOperationCompletion::new(
            id,
            request.id(),
            Err(PlatformOperationError::unsupported()),
        )),
        NativeOperationCompletionStatus::Completed
    );
    assert_eq!(
        request
            .try_result()
            .map(|result| result.map_err(|error| error.kind())),
        Some(Err(
            incular_platform::PlatformOperationErrorKind::Unsupported
        ))
    );
}

#[test]
fn touch_fling_pumps_through_production_frames() {
    // End to end through the production frame path: a fast touch release
    // transfers into a fling tenure, and explicit frame clocks pump it
    // from the drag-end offset to the edge, closing with exactly one
    // End. Wall-clock input times make exact offsets approximate, so
    // this asserts direction, settling, and bracket accounting — exact
    // steps are pinned deterministically at the tree level.
    use std::time::Duration;
    let controller = ScrollController::new();
    let rows: Vec<Widget> = (0..5)
        .map(|_| Widget::box_(Size::new(100., 40.), Color::WHITE))
        .collect();
    let mut application = app(ListView::new(rows).controller(controller.clone()).into());
    let id = application.primary_window();
    let constraints = Constraints::tight(Size::new(100., 40.));
    let ends = Rc::new(Cell::new(0usize));
    let counted = ends.clone();
    let _subscription = controller.add_listener(move |notification| {
        if notification.kind == incular_scroll::ScrollNotificationType::End {
            counted.set(counted.get() + 1);
        }
        false
    });
    touch_fling_up(&mut application);
    let released = controller.offset();
    assert!(released > 0., "drag moved before release");
    // Demand-driven, never a fixed loop: an unconditional fixed loop
    // would keep pumping after lost scheduling and hide the defect, so
    // this loop runs only while the host reports demand (bounded
    // against a stuck scheduler). Every demanded frame must advance
    // the fling until the edge, and settlement must stop demand.
    assert!(application.frame_requested(id), "release schedules frames");
    let mut now = Instant::now();
    let mut frames = 0usize;
    let mut previous = released;
    while application.frame_requested(id) {
        assert!(frames < 600, "fling settles");
        now += Duration::from_millis(16);
        application
            .run_window_frame_at(id, constraints, now)
            .expect("frame pumps fling");
        frames += 1;
        let current = controller.offset();
        assert!(
            current >= previous,
            "demanded frames never regress: frame {frames}, released {released}, \
             previous {previous}, current {current}, max {}",
            controller.max_offset()
        );
        // Flutter's ticker starts the ballistic clock at the first frame after
        // the release, so that frame only arms the simulation.
        assert!(
            frames == 1 || current > previous || current == controller.max_offset(),
            "demanded frames advance until the edge"
        );
        previous = current;
    }
    assert!(frames > 0, "the fling owned the clock");
    assert_eq!(controller.offset(), controller.max_offset());
    assert_eq!(ends.get(), 1, "one bracket from press to settle");
    assert!(controller.begin_activity());
    assert!(controller.end_activity());
}

#[test]
fn touch_fling_interruption_stops_demand() {
    // A fresh drag mid-fling drives under the old tenure until the
    // next pump sees the mismatch and closes it; the slow release
    // keeps no driver, so demand stops after the drain.
    use std::time::Duration;
    let controller = ScrollController::new();
    let rows: Vec<Widget> = (0..5)
        .map(|_| Widget::box_(Size::new(100., 40.), Color::WHITE))
        .collect();
    let mut application = app(ListView::new(rows).controller(controller.clone()).into());
    let id = application.primary_window();
    let constraints = Constraints::tight(Size::new(100., 40.));
    let ends = Rc::new(Cell::new(0usize));
    let counted = ends.clone();
    let _subscription = controller.add_listener(move |notification| {
        if notification.kind == incular_scroll::ScrollNotificationType::End {
            counted.set(counted.get() + 1);
        }
        false
    });
    touch_fling_up(&mut application);
    let released = controller.offset();
    assert!(released > 0., "drag moved before release");
    // The first frame after the release arms the ballistic clock (Flutter's
    // ticker starts there); the next one moves.
    let mut now = Instant::now() + Duration::from_millis(16);
    application
        .run_window_frame_at(id, constraints, now)
        .expect("arming fling frame");
    now += Duration::from_millis(16);
    application
        .run_window_frame_at(id, constraints, now)
        .expect("first fling frame");
    let flung = controller.offset();
    assert!(flung > released, "fling advanced before takeover");
    // Flutter `Scrollable._handleDragDown` -> `ScrollPosition.hold`: a pointer
    // going down on a flinging viewport stops it where it is and closes its
    // tenure with End; nothing resumes it.
    touch(
        &mut application,
        PointerPhase::Down,
        PRIMARY_POINTER_BUTTON,
        Some(PRIMARY_POINTER_BUTTON),
        Offset::new(50., 30.),
    );
    assert_eq!(controller.offset(), flung, "hold stops the fling in place");
    assert_eq!(ends.get(), 1, "the held fling closes with End");
    touch(
        &mut application,
        PointerPhase::Up,
        0,
        Some(PRIMARY_POINTER_BUTTON),
        Offset::new(50., 30.),
    );
    let mut frames = 0usize;
    while application.frame_requested(id) {
        assert!(frames < 600, "demand drains");
        now += Duration::from_millis(16);
        application
            .run_window_frame_at(id, constraints, now)
            .expect("drain");
        frames += 1;
    }
    assert_eq!(controller.offset(), flung, "no driver resumes");
    // The list's drag recognizer is the arena's sole member, so Flutter
    // 3.41.7 accepts it right after the press (gestures/arena.dart:254-255
    // `_resolveByDefault`) and `_checkDrag` reports `onStart`
    // (gestures/monodrag.dart:796-815): `Scrollable._handleDragStart` turns
    // the hold into a drag (ScrollStart). The release then ends that drag
    // with zero velocity (monodrag.dart:763-764 `_checkEnd`), which goes
    // ballistic to idle and closes it with a second End.
    assert_eq!(
        ends.get(),
        2,
        "the sole drag opens a zero-motion bracket at the press and closes it on release"
    );
    assert!(!application.frame_requested(id));
    assert!(controller.begin_activity());
    assert!(controller.end_activity());
}

#[test]
fn touch_fling_reduced_motion_settles_without_demand() {
    // Reduced motion settles the transferred tenure in place on the
    // next frame: zero travel, one End, and no retained driver — so no
    // further demand.
    use std::time::Duration;
    let controller = ScrollController::new();
    let rows: Vec<Widget> = (0..5)
        .map(|_| Widget::box_(Size::new(100., 40.), Color::WHITE))
        .collect();
    let mut application = app(ListView::new(rows).controller(controller.clone()).into());
    let id = application.primary_window();
    let constraints = Constraints::tight(Size::new(100., 40.));
    let ends = Rc::new(Cell::new(0usize));
    let counted = ends.clone();
    let _subscription = controller.add_listener(move |notification| {
        if notification.kind == incular_scroll::ScrollNotificationType::End {
            counted.set(counted.get() + 1);
        }
        false
    });
    touch_fling_up(&mut application);
    let released = controller.offset();
    assert!(released > 0., "drag moved before release");
    // Flip only the motion preference, preserving the window's live
    // metric-derived fields so no unrelated rebuild churn follows.
    application.set_window_environment(
        id,
        RuntimeEnvironment {
            viewport: Size::new(100., 40.),
            physical_width: 100,
            physical_height: 40,
            scale_factor: 1.0,
            reduced_motion: true,
            ..RuntimeEnvironment::default()
        },
    );
    let now = Instant::now() + Duration::from_millis(16);
    application
        .run_window_frame_at(id, constraints, now)
        .expect("reduced-motion frame");
    assert_eq!(controller.offset(), released, "settles in place");
    assert_eq!(ends.get(), 1);
    // The overlay scrollbar's own fade-out (Flutter's RawScrollbar timer)
    // may still request frames; the fling driver must not, so the demand
    // drains without moving the content again.
    let mut now = now;
    let mut frames = 0usize;
    while application.frame_requested(id) {
        assert!(frames < 600, "no driver retained, demand drains");
        now += Duration::from_millis(16);
        application
            .run_window_frame_at(id, constraints, now)
            .expect("drain");
        frames += 1;
    }
    assert_eq!(controller.offset(), released, "nothing resumed the fling");
    assert_eq!(ends.get(), 1);
}

#[test]
fn touch_fling_keeps_going_when_only_motion_is_reduced() {
    // iOS reports Reduce Motion apart from disabled animations. Flutter's
    // scrolling looks at neither, and UIKit's lists still fling.
    use std::time::Duration;
    let controller = ScrollController::new();
    let rows: Vec<Widget> = (0..5)
        .map(|_| Widget::box_(Size::new(100., 40.), Color::WHITE))
        .collect();
    let mut application = app(ListView::new(rows).controller(controller.clone()).into());
    let id = application.primary_window();
    touch_fling_up(&mut application);
    let released = controller.offset();
    application.set_window_environment(
        id,
        RuntimeEnvironment {
            viewport: Size::new(100., 40.),
            physical_width: 100,
            physical_height: 40,
            scale_factor: 1.0,
            reduced_motion: true,
            disable_animations: Some(false),
            ..RuntimeEnvironment::default()
        },
    );
    let mut now = Instant::now() + Duration::from_millis(16);
    frame(&mut application, &mut now);
    frame(&mut application, &mut now);
    assert!(controller.offset() > released, "the fling goes on");
}

fn frame(application: &mut Application, now: &mut Instant) {
    let id = application.primary_window();
    *now += std::time::Duration::from_millis(16);
    application
        .run_window_frame_at(id, Constraints::tight(Size::new(100., 40.)), *now)
        .expect("frame");
}

#[test]
fn mouse_regions_follow_content_scrolled_under_a_still_pointer() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let hovers = Rc::new(Cell::new(0usize));
    let controller = ScrollController::new();
    let rows: Vec<Widget> = (0..5)
        .map(|row| {
            MouseRegion::new(Widget::box_(Size::new(100., 40.), Color::WHITE))
                .on_enter({
                    let log = log.clone();
                    move |_| log.borrow_mut().push(("enter", row))
                })
                .on_exit({
                    let log = log.clone();
                    move |_| log.borrow_mut().push(("exit", row))
                })
                .on_hover({
                    let hovers = hovers.clone();
                    move |_| hovers.set(hovers.get() + 1)
                })
                .into()
        })
        .collect();
    let mut application = app(ListView::new(rows).controller(controller.clone()).into());
    let mut now = Instant::now();
    pointer(
        &mut application,
        PointerPhase::Move,
        0,
        None,
        Offset::new(50., 20.),
    );
    assert_eq!(*log.borrow(), [("enter", 0)]);
    assert_eq!(hovers.get(), 1);

    // A programmatic scroll moves row 1 under the pointer without any
    // pointer event; the next frame's layout re-evaluates hover.
    assert!(controller.jump_to(40.));
    frame(&mut application, &mut now);
    assert_eq!(*log.borrow(), [("enter", 0), ("exit", 0), ("enter", 1)]);
    assert_eq!(hovers.get(), 1, "a refresh sends no hover event");

    // Nothing moved: further frames leave hover alone.
    frame(&mut application, &mut now);
    assert_eq!(log.borrow().len(), 3);

    // A wheel scroll carries no pointer move either.
    let id = application.primary_window();
    application.handle_window_event(WindowEvent::platform(
        id,
        PlatformEvent::Input(InputEvent::Scroll {
            delta: Offset::new(0., 40.),
        }),
    ));
    frame(&mut application, &mut now);
    assert_eq!(controller.offset(), 80.);
    assert_eq!(
        *log.borrow(),
        [
            ("enter", 0),
            ("exit", 0),
            ("enter", 1),
            ("exit", 1),
            ("enter", 2)
        ]
    );

    // Once the pointer leaves the window, scrolling changes nothing.
    pointer(
        &mut application,
        PointerPhase::Exit,
        0,
        None,
        Offset::new(50., 20.),
    );
    assert!(controller.jump_to(0.));
    frame(&mut application, &mut now);
    assert_eq!(log.borrow().last(), Some(&("exit", 2)));
    assert_eq!(log.borrow().len(), 6);
}

#[test]
fn button_hover_follows_content_scrolled_under_a_still_pointer() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let controller = ScrollController::new();
    let rows: Vec<Widget> = (0..5)
        .map(|row| {
            ActionSurface::new(format!("row {row}"))
                .size(Size::new(100., 40.))
                .on_hover({
                    let log = log.clone();
                    move || log.borrow_mut().push(("enter", row))
                })
                .on_exit({
                    let log = log.clone();
                    move || log.borrow_mut().push(("exit", row))
                })
                .into()
        })
        .collect();
    let mut application = app(incular_widgets::Directionality::new(
        incular_widgets::TextDirection::Ltr,
        ListView::new(rows).controller(controller.clone()),
    )
    .into());
    let mut now = Instant::now();
    pointer(
        &mut application,
        PointerPhase::Move,
        0,
        None,
        Offset::new(50., 20.),
    );
    assert_eq!(*log.borrow(), [("enter", 0)]);

    assert!(controller.jump_to(40.));
    frame(&mut application, &mut now);
    assert_eq!(*log.borrow(), [("enter", 0), ("exit", 0), ("enter", 1)]);
}

#[test]
fn an_unclaimed_host_wheel_signals_platform_fallback() {
    use incular_runtime::Runtime;
    use incular_widgets::PointerSignalResolver;

    let point = Offset::new(20.0, 20.0);
    let delta = Offset::new(0.0, 15.0);
    let leaf = || Widget::box_(Size::new(60.0, 40.0), Color::WHITE);
    let mut runtime = Runtime::new(leaf()).unwrap();
    runtime
        .run_frame(Constraints::tight(Size::new(60.0, 40.0)))
        .unwrap();
    let mut replies = Vec::new();
    assert!(
        !runtime.handle_wheel_with_platform_response(point, delta, |allowed| replies.push(allowed))
    );
    assert_eq!(replies, [true]);

    let winner = Rc::new(Cell::new(false));
    let root = Listener::new(leaf()).on_pointer_signal({
        let winner = winner.clone();
        move |event| {
            let winner = winner.clone();
            PointerSignalResolver::register(&event, move |_| winner.set(true));
        }
    });
    let mut runtime = Runtime::new(root.into()).unwrap();
    runtime
        .run_frame(Constraints::tight(Size::new(60.0, 40.0)))
        .unwrap();
    assert!(
        runtime.handle_wheel_with_platform_response(point, delta, |_| panic!(
            "claimed event used platform fallback"
        ))
    );
    assert!(winner.get());
}
