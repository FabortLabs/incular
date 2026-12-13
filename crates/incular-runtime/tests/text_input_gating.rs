//! Text input gating through real dispatch: keyboard, text, IME, and
//! input actions against enabled, read-only, and multiline transitions.
//!
//! Forbidden edits must leave the buffer untouched while supported
//! selection and focus behavior follows the documented contract.

use incular_config::Constraints;
use incular_core::{
    Code, ImeEvent, InputEvent, KeyboardEvent, KeyboardKey, Modifiers, NamedKey, Offset, Size,
};
use incular_platform::{PlatformEvent, TextInputAction, TextInputState};
use incular_runtime::Runtime;
use incular_widgets::{EditableText, Widget, internal::TextEditingController};

fn key_down(code: Code) -> KeyboardEvent {
    KeyboardEvent::key_down(KeyboardKey::Named(NamedKey::Unidentified), code)
}

fn mount_focused(
    controller: TextEditingController,
    build: impl FnOnce(EditableText) -> EditableText,
) -> Runtime {
    mount_and_press(controller, true, build)
}

fn mount_and_press(
    controller: TextEditingController,
    enabled: bool,
    build: impl FnOnce(EditableText) -> EditableText,
) -> Runtime {
    let mut runtime = Runtime::new(Widget::from(build(
        EditableText::new(controller)
            .text_direction(incular_widgets::TextDirection::Ltr)
            .enabled(enabled),
    )))
    .unwrap();
    let constraints = Constraints::tight(Size::new(180., 100.));
    runtime.run_frame(constraints).unwrap();
    let _ = runtime.handle_input(InputEvent::Pointer {
        phase: incular_core::PointerPhase::Down,
        position: Offset::new(5., 5.),
    });
    assert_eq!(
        runtime.focused_element().is_some(),
        enabled,
        "only an enabled field can take focus"
    );
    runtime
}

#[test]
fn disabled_field_rejects_edits_and_submit() {
    use std::{cell::Cell, rc::Rc};
    let controller = TextEditingController::with_text("abc");
    let submitted = Rc::new(Cell::new(0));
    let observed = submitted.clone();
    let mut runtime = mount_and_press(controller.clone(), false, |field| {
        field
            .on_submit(move |_| observed.set(observed.get() + 1))
            .size(Size::new(180., 32.))
    });
    let before = runtime.editing_diagnostics();
    let _ = runtime.handle_input(InputEvent::Key(key_down(Code::Backspace)));
    let _ = runtime.handle_input(InputEvent::Text("x".into()));
    let _ = runtime.handle_input(InputEvent::Key(key_down(Code::Enter)));
    assert_eq!(controller.text(), "abc");
    assert_eq!(submitted.get(), 0);
    assert_eq!(
        runtime.editing_diagnostics().backspace_commands,
        before.backspace_commands
    );
    assert_eq!(
        runtime.editing_diagnostics().text_commits,
        before.text_commits
    );
}

#[test]
fn read_only_field_selects_without_mutating() {
    let controller = TextEditingController::with_text("hello");
    let mut runtime = mount_focused(controller.clone(), |field| {
        field.read_only(true).size(Size::new(180., 32.))
    });
    // Pointer focus resets the caret; select afterwards so the test
    // observes selection, not the click point.
    controller.set_selection(incular_widgets::internal::TextSelection::collapsed(5));
    // Arrow keys still move the caret in a read-only field.
    let _ = runtime.handle_input(InputEvent::Key(key_down(Code::ArrowLeft)));
    assert_eq!(controller.selection().extent, 4);
    // Mutation paths stay closed.
    let _ = runtime.handle_input(InputEvent::Text("x".into()));
    let _ = runtime.handle_input(InputEvent::Key(key_down(Code::Backspace)));
    assert_eq!(controller.text(), "hello");
    assert_eq!(controller.selection().extent, 4);
}

#[test]
fn single_line_enter_submits_while_multiline_inserts_newline() {
    use std::{cell::Cell, rc::Rc};
    let submitted = Rc::new(Cell::new(0));
    let observed = submitted.clone();
    let controller = TextEditingController::with_text("hi");
    let mut runtime = mount_focused(controller.clone(), |field| {
        field
            .on_submit(move |_| observed.set(observed.get() + 1))
            .size(Size::new(180., 32.))
    });
    let _ = runtime.handle_input(InputEvent::Key(key_down(Code::Enter)));
    assert_eq!(submitted.get(), 1);
    assert_eq!(controller.text(), "hi");

    let multi = TextEditingController::with_text("hi");
    let mut runtime = mount_focused(multi.clone(), |field| {
        field.multiline(true).size(Size::new(180., 64.))
    });
    multi.set_selection(incular_widgets::internal::TextSelection::collapsed(2));
    let _ = runtime.handle_input(InputEvent::Key(key_down(Code::Enter)));
    assert_eq!(multi.text(), "hi\n");
}

