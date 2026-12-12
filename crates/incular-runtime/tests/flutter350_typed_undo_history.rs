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

#[derive(Clone, Copy)]
enum HistoryInput {
    Keyboard(TargetPlatform),
    Native,
}

impl HistoryInput {
    fn apply(self, runtime: &mut Runtime, undo: bool, now: Instant) {
        use incular_platform::UndoDirection;
        match self {
            Self::Keyboard(platform) => {
                use incular_core::{
                    Code, InputEvent, KeyState, KeyboardEvent, KeyboardKey, Modifiers,
                };
                let mut modifiers = match platform {
                    TargetPlatform::Ios | TargetPlatform::MacOs => Modifiers::META,
                    _ => Modifiers::CONTROL,
                };
                if !undo {
                    modifiers |= Modifiers::SHIFT;
                }
                for state in [KeyState::Down, KeyState::Up] {
                    let _ = runtime.handle_input_at(
                        InputEvent::Key(KeyboardEvent {
                            state,
                            key: KeyboardKey::Character("z".into()),
                            code: Code::KeyZ,
                            modifiers,
                            ..KeyboardEvent::default()
                        }),
                        now,
                    );
                }
            }
            Self::Native => {
                let _ =
                    runtime.handle_platform_event(incular_platform::PlatformEvent::Undo(if undo {
                        UndoDirection::Undo
                    } else {
                        UndoDirection::Redo
                    }));
            }
        }
    }
}

fn assert_focused_value_undo_sequence(
    runtime: &mut Runtime,
    now: &mut Instant,
    platform: TargetPlatform,
    input: HistoryInput,
) {
    let value = ValueNotifier::new(0);
    let focus = FocusNode::new();
    let controller = UndoHistoryController::default();
    let child = typed(
        &value,
        &focus,
        UndoHistoryOptions::default().controller(controller.clone()),
        Rc::new(RefCell::new(Vec::new())),
    );
    let root = runtime.tree().root().unwrap();
    runtime
        .schedule_update(
            root,
            Stack::new([child])
                .text_direction(TextDirection::Ltr)
                .into(),
        )
        .unwrap();
    runtime.set_text_target_platform(platform);
    *now += Duration::from_millis(1);
    frame(runtime, *now);
    advance_to_deadline(runtime, now);
    assert!(runtime.platform_undo_client().is_none());
    for undo in [true, false] {
        input.apply(runtime, undo, *now);
        assert_eq!(value.value(), 0);
    }

    focus.request_focus();
    *now += Duration::from_millis(1);
    frame(runtime, *now);
    assert!(focus.has_primary_focus());
    assert!(runtime.platform_undo_client().is_some());
    state(&controller, false, false);
    for undo in [true, false] {
        input.apply(runtime, undo, *now);
        assert_eq!(value.value(), 0);
    }

    enter(runtime, now, &value, 1);
    advance_to_deadline(runtime, now);
    state(&controller, true, false);
    for (undo, expected, can_undo, can_redo) in [(true, 0, false, true), (false, 1, true, false)] {
        input.apply(runtime, undo, *now);
        assert_eq!(value.value(), expected, "{platform:?}, undo={undo}");
        state(&controller, can_undo, can_redo);
    }

    enter(runtime, now, &value, 2);
    advance_to_deadline(runtime, now);
    state(&controller, true, false);
    for (undo, expected, can_undo, can_redo) in [
        (true, 1, true, true),
        (true, 0, false, true),
        (false, 1, true, true),
        (false, 2, true, false),
        (true, 1, true, true),
    ] {
        input.apply(runtime, undo, *now);
        assert_eq!(value.value(), expected, "{platform:?}, undo={undo}");
        state(&controller, can_undo, can_redo);
    }
    enter(runtime, now, &value, 3);
    advance_to_deadline(runtime, now);
    state(&controller, true, false);
    assert_eq!(value.value(), 3);
}

fn empty_stack() -> Widget {
    Stack::new(Vec::<Widget>::new())
        .text_direction(TextDirection::Ltr)
        .into()
}

#[test]
fn default_keyboard_shortcuts_drive_the_same_integer_sequence_on_all_target_platforms() {
    let mut now = Instant::now();
    for platform in [
        TargetPlatform::Android,
        TargetPlatform::Fuchsia,
        TargetPlatform::Ios,
        TargetPlatform::Linux,
        TargetPlatform::MacOs,
        TargetPlatform::Windows,
    ] {
        let mut runtime = Runtime::new(empty_stack()).unwrap();
        frame(&mut runtime, now);
        assert_focused_value_undo_sequence(
            &mut runtime,
            &mut now,
            platform,
            HistoryInput::Keyboard(platform),
        );
    }
}

