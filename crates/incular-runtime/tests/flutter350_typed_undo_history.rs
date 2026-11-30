use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_animation::scheduler::schedule_frame_callback;
use incular_config::{Constraints, TargetPlatform};
use incular_core::{Size, ValueNotifier, time::Instant};
use incular_runtime::Runtime;
use incular_widgets::{
    Focus, FocusNode, SizedBox, Stack, TextDirection, UndoHistory, UndoHistoryController,
    UndoHistoryOptions, UndoHistoryValue, Widget,
};

fn frame(runtime: &mut Runtime, now: Instant) {
    runtime
        .run_frame_at(Constraints::tight(Size::new(120., 40.)), now)
        .unwrap();
}

fn advance_to_deadline(runtime: &mut Runtime, now: &mut Instant) {
    let deadline = runtime.next_frame_deadline().unwrap();
    assert!(deadline >= *now, "time must be monotonic");
    *now = deadline;
    frame(runtime, *now);
}

fn enter(runtime: &mut Runtime, now: &mut Instant, value: &ValueNotifier<i32>, next: i32) {
    let value = value.clone();
    schedule_frame_callback(move |_| {
        value.set_value(next);
    });
    *now += Duration::from_millis(1);
    frame(runtime, *now);
}

fn typed(
    value: &ValueNotifier<i32>,
    focus: &FocusNode,
    options: UndoHistoryOptions<i32>,
    triggered: Rc<RefCell<Vec<i32>>>,
) -> Widget {
    let value_for_trigger = value.clone();
    UndoHistory::track_with_options(
        value.clone(),
        focus.clone(),
        move |next| {
            triggered.borrow_mut().push(next);
            value_for_trigger.set_value(next);
        },
        Focus::new(SizedBox::square(20.)).node(focus.clone()),
        options,
    )
    .into()
}

fn state(controller: &UndoHistoryController, can_undo: bool, can_redo: bool) {
    assert_eq!(controller.value(), UndoHistoryValue { can_undo, can_redo });
}

#[test]
fn programmatic_undo_redo_restores_measured_integer_states_on_all_target_platforms() {
    let mut now = Instant::now();
    for platform in [
        TargetPlatform::Android,
        TargetPlatform::Fuchsia,
        TargetPlatform::Ios,
        TargetPlatform::Linux,
        TargetPlatform::MacOs,
        TargetPlatform::Windows,
    ] {
        let value = ValueNotifier::new(0);
        let focus = FocusNode::new();
        let controller = UndoHistoryController::default();
        let triggered = Rc::new(RefCell::new(Vec::new()));
        let mut runtime = Runtime::new(typed(
            &value,
            &focus,
            UndoHistoryOptions::default().controller(controller.clone()),
            triggered.clone(),
        ))
        .unwrap();
        runtime.set_text_target_platform(platform);
        now += Duration::from_millis(1);
        frame(&mut runtime, now);
        advance_to_deadline(&mut runtime, &mut now);
        assert!(!focus.has_focus(), "{platform:?}");
        state(&controller, false, false);
        assert!(!controller.undo() && !controller.redo());
        assert_eq!(value.value(), 0);

        focus.request_focus();
        now += Duration::from_millis(1);
        frame(&mut runtime, now);
        assert!(focus.has_primary_focus(), "{platform:?}");
        state(&controller, false, false);
        assert!(!controller.undo() && !controller.redo());

        enter(&mut runtime, &mut now, &value, 1);
        let first = runtime.next_frame_deadline().unwrap();
        assert_eq!(first, now + Duration::from_millis(500));
        frame(&mut runtime, first - Duration::from_millis(1));
        state(&controller, false, false);
        now = first;
        frame(&mut runtime, now);
        state(&controller, true, false);
        for (undo, expected, can_undo, can_redo) in
            [(true, 0, false, true), (false, 1, true, false)]
        {
            assert!(if undo {
                controller.undo()
            } else {
                controller.redo()
            });
            assert_eq!(value.value(), expected);
            state(&controller, can_undo, can_redo);
            assert!(runtime.next_frame_deadline().is_none());
        }

        enter(&mut runtime, &mut now, &value, 2);
        advance_to_deadline(&mut runtime, &mut now);
        state(&controller, true, false);
        for (undo, expected, can_undo, can_redo) in [
            (true, 1, true, true),
            (true, 0, false, true),
            (false, 1, true, true),
            (false, 2, true, false),
            (true, 1, true, true),
        ] {
            assert!(if undo {
                controller.undo()
            } else {
                controller.redo()
            });
            assert_eq!(value.value(), expected);
            state(&controller, can_undo, can_redo);
        }
        enter(&mut runtime, &mut now, &value, 3);
        advance_to_deadline(&mut runtime, &mut now);
        state(&controller, true, false);
        assert_eq!(value.value(), 3);
        assert_eq!(*triggered.borrow(), [0, 1, 1, 0, 1, 2, 1]);
    }
}