#[test]
fn input_action_done_submits_and_multiline_newline_does_not_reinsert() {
    use std::{cell::Cell, rc::Rc};
    let submitted = Rc::new(Cell::new(0));
    let observed = submitted.clone();
    let controller = TextEditingController::with_text("hi");
    let mut runtime = mount_focused(controller.clone(), |field| {
        field
            .on_submit(move |_| observed.set(observed.get() + 1))
            .size(Size::new(180., 32.))
    });
    assert!(runtime.handle_text_input_action(TextInputAction::Done));
    assert_eq!(submitted.get(), 1);
    assert!(!runtime.handle_text_input_action(TextInputAction::Unspecified));

    let multi = TextEditingController::with_text("hi");
    let mut runtime = mount_focused(multi.clone(), |field| {
        field.multiline(true).size(Size::new(180., 64.))
    });
    let _ = runtime.handle_platform_event(PlatformEvent::TextEditingState(TextInputState {
        text: "hi\n".into(),
        selection_start: 3,
        selection_end: 3,
        composing: None,
    }));
    assert!(runtime.handle_text_input_action(TextInputAction::Newline));
    assert_eq!(multi.text(), "hi\n");
}

#[test]
fn ime_preedit_and_commit_follow_editability() {
    let controller = TextEditingController::with_text("ab");
    let mut runtime = mount_focused(controller.clone(), |field| field.size(Size::new(180., 32.)));
    let _ = runtime.handle_input(InputEvent::Ime(ImeEvent::Preedit {
        text: "xy".into(),
        selection: None,
    }));
    assert_eq!(controller.preedit().as_deref(), Some("xy"));
    let _ = runtime.handle_input(InputEvent::Ime(ImeEvent::Commit("xy".into())));
    assert!(controller.text().contains("xy"));
    assert_eq!(controller.preedit(), None);

    let frozen = TextEditingController::with_text("ab");
    let mut runtime = mount_and_press(frozen.clone(), false, |field| {
        field.size(Size::new(180., 32.))
    });
    let _ = runtime.handle_input(InputEvent::Ime(ImeEvent::Preedit {
        text: "xy".into(),
        selection: None,
    }));
    assert_eq!(frozen.preedit(), None);
    let _ = runtime.handle_input(InputEvent::Ime(ImeEvent::Commit("xy".into())));
    assert_eq!(frozen.text(), "ab");
}

#[test]
fn ime_focus_move_cancels_composition_and_commit_targets_focused_field() {
    let first = TextEditingController::with_text("aa");
    let second = TextEditingController::with_text("bb");
    let mut runtime = Runtime::new(Widget::from(incular_widgets::Column::new(vec![
        Widget::from(
            EditableText::new(first.clone())
                .text_direction(incular_widgets::TextDirection::Ltr)
                .size(Size::new(180., 32.)),
        ),
        Widget::from(
            EditableText::new(second.clone())
                .text_direction(incular_widgets::TextDirection::Ltr)
                .size(Size::new(180., 32.)),
        ),
    ])))
    .unwrap();
    let constraints = Constraints::tight(Size::new(180., 100.));
    runtime.run_frame(constraints).unwrap();
    let _ = runtime.handle_input(InputEvent::Pointer {
        phase: incular_core::PointerPhase::Down,
        position: Offset::new(5., 5.),
    });
    let _ = runtime.handle_input(InputEvent::Ime(ImeEvent::Preedit {
        text: "xy".into(),
        selection: None,
    }));
    assert_eq!(first.preedit().as_deref(), Some("xy"));
    // Moving focus retires the composition's client: the orphaned
    // preedit clears on its own editor instead of lingering, and the
    // newly focused field holds none.
    let _ = runtime.handle_input(InputEvent::Pointer {
        phase: incular_core::PointerPhase::Down,
        position: Offset::new(5., 40.),
    });
    assert_eq!(first.preedit(), None);
    assert_eq!(second.preedit(), None);
    // The following commit belongs to no open composition, so it
    // applies to the focused field directly; the first field is
    // untouched.
    let _ = runtime.handle_input(InputEvent::Ime(ImeEvent::Commit("zz".into())));
    assert_eq!(first.text(), "aa");
    assert!(second.text().contains("zz"));
}