#[test]
fn native_ios_commands_drive_the_same_focused_integer_sequence() {
    let mut now = Instant::now();
    let mut runtime = Runtime::new(empty_stack()).unwrap();
    frame(&mut runtime, now);
    assert_focused_value_undo_sequence(
        &mut runtime,
        &mut now,
        TargetPlatform::Ios,
        HistoryInput::Native,
    );
}

#[test]
fn ios_state_is_synced_on_focus_and_nowait_undo_and_client_is_retired() {
    use incular_platform::{UndoDirection, UndoManagerCommand};
    let focus = FocusNode::new();
    let value = ValueNotifier::new(0);
    let controller = UndoHistoryController::default();
    let key = incular_widgets::internal::Key::Value(211);
    let child = typed(
        &value,
        &focus,
        UndoHistoryOptions::default().controller(controller.clone()),
        Rc::new(RefCell::new(Vec::new())),
    )
    .with_key(key.clone());
    let root: Widget = Stack::new([child])
        .text_direction(TextDirection::Ltr)
        .into();
    let mut runtime = Runtime::new(root).unwrap();
    runtime.set_text_target_platform(TargetPlatform::Ios);
    let mut now = Instant::now();
    frame(&mut runtime, now);
    assert!(runtime.platform_undo_client().is_none());
    assert!(runtime.take_undo_manager_commands().is_empty());
    focus.request_focus();
    now += Duration::from_millis(1);
    frame(&mut runtime, now);
    advance_to_deadline(&mut runtime, &mut now);
    let first = runtime
        .platform_undo_client()
        .expect("focus should select the mounted history");
    assert_eq!(Some(first), runtime.tree().element_with_key(&key));
    let check = |runtime: &mut Runtime, can_undo, can_redo| {
        assert_eq!(
            runtime.take_undo_manager_commands().last(),
            Some(&UndoManagerCommand::SetUndoState { can_undo, can_redo })
        );
    };
    check(&mut runtime, false, false);
    enter(&mut runtime, &mut now, &value, 1);
    advance_to_deadline(&mut runtime, &mut now);
    check(&mut runtime, true, false);
    enter(&mut runtime, &mut now, &value, 2);
    advance_to_deadline(&mut runtime, &mut now);
    // The pinned iOS channel refreshes even if both flags are unchanged
    // when the focused history registers a newly committed value.
    check(&mut runtime, true, false);
    assert!(controller.undo());
    check(&mut runtime, true, true);
    assert!(controller.undo());
    check(&mut runtime, false, true);

    focus.unfocus();
    now += Duration::from_millis(1);
    frame(&mut runtime, now);
    assert!(runtime.platform_undo_client().is_none());
    assert!(!runtime.handle_platform_undo(UndoDirection::Redo));
    assert_eq!(value.value(), 0);
    focus.request_focus();
    now += Duration::from_millis(1);
    frame(&mut runtime, now);
    assert_eq!(runtime.platform_undo_client(), Some(first));
    check(&mut runtime, false, true);

    runtime
        .schedule_update(runtime.tree().root().unwrap(), empty_stack())
        .unwrap();
    now += Duration::from_millis(1);
    frame(&mut runtime, now);
    assert!(runtime.platform_undo_client().is_none());
    assert!(!runtime.handle_platform_undo(UndoDirection::Redo));
}

#[test]
fn a_scoped_application_undo_action_precedes_the_default_history() {
    use incular_widgets::{ActionScope, Actions, UndoTextIntent};
    let value = ValueNotifier::new(0);
    let focus = FocusNode::new();
    let controller = UndoHistoryController::default();
    let calls = Rc::new(std::cell::Cell::new(0));
    let mut actions = Actions::<UndoTextIntent>::typed();
    actions.register(UndoTextIntent::KEYBOARD, {
        let calls = calls.clone();
        move || calls.set(calls.get() + 1)
    });
    let history = typed(
        &value,
        &focus,
        UndoHistoryOptions::default().controller(controller.clone()),
        Rc::new(RefCell::new(Vec::new())),
    );
    let mut runtime = Runtime::new(ActionScope::new(Rc::new(actions), history).into()).unwrap();
    runtime.set_text_target_platform(TargetPlatform::Linux);
    let mut now = Instant::now();
    frame(&mut runtime, now);
    advance_to_deadline(&mut runtime, &mut now);
    focus.request_focus();
    now += Duration::from_millis(1);
    frame(&mut runtime, now);
    enter(&mut runtime, &mut now, &value, 1);
    advance_to_deadline(&mut runtime, &mut now);
    HistoryInput::Keyboard(TargetPlatform::Linux).apply(&mut runtime, true, now);
    assert_eq!(calls.get(), 1);
    assert_eq!(value.value(), 1);
    state(&controller, true, false);
}

