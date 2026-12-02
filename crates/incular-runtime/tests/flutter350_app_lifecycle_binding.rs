//! Behavioral companions for pinned Flutter widgets/binding_test.dart.
use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_animation::scheduler::{
    add_post_frame_callback, has_scheduled_frame, schedule_forced_frame, schedule_frame,
};
use incular_config::Constraints;
use incular_core::{Color, FlutterError, Size, time::Instant};
use incular_platform::AppLifecycleState::{self, Detached, Hidden, Inactive, Paused, Resumed};
use incular_runtime::Runtime;
use incular_widgets::Widget;

const SIZE: Size = Size {
    width: 1.,
    height: 1.,
};

fn fixture() -> Runtime {
    Runtime::new(Widget::box_(SIZE, Color::WHITE)).unwrap()
}

fn deliver(runtime: &mut Runtime, state: AppLifecycleState) {
    runtime
        .handle_flutter_lifecycle_message(state.wire_name().as_bytes())
        .unwrap();
}

fn pump(runtime: &mut Runtime, time: Instant) {
    if runtime.frame_requested() {
        runtime
            .run_frame_at(Constraints::tight(SIZE), time)
            .unwrap();
    }
}

#[test]
fn host_messages_deliver_every_intermediate_state_and_detachment_is_reversible() {
    let mut runtime = fixture();
    let observed = Rc::new(RefCell::new(Vec::new()));
    let id = runtime.observe_flutter_lifecycle({
        let observed = observed.clone();
        move |event| observed.borrow_mut().push(event.current)
    });
    for (target, expected) in [
        (Paused, &[Paused][..]),
        (Resumed, &[Hidden, Inactive, Resumed]),
        (Paused, &[Inactive, Hidden, Paused]),
        (Inactive, &[Hidden, Inactive]),
        (Hidden, &[Hidden]),
        (Paused, &[Paused]),
        (Detached, &[Detached]),
        (Resumed, &[Resumed]),
        (Detached, &[Inactive, Hidden, Paused, Detached]),
    ] {
        deliver(&mut runtime, target);
        assert_eq!(observed.take(), expected, "target: {target}");
        assert_eq!(runtime.flutter_lifecycle_state(), Some(target));
    }
    assert!(runtime.remove_flutter_lifecycle_observer(id));
    deliver(&mut runtime, Resumed);
    assert!(observed.borrow().is_empty());
}

#[test]
fn failure_is_reported_once_without_losing_the_following_observer() {
    let mut runtime = fixture();
    let errors = Rc::new(RefCell::new(Vec::new()));
    let observed = Rc::new(RefCell::new(Vec::new()));
    runtime.observe_flutter_lifecycle(|_| panic!("lifecycle observer failed"));
    runtime.observe_flutter_lifecycle({
        let observed = observed.clone();
        move |event| observed.borrow_mut().push(event.current)
    });
    FlutterError::with_error_handler(
        {
            let errors = errors.clone();
            move |details| {
                errors
                    .borrow_mut()
                    .push(details.summary().as_str().to_owned())
            }
        },
        || deliver(&mut runtime, Paused),
    );
    assert_eq!(observed.take(), [Paused]);
    assert_eq!(errors.take(), ["lifecycle observer failed"]);
}

#[test]
fn suspension_filters_ordinary_frames_but_not_forced_or_explicit_warm_up_frames() {
    let time = Instant::now();
    let mut runtime = fixture();
    pump(&mut runtime, time);
    assert!(!has_scheduled_frame());
    deliver(&mut runtime, Paused);
    assert!(!runtime.frame_requested());
    assert!(!has_scheduled_frame());

    deliver(&mut runtime, Resumed);
    assert!(has_scheduled_frame());
    pump(&mut runtime, time);
    assert!(!has_scheduled_frame());

    deliver(&mut runtime, Inactive);
    assert!(!has_scheduled_frame());
    deliver(&mut runtime, Paused);
    assert!(!has_scheduled_frame());
    deliver(&mut runtime, Detached);
    assert!(!has_scheduled_frame());

    deliver(&mut runtime, Inactive);
    assert!(has_scheduled_frame());
    pump(&mut runtime, time);
    assert!(!has_scheduled_frame());

    deliver(&mut runtime, Paused);
    assert!(!has_scheduled_frame());
    schedule_frame();
    assert!(!has_scheduled_frame());
    assert!(!runtime.frame_requested());

    schedule_forced_frame();
    assert!(has_scheduled_frame());
    assert!(runtime.frame_requested());
    pump(&mut runtime, time);

    let observed = Rc::new(RefCell::new(Vec::new()));
    add_post_frame_callback({
        let observed = observed.clone();
        move |time| observed.borrow_mut().push(time)
    });
    assert!(!has_scheduled_frame());
    pump(&mut runtime, time + Duration::from_millis(1));
    assert!(!has_scheduled_frame());
    assert!(observed.borrow().is_empty());

    assert!(runtime.schedule_warm_up_frame());
    assert!(!has_scheduled_frame());
    assert!(runtime.begin_warm_up_frame_at(time + Duration::from_millis(1)));
    assert!(
        runtime
            .draw_warm_up_frame(Constraints::tight(SIZE))
            .unwrap()
            .is_some()
    );
    assert!(!has_scheduled_frame());
    assert_eq!(observed.borrow().len(), 1);

    deliver(&mut runtime, Resumed);
    assert!(has_scheduled_frame());
    pump(&mut runtime, time + Duration::from_millis(2));
    assert!(!has_scheduled_frame());
}