#[test]
fn ime_commit_without_preedit_applies_to_focused_field() {
    let controller = TextEditingController::with_text("ab");
    let mut runtime = mount_focused(controller.clone(), |field| field.size(Size::new(180., 32.)));
    let _ = runtime.handle_input(InputEvent::Ime(ImeEvent::Commit("xy".into())));
    assert!(controller.text().contains("xy"));
    assert_eq!(controller.preedit(), None);
}

#[test]
fn ime_end_cancels_preedit_without_text_change() {
    let controller = TextEditingController::with_text("ab");
    let mut runtime = mount_focused(controller.clone(), |field| field.size(Size::new(180., 32.)));
    let _ = runtime.handle_input(InputEvent::Ime(ImeEvent::Preedit {
        text: "xy".into(),
        selection: None,
    }));
    assert_eq!(controller.preedit().as_deref(), Some("xy"));
    let _ = runtime.handle_input(InputEvent::Ime(ImeEvent::End));
    assert_eq!(controller.preedit(), None);
    assert_eq!(controller.text(), "ab");
}

#[test]
fn ime_controller_replacement_cancels_composition() {
    let first = TextEditingController::with_text("ab");
    let replacement = TextEditingController::new();
    let mut runtime = mount_focused(first.clone(), |field| field.size(Size::new(180., 32.)));
    let _ = runtime.handle_input(InputEvent::Ime(ImeEvent::Preedit {
        text: "xy".into(),
        selection: None,
    }));
    assert_eq!(first.preedit().as_deref(), Some("xy"));
    let field = runtime.focused_element().expect("field stays focused");
    runtime
        .tree_mut()
        .update(
            field,
            Widget::from(
                EditableText::new(replacement.clone())
                    .text_direction(incular_widgets::TextDirection::Ltr)
                    .size(Size::new(180., 32.)),
            ),
        )
        .unwrap();
    runtime
        .run_frame(Constraints::tight(Size::new(180., 100.)))
        .unwrap();
    assert_eq!(first.preedit(), None);
    assert_eq!(first.text(), "ab");
    assert_eq!(replacement.text(), "");
}

#[test]
fn retained_editability_changes_cancel_composition_without_native_events() {
    for read_only in [false, true] {
        let controller = TextEditingController::with_text("ab");
        let mut runtime =
            mount_focused(controller.clone(), |field| field.size(Size::new(180., 32.)));
        let _ = runtime.handle_input(InputEvent::Ime(ImeEvent::Preedit {
            text: "xy".into(),
            selection: None,
        }));
        let field = runtime.focused_element().unwrap();
        runtime
            .tree_mut()
            .update(
                field,
                EditableText::new(controller.clone())
                    .text_direction(incular_widgets::TextDirection::Ltr)
                    .enabled(read_only)
                    .read_only(read_only)
                    .size(Size::new(180., 32.))
                    .into(),
            )
            .unwrap();
        runtime
            .run_frame(Constraints::tight(Size::new(180., 100.)))
            .unwrap();
        assert_eq!(controller.preedit(), None);
        assert_eq!(controller.text(), "ab");
        assert_eq!(runtime.focused_element(), read_only.then_some(field));
        assert_eq!(
            runtime.focus_diagnostics().text_pointer_capture,
            read_only.then_some(field)
        );
    }
}

#[test]
fn ownerless_end_preserves_unrelated_preedit() {
    let controller = TextEditingController::with_text("ab");
    let mut runtime = mount_focused(controller.clone(), |field| field.size(Size::new(180., 32.)));
    controller.set_preedit("application", None);
    let _ = runtime.handle_input(InputEvent::Ime(ImeEvent::End));
    assert_eq!(controller.preedit().as_deref(), Some("application"));
    assert_eq!(controller.text(), "ab");
}