#[test]
fn duplicate_updates_do_not_create_another_undo_entry() {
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
        let mut runtime = Runtime::new(typed(
            &value,
            &focus,
            UndoHistoryOptions::default().controller(controller.clone()),
            Rc::new(RefCell::new(Vec::new())),
        ))
        .unwrap();
        runtime.set_text_target_platform(platform);
        frame(&mut runtime, now);
        focus.request_focus();
        advance_to_deadline(&mut runtime, &mut now);
        enter(&mut runtime, &mut now, &value, 1);
        advance_to_deadline(&mut runtime, &mut now);
        assert!(controller.undo());
        assert_eq!(value.value(), 0);
        assert!(controller.redo());
        assert_eq!(value.value(), 1);
        enter(&mut runtime, &mut now, &value, 1);
        assert!(runtime.next_frame_deadline().is_none());
        now += Duration::from_millis(500);
        frame(&mut runtime, now);
        state(&controller, true, false);
        assert!(controller.undo());
        assert_eq!(value.value(), 0);
        state(&controller, false, true);
    }
}

#[test]
#[cfg(debug_assertions)]
fn a_wrong_on_triggered_value_raises_without_recording_it() {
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
        let output = value.clone();
        let mut runtime = Runtime::new(
            UndoHistory::track_with_options(
                value.clone(),
                focus.clone(),
                move |_next| {
                    output.set_value(3);
                },
                Focus::new(SizedBox::square(20.)).node(focus.clone()),
                UndoHistoryOptions::default().controller(controller.clone()),
            )
            .into(),
        )
        .unwrap();
        runtime.set_text_target_platform(platform);
        frame(&mut runtime, now);
        advance_to_deadline(&mut runtime, &mut now);
        state(&controller, false, false);
        assert!(!controller.undo() && !controller.redo());
        focus.request_focus();
        now += Duration::from_millis(1);
        frame(&mut runtime, now);
        state(&controller, false, false);
        assert!(!controller.undo() && !controller.redo());
        enter(&mut runtime, &mut now, &value, 1);
        advance_to_deadline(&mut runtime, &mut now);
        let error = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            runtime.handle_platform_undo(incular_platform::UndoDirection::Undo);
        }))
        .unwrap_err();
        let message = error.downcast_ref::<&str>().copied().unwrap_or_default();
        assert!(message.contains("write the restored value"));
        assert!(
            runtime.next_frame_deadline().is_none(),
            "callback changes are not recorded"
        );
        assert_eq!(value.value(), 3);
    }
}

#[test]
fn transferring_focus_moves_native_undo_to_the_other_history_only() {
    use incular_platform::UndoDirection;
    use incular_widgets::internal::Key;
    let a = ValueNotifier::new(0);
    let b = ValueNotifier::new(100);
    let (focus_a, focus_b) = (FocusNode::new(), FocusNode::new());
    let key_a = Key::Value(798);
    let key_b = Key::Value(799);
    let child = |value, focus, key| {
        typed(
            value,
            focus,
            UndoHistoryOptions::default(),
            Rc::new(RefCell::new(Vec::new())),
        )
        .with_key(key)
    };
    let a_widget = child(&a, &focus_a, key_a.clone());
    let b_widget = child(&b, &focus_b, key_b.clone());
    let scene = |children| {
        Stack::new(children)
            .text_direction(TextDirection::Ltr)
            .into()
    };
    let mut runtime = Runtime::new(scene(vec![a_widget.clone(), b_widget])).unwrap();
    let mut now = Instant::now();
    frame(&mut runtime, now);
    advance_to_deadline(&mut runtime, &mut now);
    enter(&mut runtime, &mut now, &a, 1);
    enter(&mut runtime, &mut now, &b, 101);
    advance_to_deadline(&mut runtime, &mut now);
    advance_to_deadline(&mut runtime, &mut now);

    let focus = |runtime: &mut Runtime, owner: &FocusNode, key: &Key, now: &mut Instant| {
        owner.request_focus();
        *now += Duration::from_millis(1);
        frame(runtime, *now);
        assert_eq!(
            runtime.platform_undo_client(),
            runtime.tree().element_with_key(key)
        );
        assert!(runtime.platform_undo_client().is_some());
    };
    focus(&mut runtime, &focus_a, &key_a, &mut now);
    assert!(runtime.handle_platform_undo(UndoDirection::Undo));
    assert_eq!((a.value(), b.value()), (0, 101));
    focus(&mut runtime, &focus_b, &key_b, &mut now);
    assert!(runtime.handle_platform_undo(UndoDirection::Undo));
    assert_eq!((a.value(), b.value()), (0, 100));
    let old_b = runtime.platform_undo_client().unwrap();

    runtime
        .schedule_update(runtime.tree().root().unwrap(), scene(vec![a_widget]))
        .unwrap();
    now += Duration::from_millis(1);
    frame(&mut runtime, now);
    assert_ne!(runtime.platform_undo_client(), Some(old_b));
    focus(&mut runtime, &focus_a, &key_a, &mut now);
    assert!(runtime.handle_platform_undo(UndoDirection::Redo));
    assert_eq!((a.value(), b.value()), (1, 100));
}

