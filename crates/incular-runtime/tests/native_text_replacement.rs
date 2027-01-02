//! Real mounted editor path for client-scoped native UTF-16 replacements.
use incular_config::Constraints;
use incular_core::{InputEvent, Offset, PointerPhase, Size};
use incular_platform::{
    PlatformEvent, TextInputClientId, TextInputCommand, TextInputReplacement, TextInputState,
};
use incular_runtime::Runtime;
use incular_text::TextSelection;
use incular_widgets::{EditableText, TextDirection, internal::TextEditingController};

fn constraints() -> Constraints {
    Constraints::tight(Size::new(240., 60.))
}

fn mount(controller: &TextEditingController, build: impl FnOnce(EditableText) -> EditableText) -> Runtime {
    let mut runtime = Runtime::new(build(EditableText::new(controller.clone()).text_direction(TextDirection::Ltr)).into()).unwrap();
    runtime.run_frame(constraints()).unwrap();
    for phase in [PointerPhase::Down, PointerPhase::Up] {
        let _ = runtime.handle_input(InputEvent::Pointer { phase, position: Offset::new(8., 8.) });
    }
    runtime.run_frame(constraints()).unwrap();
    runtime
}

fn latest_attachment(commands: Vec<TextInputCommand>) -> (TextInputClientId, TextInputState) {
    let mut attachment = None;
    for command in commands {
        match command {
            TextInputCommand::SetClient { configuration, state, .. } => {
                attachment = Some((configuration.client, state));
            }
            TextInputCommand::Update { client, state } => {
                if attachment.as_ref().is_some_and(|(id, _)| *id == client) {
                    attachment = Some((client, state));
                }
            }
            _ => {}
        }
    }
    attachment.expect("focused editor has native client")
}

fn attached(runtime: &mut Runtime) -> (TextInputClientId, TextInputState) {
    latest_attachment(runtime.take_text_input_commands())
}

fn dispatch(runtime: &mut Runtime, client: TextInputClientId, replacement: TextInputReplacement) {
    runtime.handle_platform_event(PlatformEvent::TextInputReplacementForClient { client, replacement: Box::new(replacement) });
}

#[test]
fn exact_utf16_replacement_preserves_neighbors_and_final_caret() {
    let controller = TextEditingController::with_text("A🙂teh B");
    let mut runtime = mount(&controller, |field| field);
    let (client, expected) = attached(&mut runtime);
    let replacement = TextInputReplacement {
        expected,
        range: (3, 6),
        text: "the".into(),
        selection: (6, 6),
        composing: None,
    };
    dispatch(&mut runtime, client, replacement.clone());
    assert_eq!(controller.text(), "A🙂the B");
    assert_eq!(controller.selection(), TextSelection::collapsed(8));
    dispatch(&mut runtime, client, replacement);
    assert_eq!(controller.text(), "A🙂the B");
}

#[test]
fn malformed_stale_and_wrong_client_edits_never_mutate() {
    let controller = TextEditingController::with_text("a🙂b");
    let mut runtime = mount(&controller, |field| field);
    let (client, expected) = attached(&mut runtime);
    let replacement = TextInputReplacement {
        expected,
        range: (2, 3),
        text: "x".into(),
        selection: (3, 3),
        composing: None,
    };
    dispatch(&mut runtime, client, replacement.clone());
    assert_eq!(controller.text(), "a🙂b");
    let mut correct = replacement;
    correct.range = (1, 3);
    correct.selection = (2, 2);
    dispatch(&mut runtime, TextInputClientId::new(client.get() + 1), correct.clone());
    assert_eq!(controller.text(), "a🙂b");
    let changed_selection = if correct.expected.selection_start == 6 { 0 } else { 6 };
    controller.set_selection(TextSelection::collapsed(changed_selection));
    dispatch(&mut runtime, client, correct);
    assert_eq!(controller.text(), "a🙂b");
    assert!(runtime.take_text_input_commands().iter().any(|command| matches!(command,
        TextInputCommand::SetClient { state, .. } if state.selection_end == changed_selection
    )));
}