#[test]
fn shutdown_during_composition_cancels_and_clears_focus() {
    let controller = TextEditingController::with_text("ab");
    let mut runtime = mount_focused(controller.clone(), |field| field.size(Size::new(180., 32.)));
    let _ = runtime.handle_input(InputEvent::Ime(ImeEvent::Preedit {
        text: "xy".into(),
        selection: None,
    }));
    assert_eq!(controller.preedit().as_deref(), Some("xy"));
    // Window close retires focus through the single focus owner, which
    // cancels the open composition on its own editor: no commit lands,
    // no stale preedit survives, and no focus remains.
    runtime.shutdown();
    assert_eq!(controller.preedit(), None);
    assert_eq!(controller.text(), "ab");
    assert_eq!(runtime.focused_element(), None);
}

#[test]
fn cut_and_paste_follow_editability() {
    let controller = TextEditingController::with_text("hello");
    let mut runtime = mount_and_press(controller.clone(), false, |field| {
        field.size(Size::new(180., 32.))
    });
    controller.set_selection(incular_widgets::internal::TextSelection { base: 0, extent: 5 });
    let mut cut = key_down(Code::KeyX);
    cut.modifiers = Modifiers::CONTROL;
    let _ = runtime.handle_input(InputEvent::Key(cut));
    assert_eq!(controller.text(), "hello");
    let mut paste = key_down(Code::KeyV);
    paste.modifiers = Modifiers::CONTROL;
    let _ = runtime.handle_input(InputEvent::Key(paste));
    assert_eq!(controller.text(), "hello");
}

#[test]
fn a_retired_host_client_cannot_edit_or_submit_the_next_editor() {
    use std::{cell::Cell, rc::Rc};

    use incular_platform::TextInputCommand;
    use incular_widgets::{Column, FocusNode, TextDirection};

    let first_text = TextEditingController::with_text("a");
    let next_text = TextEditingController::with_text("b");
    let first = FocusNode::new();
    let next = FocusNode::new();
    let submissions = Rc::new(Cell::new(0));
    let next_submissions = submissions.clone();
    let mut runtime = Runtime::new(Widget::from(Column::new([
        Widget::from(
            EditableText::new(first_text.clone())
                .focus_node(first.clone())
                .text_direction(TextDirection::Ltr)
                .size(Size::new(160., 30.)),
        ),
        Widget::from(
            EditableText::new(next_text.clone())
                .focus_node(next.clone())
                .text_direction(TextDirection::Ltr)
                .size(Size::new(160., 30.))
                .on_submit(move |_| next_submissions.set(next_submissions.get() + 1)),
        ),
    ])))
    .unwrap();
    let bounds = Constraints::tight(Size::new(180., 100.));
    let attached = |runtime: &mut Runtime| {
        runtime
            .take_text_input_commands()
            .into_iter()
            .find_map(|command| match command {
                TextInputCommand::SetClient { configuration, .. } => Some(configuration.client),
                _ => None,
            })
            .expect("host editor connection")
    };

    runtime.run_frame(bounds).unwrap();
    first.request_focus();
    runtime.run_frame(bounds).unwrap();
    let old_client = attached(&mut runtime);
    assert!(first.has_primary_focus());

    next.request_focus();
    runtime.run_frame(bounds).unwrap();
    let current = attached(&mut runtime);
    assert_ne!(old_client, current);
    assert!(next.has_primary_focus());
    let editing_state = |text: &str| TextInputState {
        text: text.into(),
        selection_start: text.len(),
        selection_end: text.len(),
        composing: None,
    };

    let mut ongoing = editing_state("b");
    ongoing.composing = Some((0, 1));
    let _ = runtime.handle_platform_event(PlatformEvent::TextEditingStateForClient {
        client: current,
        state: ongoing,
    });
    let current_composing = next_text.value().composing;
    assert!(current_composing.is_some());

    let _ = runtime.handle_platform_event(PlatformEvent::TextEditingStateForClient {
        client: old_client,
        state: editing_state("late"),
    });
    let _ = runtime.handle_platform_event(PlatformEvent::TextInputActionForClient {
        client: old_client,
        action: TextInputAction::Done,
    });
    assert_eq!(first_text.text(), "a");
    assert_eq!(next_text.text(), "b");
    assert_eq!(next_text.value().composing, current_composing);
    assert_eq!(submissions.get(), 0);
    assert!(next.has_primary_focus());

    let _ = runtime.handle_platform_event(PlatformEvent::TextEditingStateForClient {
        client: current,
        state: editing_state("new🙂"),
    });
    assert_eq!(next_text.text(), "new🙂");
    let _ = runtime.handle_platform_event(PlatformEvent::TextInputActionForClient {
        client: current,
        action: TextInputAction::Done,
    });
    assert_eq!(submissions.get(), 1);

    first.request_focus();
    runtime.run_frame(bounds).unwrap();
    let reopened = attached(&mut runtime);
    assert_ne!(old_client, reopened);
    assert_ne!(current, reopened);
    let _ = runtime.handle_platform_event(PlatformEvent::TextEditingStateForClient {
        client: old_client,
        state: editing_state("late on the same editor"),
    });
    assert_eq!(first_text.text(), "a");
    let _ = runtime.handle_platform_event(PlatformEvent::TextEditingStateForClient {
        client: reopened,
        state: editing_state("fresh"),
    });
    assert_eq!(first_text.text(), "fresh");

    // An IME or synthesized keyboard event must be checked after settling
    // pending focus too. The widget focus changes before either event can
    // be dispatched to the editor.
    next.request_focus();
    let _ = runtime.handle_platform_event(PlatformEvent::TextInputForClient {
        client: reopened,
        input: InputEvent::Ime(ImeEvent::Commit("late".into())),
    });
    let _ = runtime.handle_platform_event(PlatformEvent::TextInputForClient {
        client: reopened,
        input: InputEvent::Key(key_down(Code::Backspace)),
    });
    assert!(next.has_primary_focus());
    assert_eq!(first_text.text(), "fresh");
    assert_eq!(next_text.text(), "new🙂");
    runtime.run_frame(bounds).unwrap();
    let latest = attached(&mut runtime);
    let _ = runtime.handle_platform_event(PlatformEvent::TextInputForClient {
        client: latest,
        input: InputEvent::Ime(ImeEvent::Commit("valid".into())),
    });
    assert!(next_text.text().contains("valid"));
}