#[test]
fn ios_refreshes_same_flags_on_commit_and_owner_switch_without_emitting_on_removal() {
    use incular_platform::UndoManagerCommand;
    let (a, b) = (ValueNotifier::new(0), ValueNotifier::new(100));
    let (focus_a, focus_b, outside) = (FocusNode::new(), FocusNode::new(), FocusNode::new());
    let history = |value, focus| {
        typed(
            value,
            focus,
            UndoHistoryOptions::default(),
            Rc::new(RefCell::new(Vec::new())),
        )
    };
    let a_widget = history(&a, &focus_a);
    let b_widget = history(&b, &focus_b);
    let outside_widget: Widget = Focus::new(SizedBox::square(20.))
        .node(outside.clone())
        .into();
    let scene = |keep_b| -> Widget {
        let mut children = vec![a_widget.clone()];
        if keep_b {
            children.push(b_widget.clone());
        }
        children.push(outside_widget.clone());
        Stack::new(children)
            .text_direction(TextDirection::Ltr)
            .into()
    };
    let mut runtime = Runtime::new(scene(true)).unwrap();
    runtime.set_text_target_platform(TargetPlatform::Ios);
    let mut now = Instant::now();
    frame(&mut runtime, now);
    advance_to_deadline(&mut runtime, &mut now);
    enter(&mut runtime, &mut now, &a, 1);
    enter(&mut runtime, &mut now, &b, 101);
    advance_to_deadline(&mut runtime, &mut now);
    advance_to_deadline(&mut runtime, &mut now);
    assert!(runtime.take_undo_manager_commands().is_empty());

    let expected = [UndoManagerCommand::SetUndoState {
        can_undo: true,
        can_redo: false,
    }];
    for node in [&focus_a, &focus_b] {
        node.request_focus();
        now += Duration::from_millis(1);
        frame(&mut runtime, now);
        assert_eq!(runtime.take_undo_manager_commands(), expected);
    }
    enter(&mut runtime, &mut now, &b, 102);
    let due = runtime.next_frame_deadline().unwrap();
    frame(&mut runtime, due - Duration::from_millis(1));
    assert!(runtime.take_undo_manager_commands().is_empty());
    frame(&mut runtime, due);
    assert_eq!(runtime.take_undo_manager_commands(), expected);
    assert!(
        runtime.take_undo_manager_commands().is_empty(),
        "polling again does not publish"
    );
    now = due;

    outside.request_focus();
    now += Duration::from_millis(1);
    frame(&mut runtime, now);
    assert!(runtime.platform_undo_client().is_none());
    assert!(runtime.take_undo_manager_commands().is_empty());
    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, scene(false)).unwrap();
    now += Duration::from_millis(1);
    frame(&mut runtime, now);
    assert!(runtime.platform_undo_client().is_none());
    assert!(runtime.take_undo_manager_commands().is_empty());

    focus_a.request_focus();
    now += Duration::from_millis(1);
    frame(&mut runtime, now);
    assert!(runtime.platform_undo_client().is_some());
    assert_eq!(runtime.take_undo_manager_commands(), expected);
    runtime.schedule_update(root, empty_stack()).unwrap();
    now += Duration::from_millis(1);
    frame(&mut runtime, now);
    assert!(runtime.platform_undo_client().is_none());
    assert!(runtime.take_undo_manager_commands().is_empty());
}