#[test]
fn composition_edits_commit_exactly_once_and_password_is_private() {
    let controller = TextEditingController::with_text("a");
    let mut runtime = mount(&controller, |field| field);
    let (client, expected) = attached(&mut runtime);
    let marked = TextInputReplacement {
        expected,
        range: (1, 1),
        text: "に".into(),
        selection: (2, 2),
        composing: Some((1, 2)),
    };
    let next = marked.apply().unwrap();
    dispatch(&mut runtime, client, marked);
    assert_eq!(controller.text(), "aに");
    let committed = TextInputReplacement {
        expected: next,
        range: (1, 2),
        text: "日本".into(),
        selection: (3, 3),
        composing: None,
    };
    dispatch(&mut runtime, client, committed.clone());
    assert_eq!(controller.text(), "a日本");
    assert!(controller.composing().is_none());
    dispatch(&mut runtime, client, committed);
    assert_eq!(controller.text(), "a日本");

    let private = TextEditingController::with_text("private");
    let mut private_runtime = mount(&private, |field| field.obscure_text(true));
    let (client, expected) = attached(&mut private_runtime);
    dispatch(&mut private_runtime, client, TextInputReplacement {
        expected,
        range: (0, 7),
        text: "x".into(),
        selection: (1, 1),
        composing: None,
    });
    assert_eq!(private.text(), "private");
    private_runtime.handle_platform_event(PlatformEvent::TextInputForClient {
        client,
        input: InputEvent::Ime(incular_core::ImeEvent::Commit("🙂".into())),
    });
    assert_eq!(private.text().matches("🙂").count(), 1);
    assert_eq!(private.text().replace("🙂", ""), "private");
}

#[test]
fn formatter_rejection_resends_corrected_native_snapshot() {
    use incular_text::TextEditingValue;
    use incular_widgets::TextInputFormatter;

    struct Reject;
    impl TextInputFormatter for Reject {
        fn format_edit_update(&self, old: &TextEditingValue, _: &TextEditingValue) -> TextEditingValue {
            old.clone()
        }
    }

    let controller = TextEditingController::with_text("abc");
    let mut runtime = mount(&controller, |field| field.input_formatter(Reject));
    let (client, expected) = attached(&mut runtime);
    let replacement = TextInputReplacement {
        expected: expected.clone(),
        range: (0, 3),
        text: "xy".into(),
        selection: (2, 2),
        composing: None,
    };
    dispatch(&mut runtime, client, replacement);
    assert_eq!(controller.text(), "abc");
    assert!(runtime.take_text_input_commands().iter().any(|command| matches!(command,
        TextInputCommand::Update { state, .. } | TextInputCommand::SetClient { state, .. } if state == &expected
    )));
}

#[test]
fn application_rejects_replacement_from_an_unfocused_native_window() {
    use incular_platform::{WindowEvent, WindowLifecycle, WindowOptions};
    use incular_runtime::Application;
    use incular_core::time::Instant;
    let controller = TextEditingController::with_text("abc");
    let editor = controller.clone();
    let mut app = Application::new_with_options(WindowOptions::new("Native input"), move |_| {
        EditableText::new(editor.clone()).text_direction(TextDirection::Ltr).into()
    }).unwrap();
    let id = app.primary_window();
    let _ = app.take_native_window_commands();
    app.run_window_frame_at(id, constraints(), Instant::now()).unwrap();
    app.handle_window_event(WindowEvent::lifecycle(id, WindowLifecycle::Focused));
    for phase in [PointerPhase::Down, PointerPhase::Up] {
        app.handle_window_event(WindowEvent::platform(id, PlatformEvent::Input(InputEvent::Pointer {
            phase, position: Offset::new(8., 8.),
        })));
    }
    app.run_window_frame_at(id, constraints(), Instant::now()).unwrap();
    let (client, expected) = app.take_window_text_input_commands(id).into_iter()
        .find_map(|command| match command {
            TextInputCommand::SetClient { configuration, state, .. } => Some((configuration.client, state)),
            _ => None,
        }).unwrap();
    let event = PlatformEvent::TextInputReplacementForClient {
        client,
        replacement: Box::new(TextInputReplacement {
            expected, range: (0, 3), text: "def".into(), selection: (3, 3), composing: None,
        }),
    };
    app.handle_window_event(WindowEvent::lifecycle(id, WindowLifecycle::Unfocused));
    app.handle_window_event(WindowEvent::platform(id, event.clone()));
    assert_eq!(controller.text(), "abc");
    app.handle_window_event(WindowEvent::lifecycle(id, WindowLifecycle::Focused));
    app.refresh_window_text_input(id, false);
    // A renewed client may have a different identity/selection; use the
    // native snapshot that the current editor actually supplies.
    app.refresh_window_text_input(id, true);
    let (client, expected) = app.take_window_text_input_commands(id).into_iter().rev()
        .find_map(|command| match command {
            TextInputCommand::SetClient { configuration, state, .. } => Some((configuration.client, state)),
            _ => None,
        }).unwrap();
    app.handle_window_event(WindowEvent::platform(id, PlatformEvent::TextInputReplacementForClient {
        client, replacement: Box::new(TextInputReplacement {
            expected, range: (0, 3), text: "def".into(), selection: (3, 3), composing: None,
        }),
    }));
    assert_eq!(controller.text(), "def");
}