#[test]
fn routed_window_edits_keep_the_native_connection_identity() {
    use incular_platform::{TextInputCommand, WindowEvent, WindowLifecycle};
    use incular_runtime::Application;
    use incular_widgets::{Column, FocusNode, TextDirection};

    let a = TextEditingController::with_text("a");
    let b = TextEditingController::with_text("b");
    let a_focus = FocusNode::new();
    let b_focus = FocusNode::new();
    let field = |text: &TextEditingController, focus: &FocusNode| {
        Widget::from(
            EditableText::new(text.clone())
                .focus_node(focus.clone())
                .text_direction(TextDirection::Ltr)
                .size(Size::new(160., 30.)),
        )
    };
    let root = Widget::from(Column::new([field(&a, &a_focus), field(&b, &b_focus)]));
    let mut app = Application::new(move |_| root.clone()).unwrap();
    let window = app.primary_window();
    let frame = |app: &mut Application| {
        app.run_window_frame_at(
            window,
            Constraints::tight(Size::new(180., 100.)),
            std::time::Instant::now(),
        )
        .unwrap();
    };
    app.handle_window_event(WindowEvent::lifecycle(window, WindowLifecycle::Focused));
    frame(&mut app);
    let connect = |app: &mut Application, focus: &FocusNode| {
        focus.request_focus();
        frame(app);
        app.take_window_text_input_commands(window)
            .into_iter()
            .find_map(|command| match command {
                TextInputCommand::SetClient { configuration, .. } => Some(configuration.client),
                _ => None,
            })
            .expect("the window opens the editor's client")
    };
    let retired = connect(&mut app, &a_focus);
    let current = connect(&mut app, &b_focus);
    assert_ne!(retired, current);
    for (client, proposed, expected) in [(retired, "late", "b"), (current, "accepted", "accepted")]
    {
        app.handle_window_event(WindowEvent::platform(
            window,
            PlatformEvent::TextEditingStateForClient {
                client,
                state: TextInputState {
                    text: proposed.into(),
                    selection_start: proposed.len(),
                    selection_end: proposed.len(),
                    composing: None,
                },
            },
        ));
        assert_eq!(a.text(), "a");
        assert_eq!(b.text(), expected);
        assert!(b_focus.has_primary_focus());
    }
    for (client, value, accepted) in [(retired, "late", false), (current, "fresh", true)] {
        app.handle_window_event(WindowEvent::platform(
            window,
            PlatformEvent::TextInputForClient {
                client,
                input: InputEvent::Ime(ImeEvent::Commit(value.into())),
            },
        ));
        assert_eq!(b.text().contains(value), accepted);
        assert_eq!(a.text(), "a");
    }
}