#[test]
fn pending_latest_value_modification_rejection_and_undo_use_the_same_policy() {
    let value = ValueNotifier::new(0);
    let focus = FocusNode::new();
    let controller = UndoHistoryController::default();
    let triggered = Rc::new(RefCell::new(Vec::new()));
    let options = UndoHistoryOptions::default()
        .controller(controller.clone())
        .should_change_undo_stack(|_, value| *value >= 0)
        .undo_stack_modifier(|value| value & !1);
    let mut runtime = Runtime::new(typed(&value, &focus, options, triggered.clone())).unwrap();
    let mut now = Instant::now();
    frame(&mut runtime, now);
    advance_to_deadline(&mut runtime, &mut now);
    enter(&mut runtime, &mut now, &value, -1);
    assert!(runtime.next_frame_deadline().is_none());

    enter(&mut runtime, &mut now, &value, 3);
    let deadline = runtime.next_frame_deadline().unwrap();
    enter(&mut runtime, &mut now, &value, 5);
    assert_eq!(runtime.next_frame_deadline(), Some(deadline));
    advance_to_deadline(&mut runtime, &mut now);
    state(&controller, true, false);
    assert!(controller.undo());
    assert_eq!(value.value(), 0);
    assert!(controller.redo());
    assert_eq!(value.value(), 4);

    enter(&mut runtime, &mut now, &value, 7);
    assert!(runtime.next_frame_deadline().is_some());
    assert!(controller.undo());
    assert!(runtime.next_frame_deadline().is_none());
    assert_eq!(
        value.value(),
        4,
        "undo cancels pending push, not a committed step"
    );
    assert!(controller.undo());
    assert_eq!(value.value(), 0);
    assert_eq!(*triggered.borrow(), [0, 4, 4, 0]);
}

#[test]
fn unmount_cancels_pending_value_and_command_registrations() {
    let value = ValueNotifier::new(0);
    let focus = FocusNode::new();
    let controller = UndoHistoryController::default();
    let triggered = Rc::new(RefCell::new(Vec::new()));
    let child = typed(
        &value,
        &focus,
        UndoHistoryOptions::default().controller(controller.clone()),
        triggered.clone(),
    );
    let scene = |children: Vec<Widget>| -> Widget {
        Stack::new(children)
            .text_direction(TextDirection::Ltr)
            .into()
    };
    let mut runtime = Runtime::new(scene(vec![child])).unwrap();
    let mut now = Instant::now();
    assert!(!value.has_listeners());
    frame(&mut runtime, now);
    assert!(value.has_listeners());
    advance_to_deadline(&mut runtime, &mut now);
    enter(&mut runtime, &mut now, &value, 1);
    advance_to_deadline(&mut runtime, &mut now);
    state(&controller, true, false);
    enter(&mut runtime, &mut now, &value, 2);
    let deadline = runtime.next_frame_deadline().unwrap();
    runtime
        .schedule_update(runtime.tree().root().unwrap(), scene(vec![]))
        .unwrap();
    frame(&mut runtime, now + Duration::from_millis(1));
    assert!(!value.has_listeners());
    frame(&mut runtime, deadline);
    assert!(runtime.next_frame_deadline().is_none());
    controller.undo();
    assert!(triggered.borrow().is_empty());
    assert_eq!(value.value(), 2);
}