#[test]
fn mac_controller_replacement_with_identical_value_retires_the_native_client() {
    use incular_widgets::FocusNode;
    use incular_runtime::TextShortcutPlatform;

    let first = TextEditingController::with_text("abc");
    let second = TextEditingController::with_text("abc");
    let focus = FocusNode::new();
    let field = |controller: &TextEditingController| {
        EditableText::new(controller.clone())
            .text_direction(TextDirection::Ltr)
            .focus_node(focus.clone())
            .autofocus(true)
            .into()
    };
    let mut runtime = Runtime::new(field(&first)).unwrap();
    runtime.set_text_shortcut_platform(TextShortcutPlatform::MacOs);
    runtime.run_frame(constraints()).unwrap();
    let (old_client, expected) = attached(&mut runtime);
    let target = runtime.focused_element().unwrap();
    second.set_selection(first.selection());
    let edit = TextInputReplacement {
        expected,
        range: (0, 3),
        text: "xyz".into(),
        selection: (3, 3),
        composing: None,
    };
    runtime.tree_mut().update(target, field(&second)).unwrap();
    dispatch(&mut runtime, old_client, edit.clone());
    assert_eq!(second.text(), "abc");
    runtime.run_frame(constraints()).unwrap();
    let (client, expected) = attached(&mut runtime);
    assert_ne!(client, old_client);
    dispatch(&mut runtime, old_client, edit);
    assert_eq!(second.text(), "abc");
    dispatch(&mut runtime, client, TextInputReplacement {
        expected, range: (0, 3), text: "xyz".into(), selection: (3, 3), composing: None,
    });
    assert_eq!(second.text(), "xyz");
    assert_eq!(first.text(), "abc");
}

#[test]
fn focus_switch_cannot_retarget_a_native_edit_to_an_identical_field() {
    use incular_widgets::{Column, FocusNode, Widget};
    let first = TextEditingController::with_text("abc");
    let second = TextEditingController::with_text("abc");
    let a = FocusNode::new();
    let b = FocusNode::new();
    let mut runtime = Runtime::new(Column::new([
        Widget::from(EditableText::new(first.clone()).text_direction(TextDirection::Ltr).focus_node(a.clone()).size(Size::new(240., 30.))),
        Widget::from(EditableText::new(second.clone()).text_direction(TextDirection::Ltr).focus_node(b.clone()).size(Size::new(240., 30.))),
    ]).into()).unwrap();
    runtime.run_frame(constraints()).unwrap();
    a.request_focus();
    runtime.run_frame(constraints()).unwrap();
    let (old_client, expected) = attached(&mut runtime);
    let old = TextInputReplacement {
        expected, range: (0, 3), text: "xyz".into(), selection: (3, 3), composing: None,
    };
    b.request_focus();
    runtime.run_frame(constraints()).unwrap();
    let (new_client, expected) = attached(&mut runtime);
    assert_ne!(old_client, new_client);
    dispatch(&mut runtime, old_client, old);
    assert_eq!(first.text(), "abc");
    assert_eq!(second.text(), "abc");
    dispatch(&mut runtime, new_client, TextInputReplacement {
        expected, range: (0, 3), text: "xyz".into(), selection: (3, 3), composing: None,
    });
    assert_eq!(second.text(), "xyz");
}