#[test]
fn lifecycle_reset_restores_the_unknown_state_and_frame_permission_without_dispatch() {
    let mut runtime = fixture();
    pump(&mut runtime, Instant::now());
    assert_eq!(runtime.flutter_lifecycle_state(), None);
    assert!(runtime.frames_enabled());

    let observed = Rc::new(RefCell::new(Vec::new()));
    runtime.observe_flutter_lifecycle({
        let observed = observed.clone();
        move |event| observed.borrow_mut().push(event.current)
    });
    deliver(&mut runtime, Paused);
    assert_eq!(runtime.flutter_lifecycle_state(), Some(Paused));
    assert!(!runtime.frames_enabled());
    assert_eq!(observed.take(), [Paused]);

    runtime.reset_flutter_lifecycle_state();
    assert_eq!(runtime.flutter_lifecycle_state(), None);
    assert!(runtime.frames_enabled());
    assert!(!has_scheduled_frame());
    assert!(observed.borrow().is_empty());
}

#[test]
fn a_paused_root_defers_its_own_redraw_without_blocking_another_live_root() {
    use incular_animation::scheduler::schedule_frame_deadline;

    let mut paused = fixture();
    let mut live = fixture();
    let time = Instant::now();
    pump(&mut paused, time);
    pump(&mut live, time);

    deliver(&mut paused, Paused);
    paused.request_frame();
    let deadline = time + Duration::from_millis(10);
    let _registration = schedule_frame_deadline(deadline, |_| {});
    assert!(!paused.frame_requested());
    assert_eq!(paused.next_frame_deadline(), None);
    assert_eq!(live.next_frame_deadline(), Some(deadline));

    deliver(&mut paused, Resumed);
    assert!(paused.frame_requested());
    assert_eq!(paused.next_frame_deadline(), Some(deadline));
    pump(&mut paused, deadline);
    assert!(!paused.frame_requested());
}

#[test]
fn lifecycle_registration_during_delivery_starts_with_the_next_state() {
    let mut runtime = fixture();
    let observers = runtime.flutter_lifecycle_observers();
    let log = Rc::new(RefCell::new(Vec::new()));
    let late = Rc::new(RefCell::new(None));
    let early = observers
        .observe({
            let observers = observers.clone();
            let log = log.clone();
            let late = late.clone();
            move |event| {
                log.borrow_mut().push(("early", event.current));
                if late.borrow().is_none() {
                    let log = log.clone();
                    late.replace(Some(
                        observers
                            .observe(move |event| {
                                log.borrow_mut().push(("late", event.current));
                            })
                            .unwrap(),
                    ));
                }
            }
        })
        .unwrap();

    deliver(&mut runtime, Resumed);
    assert_eq!(log.take(), [("early", Resumed)]);
    deliver(&mut runtime, Inactive);
    assert_eq!(log.take(), [("early", Inactive), ("late", Inactive)]);
    drop(early);
    drop(late.take());
    deliver(&mut runtime, Resumed);
    assert!(log.borrow().is_empty());
    drop(runtime);
    assert!(observers.observe(|_| {}).is_none());
}

#[test]
fn detached_initial_view_keeps_semantics_demand_until_the_first_ready_frame() {
    use incular_widgets::{Placeholder, Semantics};

    let mut runtime =
        Runtime::new(Semantics::new(Placeholder::new()).label("root").into()).unwrap();
    assert!(
        runtime.tree().root().is_some(),
        "native construction attaches the root"
    );
    deliver(&mut runtime, Detached);
    runtime.set_platform_semantics_enabled(false);
    assert!(!runtime.semantics_enabled());
    let _acquired = runtime.ensure_semantics();
    assert!(runtime.semantics_enabled());
    assert!(!runtime.frames_enabled());
    assert!(!runtime.frame_requested());
    assert!(!has_scheduled_frame());
    assert!(runtime.tree().semantics().iter().next().is_none());

    let frames = Rc::new(RefCell::new(Vec::new()));
    add_post_frame_callback({
        let frames = frames.clone();
        move |now| frames.borrow_mut().push(now)
    });
    assert!(frames.borrow().is_empty());
    assert!(!runtime.frame_requested());
    deliver(&mut runtime, Resumed);
    assert!(runtime.frames_enabled());
    assert!(runtime.frame_requested());
    assert!(has_scheduled_frame());
    assert!(frames.borrow().is_empty());

    let now = Instant::now();
    pump(&mut runtime, now);
    assert_eq!(*frames.borrow(), [now]);
    assert!(
        runtime
            .tree()
            .semantics()
            .iter()
            .any(|(_, node)| node.label.as_deref() == Some("root"))
    );
    assert!(!runtime.frame_requested());
    assert!(!has_scheduled_frame());
}

#[test]
fn constructing_a_root_does_not_run_callbacks_before_host_admits_the_first_frame() {
    let mut runtime = fixture();
    assert!(
        runtime.tree().root().is_some(),
        "native runtime is already attached"
    );
    assert!(
        runtime.frame_requested(),
        "native root holds first-frame demand"
    );
    assert!(
        !has_scheduled_frame(),
        "constructing the native runtime does not schedule a global callback"
    );

    let frames = Rc::new(RefCell::new(Vec::new()));
    add_post_frame_callback({
        let frames = frames.clone();
        move |now| frames.borrow_mut().push(now)
    });
    deliver(&mut runtime, Resumed);
    assert!(frames.borrow().is_empty());
    let now = Instant::now();
    pump(&mut runtime, now);
    assert_eq!(*frames.borrow(), [now]);
    assert!(!has_scheduled_frame());
    assert!(!runtime.frame_requested());
}
