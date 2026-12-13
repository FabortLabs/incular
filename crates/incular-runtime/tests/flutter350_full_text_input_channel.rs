use incular_config::{Constraints, TextDirection};
use incular_core::Size;
use incular_platform::{TextInputClientId, TextInputCommand};
use incular_runtime::{FlutterTextInputEditingError, Runtime, TextShortcutPlatform};
use incular_text::{TextEditingController, TextEditingValue, TextRange, TextSelection};
use incular_widgets::{Column, EditableText, FocusNode, Widget};
use serde_json::{Value, json};

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(180., 80.)))
        .unwrap();
}

fn attached(runtime: &mut Runtime) -> TextInputClientId {
    runtime
        .take_text_input_commands()
        .into_iter()
        .find_map(|command| match command {
            TextInputCommand::SetClient { configuration, .. } => Some(configuration.client),
            _ => None,
        })
        .unwrap()
}

fn field(controller: &TextEditingController, node: &FocusNode, autofocus: bool) -> EditableText {
    EditableText::new(controller.clone())
        .focus_node(node.clone())
        .autofocus(autofocus)
        .text_direction(TextDirection::Ltr)
        .size(Size::new(180., 40.))
}

fn update(sender: Value, state: Value) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "method": "TextInputClient.updateEditingState",
        "args": [sender, state],
    }))
    .unwrap()
}

#[test]
fn invalid_utf16_ranges_are_reported_and_leave_the_mounted_editing_state_unchanged() {
    let node = FocusNode::new();
    let text = TextEditingController::with_text("test3");
    let mut runtime = Runtime::new(field(&text, &node, true).into()).unwrap();
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Android);
    frame(&mut runtime);
    let client = attached(&mut runtime);
    assert!(node.has_primary_focus());

    let baseline = text.with_value(Clone::clone);
    let invalid = json!({"text":"1", "selectionBase":2, "selectionExtent":3});
    let error = runtime
        .handle_flutter_text_input_editing_call(&update(json!(client.get()), invalid.clone()))
        .unwrap_err();
    assert!(matches!(
        error,
        FlutterTextInputEditingError::OutOfRange {
            range: "selection",
            edge: "start",
            offset: 2,
            length: 1
        }
    ));
    assert!(
        error
            .to_string()
            .contains("Range start 2 is out of text of length 1")
    );
    assert!(
        error
            .to_string()
            .contains("range.start >= 0 && range.start <= text.length")
    );
    let debug_override =
        runtime.handle_flutter_text_input_editing_call(&update(json!(-1), invalid));
    if cfg!(debug_assertions) {
        assert!(matches!(
            debug_override,
            Err(FlutterTextInputEditingError::OutOfRange { .. })
        ));
    } else {
        assert_eq!(debug_override.unwrap(), Some(false));
    }

    let split_start = update(
        json!(client.get()),
        json!({"text":"a😀z", "selectionBase":2, "selectionExtent":5}),
    );
    assert!(matches!(
        runtime.handle_flutter_text_input_editing_call(&split_start),
        Err(FlutterTextInputEditingError::OutOfRange {
            range: "selection",
            edge: "end",
            offset: 5,
            length: 4,
        }),
    ));

    for invalid in [
        json!({"text":"a😀z", "selectionBase":2, "selectionExtent":5}),
        json!({"text":"private-value", "selectionBase":-1, "selectionExtent":1}),
        json!({"text":"private-value", "composingBase":3, "composingExtent":2}),
        json!({"text":"private-value", "selectionAffinity":17}),
        json!({"text":"private-value", "selectionIsDirectional":"true"}),
    ] {
        let error = runtime
            .handle_flutter_text_input_editing_call(&update(json!(client.get()), invalid))
            .unwrap_err();
        assert!(!error.to_string().contains("private-value"));
        assert!(!error.to_string().contains("😀"));
    }
    frame(&mut runtime);
    assert_eq!(text.with_value(Clone::clone), baseline);
    assert!(node.has_primary_focus());
    assert!(
        !runtime
            .take_text_input_commands()
            .iter()
            .any(|cmd| matches!(cmd, TextInputCommand::Update { .. }))
    );
}

#[test]
fn reversed_selections_and_composition_convert_to_bytes_without_echoing_the_host_state() {
    let node = FocusNode::new();
    let controller = TextEditingController::with_text("test3");
    let mut runtime = Runtime::new(field(&controller, &node, true).into()).unwrap();
    // This case checks the collapsed-caret policy. Desktop select-all
    // on an unset selection has its own exact mounted replay.
    runtime.set_text_target_platform(incular_config::TargetPlatform::Android);
    frame(&mut runtime);
    let client = attached(&mut runtime);
    let state = json!({
        "text":"a😀z",
        "selectionBase":3, "selectionExtent":1,
        "selectionAffinity":"TextAffinity.upstream", "selectionIsDirectional":true,
        "composingBase":1, "composingExtent":3
    });
    assert_eq!(
        runtime
            .handle_flutter_text_input_editing_call(&update(json!(client.get()), state))
            .unwrap(),
        Some(true)
    );
    let actual = controller.with_value(Clone::clone);
    assert_eq!(actual.text, "a😀z");
    assert_eq!(actual.selection, TextSelection::new(5, 1));
    assert_eq!(actual.composing, Some(TextRange::new(1, 5)));
    assert_eq!(
        controller.caret_affinity(),
        incular_text::TextAffinity::Upstream
    );
    assert!(controller.selection_is_directional());
    frame(&mut runtime);
    assert!(
        !runtime
            .take_text_input_commands()
            .iter()
            .any(|cmd| matches!(cmd, TextInputCommand::Update { .. }))
    );

    assert_eq!(
        runtime
            .handle_flutter_text_input_editing_call(&update(
                json!(client.get()),
                json!({"text":"é"})
            ))
            .unwrap(),
        Some(true)
    );
    let actual = controller.with_value(Clone::clone);
    assert_eq!(actual.selection, TextSelection::collapsed(2));
    assert_eq!(actual.composing, None);
}

#[test]
fn stale_connections_are_rejected_before_their_state_is_decoded() {
    let left_text = TextEditingController::with_text("left");
    let right_text = TextEditingController::with_text("right");
    let left = FocusNode::new();
    let right = FocusNode::new();
    let scene = Column::new([
        Widget::from(field(&left_text, &left, true)),
        field(&right_text, &right, false).into(),
    ]);
    let mut runtime = Runtime::new(scene.into()).unwrap();
    frame(&mut runtime);
    let old = attached(&mut runtime);
    right.request_focus();
    frame(&mut runtime);
    let new = attached(&mut runtime);
    assert_ne!(old, new);
    assert_eq!(
        runtime
            .handle_flutter_text_input_editing_call(&update(json!(old.get()), Value::Null))
            .unwrap(),
        Some(false)
    );
    assert!(matches!(
        runtime.handle_flutter_text_input_editing_call(&update(json!(new.get()), Value::Null)),
        Err(FlutterTextInputEditingError::InvalidArguments)
    ));
    assert_eq!(
        runtime
            .handle_flutter_text_input_editing_call(
                br#"{"method":"TextInputClient.performAction","args":null}"#
            )
            .unwrap(),
        None
    );
    assert_eq!(left_text.text(), "left");
    assert_eq!(right_text.text(), "right");
    assert!(right.has_primary_focus());
}

#[test]
fn a_full_edit_only_trusts_affinity_when_the_text_or_selection_origin_changes() {
    use incular_text::TextAffinity;

    let focus = FocusNode::new();
    let controller = TextEditingController::with_text("first line");
    controller.set_selection(TextSelection::collapsed(1));
    let format_calls = std::rc::Rc::new(std::cell::Cell::new(0));
    let _formatter = controller.register_edit_transform({
        let count = format_calls.clone();
        move |_, incoming| {
            count.set(count.get() + 1);
            incoming.clone()
        }
    });
    let mut runtime = Runtime::new(field(&controller, &focus, true).into()).unwrap();
    frame(&mut runtime);
    let client = attached(&mut runtime);
    let set = |runtime: &mut Runtime, text: &str, offset, affinity| {
        assert_eq!(
            runtime
                .handle_flutter_text_input_editing_call(&update(
                    json!(client.get()),
                    json!({
                        "text": text,
                        "selectionBase": offset,
                        "selectionExtent": offset,
                        "selectionAffinity": affinity,
                    }),
                ))
                .unwrap(),
            Some(true)
        );
    };

    set(&mut runtime, "first line", 2, "TextAffinity.upstream");
    assert_eq!(controller.selection(), TextSelection::collapsed(2));
    assert_eq!(controller.caret_affinity(), TextAffinity::Upstream);
    let revision = controller.revisions();
    set(&mut runtime, "first line", 2, "TextAffinity.downstream");
    assert_eq!(controller.caret_affinity(), TextAffinity::Upstream);
    assert_eq!(
        controller.revisions(),
        revision,
        "no redundant caret mutation"
    );
    assert_eq!(format_calls.get(), 0);
    set(&mut runtime, "First line", 2, "TextAffinity.downstream");
    assert_eq!(controller.text(), "First line");
    assert_eq!(format_calls.get(), 1);
    assert_eq!(controller.caret_affinity(), TextAffinity::Downstream);

    set(&mut runtime, "First line", 3, "TextAffinity.upstream");
    assert_eq!(controller.caret_affinity(), TextAffinity::Upstream);
    // Unrecognized string names follow TextEditingValue.fromJSON's default.
    set(&mut runtime, "First line", 4, "unknown");
    assert_eq!(controller.selection(), TextSelection::collapsed(4));
    assert_eq!(controller.caret_affinity(), TextAffinity::Downstream);
    frame(&mut runtime);
    assert!(
        !runtime
            .take_text_input_commands()
            .iter()
            .any(|command| matches!(command, TextInputCommand::Update { .. }))
    );
}

#[test]
fn physical_keys_and_native_typed_text_report_user_selection_changes() {
    use incular_core::{Code, InputEvent, KeyboardEvent, KeyboardKey, Modifiers, NamedKey};
    use incular_text::SelectionChangedCause::Keyboard;
    use std::{cell::RefCell, rc::Rc};

    let focus = FocusNode::new();
    let controller = TextEditingController::with_text("abcdef");
    controller.set_selection(TextSelection::collapsed(2));
    let log = Rc::new(RefCell::new(Vec::new()));
    let editor = field(&controller, &focus, true).on_selection_changed({
        let log = log.clone();
        move |selection, cause| log.borrow_mut().push((selection, cause))
    });
    let mut runtime = Runtime::new(editor.into()).unwrap();
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Linux);
    frame(&mut runtime);
    assert!(focus.has_primary_focus());
    assert!(log.borrow().is_empty());
    let right = |runtime: &mut Runtime, modifiers| {
        let key = KeyboardKey::Named(NamedKey::ArrowRight);
        let _ = runtime.dispatch_keyboard_event(KeyboardEvent {
            modifiers,
            ..KeyboardEvent::key_down(key.clone(), Code::ArrowRight)
        });
        let _ = runtime.dispatch_keyboard_event(KeyboardEvent {
            modifiers,
            ..KeyboardEvent::key_up(key, Code::ArrowRight)
        });
    };

    right(&mut runtime, Modifiers::empty());
    assert_eq!(controller.selection(), TextSelection::collapsed(3));
    assert_eq!(*log.borrow(), [(TextSelection::collapsed(3), Keyboard)]);
    right(&mut runtime, Modifiers::SHIFT);
    assert_eq!(controller.selection(), TextSelection::new(3, 4));
    assert_eq!(
        *log.borrow(),
        [
            (TextSelection::collapsed(3), Keyboard),
            (TextSelection::new(3, 4), Keyboard),
        ],
    );

    let _ = runtime.handle_input(InputEvent::Text("X".into()));
    assert_eq!(controller.text(), "abcXef");
    assert_eq!(controller.selection(), TextSelection::collapsed(4));
    assert_eq!(
        log.borrow().last(),
        Some(&(TextSelection::collapsed(4), Keyboard))
    );
    controller.set_selection(TextSelection::collapsed(1));
    frame(&mut runtime);
    assert_eq!(log.borrow().len(), 3, "programmatic changes are silent");
}

#[test]
fn live_interactive_selection_updates_the_existing_keyboard_client_without_showing_it_again() {
    let focus = FocusNode::new();
    let controller = TextEditingController::with_text("test");
    controller.set_selection(TextSelection::collapsed(2));
    let build = |enabled| {
        field(&controller, &focus, true)
            .max_lines(None)
            .enable_interactive_selection(enabled)
    };
    let mut runtime = Runtime::new(build(true).into()).unwrap();
    frame(&mut runtime);
    let attached = |commands: Vec<TextInputCommand>| {
        commands
            .into_iter()
            .find_map(|command| match command {
                TextInputCommand::SetClient {
                    configuration,
                    state,
                    ..
                } => Some((configuration, state)),
                _ => None,
            })
            .unwrap()
    };
    let (initial, value) = attached(runtime.take_text_input_commands());
    assert!(initial.traits.enable_interactive_selection);
    assert!(initial.multiline);
    let field = runtime.focused_element().unwrap();

    runtime.schedule_update(field, build(false).into()).unwrap();
    frame(&mut runtime);
    let commands = runtime.take_text_input_commands();
    assert!(!commands.iter().any(|command| matches!(
        command,
        TextInputCommand::Show { .. }
            | TextInputCommand::Hide { .. }
            | TextInputCommand::Clear { .. }
    )));
    let (updated, latest_value) = attached(commands);
    assert_eq!(updated.client, initial.client);
    assert!(!updated.traits.enable_interactive_selection);
    assert_eq!(latest_value, value);
    assert_eq!(runtime.focused_element(), Some(field));
    assert!(focus.has_primary_focus());

    frame(&mut runtime);
    assert!(runtime.take_text_input_commands().is_empty());
}

#[test]
fn a_platform_text_edit_notifies_selection_before_on_changed() {
    use incular_core::InputEvent;
    use incular_text::SelectionChangedCause;
    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
    };

    let focus = FocusNode::new();
    let controller = TextEditingController::with_text("hi");
    controller.set_selection(TextSelection::collapsed(2));
    let calls = Rc::new(RefCell::new(Vec::new()));
    let restore = Rc::new(Cell::new(false));
    let editor = field(&controller, &focus, true)
        .on_selection_changed({
            let calls = calls.clone();
            let restore = restore.clone();
            let controller = controller.clone();
            move |selection, cause| {
                assert_eq!(cause, SelectionChangedCause::Keyboard);
                calls
                    .borrow_mut()
                    .push(format!("selection:{}", selection.extent));
                if restore.get() {
                    controller.set_value(
                        incular_text::TextEditingValue::new("hello")
                            .with_selection(TextSelection::collapsed(5)),
                    );
                }
            }
        })
        .on_changed({
            let calls = calls.clone();
            move |text| calls.borrow_mut().push(format!("text:{text}"))
        });
    let mut runtime = Runtime::new(editor.into()).unwrap();
    frame(&mut runtime);
    let client = attached(&mut runtime);
    assert!(calls.borrow().is_empty());

    let message = update(
        json!(client.get()),
        json!({"text":"hello","selectionBase":5,"selectionExtent":5}),
    );
    assert_eq!(
        runtime
            .handle_flutter_text_input_editing_call(&message)
            .unwrap(),
        Some(true)
    );
    assert_eq!(calls.borrow().as_slice(), &["selection:5", "text:hello"]);

    calls.borrow_mut().clear();
    let _ = runtime.handle_input(InputEvent::Text("!".into()));
    assert_eq!(calls.borrow().as_slice(), &["selection:6", "text:hello!"]);

    controller.set_value(
        incular_text::TextEditingValue::new("hello").with_selection(TextSelection::collapsed(5)),
    );
    restore.set(true);
    calls.borrow_mut().clear();
    let message = update(
        json!(client.get()),
        json!({"text":"hello!","selectionBase":6,"selectionExtent":6}),
    );
    assert_eq!(
        runtime
            .handle_flutter_text_input_editing_call(&message)
            .unwrap(),
        Some(true)
    );
    assert_eq!(controller.text(), "hello");
    assert_eq!(calls.borrow().as_slice(), &["selection:6"]);
    frame(&mut runtime);
    assert!(
        runtime
            .take_text_input_commands()
            .iter()
            .any(|command| matches!(
                command, TextInputCommand::Update { state, .. } if &*state.text == "hello"
            ))
    );
}

#[derive(Clone, Copy)]
enum EditOrigin {
    Host,
    UserReplace,
    Controller,
}

fn callback_edits_publish_one_final_value(origin: EditOrigin) {
    use incular_platform::{FlutterTextInputConfiguration, FlutterTextInputControls};
    use incular_text::{SelectionChangedCause, TextEditingValue};
    use incular_widgets::LengthLimitingTextInputFormatter;
    use std::{cell::Cell, rc::Rc};

    let controller = TextEditingController::with_text("initial");
    let focus = FocusNode::new();
    let listener = controller.clone();
    let _listener = controller.observe(move |value| {
        if !value.text.ends_with("listener") {
            listener.set_value(TextEditingValue::new(format!("{} listener", value.text)));
        }
    });
    let on_changed_calls = Rc::new(Cell::new(0));
    let changed = on_changed_calls.clone();
    let editable = field(&controller, &focus, true)
        .max_lines(Some(2))
        .input_formatter(LengthLimitingTextInputFormatter::new(6))
        .on_changed({
            let controller = controller.clone();
            move |_| {
                changed.set(changed.get() + 1);
                controller.set_value(TextEditingValue::new(format!(
                    "{} onChanged",
                    controller.text()
                )));
            }
        });
    let mut runtime = Runtime::new(editable.into()).unwrap();
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Android);
    frame(&mut runtime);
    let client = attached(&mut runtime);
    let target = runtime.focused_element().unwrap();
    let mut controls = FlutterTextInputControls::new(false);
    assert!(controls.attach_existing(client, FlutterTextInputConfiguration::default(), |_| {}));
    assert!(
        runtime
            .publish_flutter_text_input_snapshot(&mut controls)
            .unwrap()
    );
    let _ = controls.take_platform_calls();

    let incoming = "remoteremoteremote";
    let wire_value = |text: &str| {
        json!({
            "text": text,
            "selectionBase": text.len(), "selectionExtent": text.len(),
            "selectionAffinity": "TextAffinity.downstream",
            "selectionIsDirectional": false,
            "composingBase": -1, "composingExtent": -1,
        })
    };
    let send_host = |runtime: &mut Runtime, controls: &mut FlutterTextInputControls, text| {
        let data = update(json!(client.get()), wire_value(text));
        assert_eq!(controls.handle_platform_edit(&data).unwrap(), Some(true));
        assert_eq!(
            runtime
                .handle_flutter_text_input_editing_call(&data)
                .unwrap(),
            Some(true)
        );
    };
    match origin {
        EditOrigin::Host => send_host(&mut runtime, &mut controls, incoming),
        EditOrigin::UserReplace => {
            let range = TextRange::new(0, controller.text().len());
            assert!(runtime.replace_text(target, range, incoming, SelectionChangedCause::Keyboard));
        }
        EditOrigin::Controller => controller.set_text(incoming),
    }
    let expected = match origin {
        EditOrigin::Controller => "remoteremoteremote listener",
        _ => "remote listener onChanged listener",
    };
    assert_eq!(controller.text(), expected);
    assert_eq!(
        on_changed_calls.get(),
        usize::from(!matches!(origin, EditOrigin::Controller))
    );
    assert_eq!(
        controller.selection(),
        TextSelection::collapsed(expected.len())
    );
    frame(&mut runtime);
    assert!(
        runtime
            .publish_flutter_text_input_snapshot(&mut controls)
            .unwrap()
    );
    let calls = controls.take_platform_calls();
    let states: Vec<_> = calls
        .iter()
        .filter(|call| call.method == "TextInput.setEditingState")
        .map(|call| &call.arguments)
        .collect();
    assert_eq!(states, [&wire_value(expected)]);

    if matches!(origin, EditOrigin::Host) {
        send_host(&mut runtime, &mut controls, expected);
        frame(&mut runtime);
        assert_eq!(controller.text(), expected);
        assert_eq!(on_changed_calls.get(), 1);
    }
    assert!(
        !runtime
            .publish_flutter_text_input_snapshot(&mut controls)
            .unwrap()
    );
    assert!(controls.take_platform_calls().is_empty());
}

#[test]
fn host_input_sends_only_the_final_formatted_and_listened_value_without_echo() {
    callback_edits_publish_one_final_value(EditOrigin::Host);
}

#[test]
fn user_replace_sends_only_the_final_formatted_and_listened_value() {
    callback_edits_publish_one_final_value(EditOrigin::UserReplace);
}

#[test]
fn programmatic_text_only_invokes_the_controller_listener_before_publication() {
    callback_edits_publish_one_final_value(EditOrigin::Controller);
}

#[test]
fn a_controllers_reentrant_numeric_listener_can_repair_a_host_edit_and_its_caret() {
    let controller = TextEditingController::new();
    let listener = controller.clone();
    let _listener = controller.observe(move |value| {
        if value.text.parse::<f64>().unwrap_or(0.) > 5.5555 {
            listener.set_value(TextEditingValue::new("5.5555"));
        }
    });
    let focus = FocusNode::new();
    let mut runtime = Runtime::new(field(&controller, &focus, true).into()).unwrap();
    frame(&mut runtime);
    let client = attached(&mut runtime);
    for (text, offset) in [("1", 1), ("12", 2)] {
        let data = update(
            json!(client.get()),
            json!({"text":text, "selectionBase": offset, "selectionExtent": offset}),
        );
        assert_eq!(
            runtime
                .handle_flutter_text_input_editing_call(&data)
                .unwrap(),
            Some(true)
        );
        frame(&mut runtime);
    }
    assert_eq!(controller.text(), "5.5555");
    assert_eq!(controller.selection(), TextSelection::collapsed(6));
}

#[test]
fn controller_listener_changes_value_on_an_unfocused_editable_delegate() {
    const MAX: f64 = 5.5555;
    let controller = TextEditingController::new();
    let listener = controller.clone();
    let _listener = controller.observe(move |value| {
        if value.text.trim().parse::<f64>().unwrap_or(0.) > MAX {
            let limit = MAX.to_string();
            let caret = limit.len();
            listener.set_text(limit);
            listener.set_selection(TextSelection::collapsed(caret));
        }
    });
    let focus = FocusNode::new();
    let mut runtime = Runtime::new(field(&controller, &focus, false).into()).unwrap();
    frame(&mut runtime);
    let target = runtime.tree().root().unwrap();
    assert!(!focus.has_focus());
    for text in ["1", "12"] {
        assert!(runtime.update_editable_value(target, TextEditingValue::new(text)));
        frame(&mut runtime);
        assert!(!focus.has_focus());
        assert!(runtime.take_text_input_commands().is_empty());
    }
    assert_eq!(controller.text(), "5.5555");
    assert_eq!(controller.selection(), TextSelection::collapsed(6));
}

#[test]
fn direct_edit_does_not_change_the_other_editors_attached_input_state() {
    let (other, target) = (
        TextEditingController::with_text("active"),
        TextEditingController::with_text("old"),
    );
    let (other_focus, target_focus) = (FocusNode::new(), FocusNode::new());
    let mut runtime = Runtime::new(
        Column::new([
            field(&other, &other_focus, true).into(),
            Widget::from(field(&target, &target_focus, false)).with_key("direct-target"),
        ])
        .into(),
    )
    .unwrap();
    frame(&mut runtime);
    let _client = attached(&mut runtime);
    let id = runtime
        .tree()
        .element_with_key(&"direct-target".into())
        .unwrap();
    assert!(runtime.update_editable_value(id, TextEditingValue::new("new")));
    frame(&mut runtime);
    assert_eq!(target.text(), "new");
    assert_eq!(other.text(), "active");
    assert!(!target_focus.has_focus() && other_focus.has_primary_focus());
    assert!(
        !runtime
            .take_text_input_commands()
            .iter()
            .any(|command| matches!(
                command,
                TextInputCommand::Update { .. } | TextInputCommand::SetClient { .. }
            ))
    );
}

#[test]
fn direct_edit_of_read_only_field_only_accepts_selection_where_supported() {
    let controller = TextEditingController::with_text("abc");
    let focus = FocusNode::new();
    let mut runtime =
        Runtime::new(field(&controller, &focus, false).read_only(true).into()).unwrap();
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Linux);
    frame(&mut runtime);
    let id = runtime.tree().root().unwrap();
    let edit = TextEditingValue {
        selection: TextSelection::new(0, 2),
        composing: Some(TextRange::new(0, 2)),
        ..TextEditingValue::new("xyz")
    };
    assert!(!runtime.update_editable_value(id, edit.clone()));
    assert_eq!(controller.selection_if_set(), None);

    runtime.set_text_shortcut_platform(TextShortcutPlatform::MacOs);
    assert!(runtime.update_editable_value(id, edit));
    frame(&mut runtime);
    assert_eq!(controller.text(), "abc");
    assert_eq!(controller.selection(), TextSelection::new(0, 2));
    assert_eq!(controller.value().composing, None);
    assert!(!focus.has_focus());
    assert!(runtime.take_text_input_commands().is_empty());
}

#[test]
fn clear_sends_one_empty_wire_value_after_a_host_edit_that_was_not_echoed() {
    use incular_core::{InputEvent, Offset, PointerPhase};
    use incular_platform::{FlutterTextInputConfiguration, FlutterTextInputControls};

    let controller = TextEditingController::new();
    let focus = FocusNode::new();
    let mut runtime = Runtime::new(field(&controller, &focus, false).into()).unwrap();
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Android);
    frame(&mut runtime);
    for phase in [PointerPhase::Down, PointerPhase::Up] {
        let _ = runtime.handle_input(InputEvent::Pointer {
            phase,
            position: Offset::new(10., 12.),
        });
    }
    frame(&mut runtime);
    assert!(focus.has_primary_focus());
    let client = attached(&mut runtime);
    let mut controls = FlutterTextInputControls::new(false);
    assert!(controls.attach_existing(client, FlutterTextInputConfiguration::default(), |_| {}));
    assert!(
        runtime
            .publish_flutter_text_input_snapshot(&mut controls)
            .unwrap()
    );
    let _ = controls.take_platform_calls();

    let host = update(
        json!(client.get()),
        json!({
            "text":"a", "selectionBase":0, "selectionExtent":0,
            "selectionAffinity":"TextAffinity.downstream", "selectionIsDirectional":false,
            "composingBase":-1, "composingExtent":-1,
        }),
    );
    assert_eq!(controls.handle_platform_edit(&host).unwrap(), Some(true));
    assert_eq!(
        runtime
            .handle_flutter_text_input_editing_call(&host)
            .unwrap(),
        Some(true)
    );
    frame(&mut runtime);
    assert_eq!(controller.text(), "a");
    assert!(
        !runtime
            .publish_flutter_text_input_snapshot(&mut controls)
            .unwrap()
    );
    assert!(controls.take_platform_calls().is_empty());

    controller.clear();
    assert!(
        runtime
            .publish_flutter_text_input_snapshot(&mut controls)
            .unwrap()
    );
    let calls = controls.take_platform_calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].method, "TextInput.setEditingState");
    assert_eq!(
        calls[0].arguments,
        json!({
            "text":"", "selectionBase":0, "selectionExtent":0,
            "selectionAffinity":"TextAffinity.downstream", "selectionIsDirectional":false,
            "composingBase":-1, "composingExtent":-1,
        })
    );
    frame(&mut runtime);
    assert!(
        !runtime
            .publish_flutter_text_input_snapshot(&mut controls)
            .unwrap()
    );
    assert!(controls.take_platform_calls().is_empty());
}

#[test]
fn setting_controller_text_to_empty_removes_the_retained_glyphs() {
    use incular_rendering::{DisplayList, PaintCommand};

    let controller = TextEditingController::new();
    let focus = FocusNode::new();
    let mut runtime = Runtime::new(field(&controller, &focus, false).into()).unwrap();
    let constraints = Constraints::tight(Size::new(180., 80.));
    runtime.run_frame(constraints).unwrap();
    controller.set_text("...");
    let glyphs = |paint: &DisplayList| {
        paint
            .expanded()
            .commands()
            .iter()
            .filter_map(|command| match command {
                PaintCommand::GlyphRun { run, .. } => Some(run.glyphs.len()),
                _ => None,
            })
            .sum::<usize>()
    };
    let (visible, _) = runtime.run_frame(constraints).unwrap();
    assert_eq!(glyphs(&visible), 3);
    assert!(!focus.has_focus());

    controller.set_text("");
    let (cleared, _) = runtime.run_frame(constraints).unwrap();
    assert_eq!(glyphs(&cleared), 0);
    assert_eq!(controller.selection_if_set(), None);
    assert!(!focus.has_focus());
}

#[test]
fn a_rejected_remote_edit_is_corrected_on_the_wire_each_time_it_arrives() {
    use incular_platform::{FlutterTextInputConfiguration, FlutterTextInputControls};
    use incular_text::TextEditingValue;
    use incular_widgets::CallbackTextInputFormatter;

    let controller = TextEditingController::new();
    let focus = FocusNode::new();
    let formatter =
        CallbackTextInputFormatter::new(|_: &TextEditingValue, _: &TextEditingValue| {
            TextEditingValue::new("Flutter is the best!")
        });
    let mut runtime = Runtime::new(
        field(&controller, &focus, true)
            .input_formatter(formatter)
            .into(),
    )
    .unwrap();
    frame(&mut runtime);
    let client = attached(&mut runtime);
    let mut controls = FlutterTextInputControls::new(false);
    assert!(controls.attach_existing(client, FlutterTextInputConfiguration::default(), |_| {}));
    assert!(
        runtime
            .publish_flutter_text_input_snapshot(&mut controls)
            .unwrap()
    );
    let _ = controls.take_platform_calls();

    let rejected = "I will be modified by the formatter.";
    let packet = update(
        json!(client.get()),
        json!({
            "text": rejected, "selectionBase": rejected.len(), "selectionExtent": rejected.len(),
        }),
    );
    for _ in 0..2 {
        assert_eq!(controls.handle_platform_edit(&packet).unwrap(), Some(true));
        assert_eq!(
            runtime
                .handle_flutter_text_input_editing_call(&packet)
                .unwrap(),
            Some(true)
        );
        frame(&mut runtime);
        assert!(
            runtime
                .publish_flutter_text_input_snapshot(&mut controls)
                .unwrap()
        );
        let calls = controls.take_platform_calls();
        let states: Vec<_> = calls
            .iter()
            .filter(|call| call.method == "TextInput.setEditingState")
            .collect();
        assert_eq!(states.len(), 1);
        assert_eq!(states[0].arguments["text"], "Flutter is the best!");
        assert_eq!(states[0].arguments["selectionBase"], 20);
        assert_eq!(states[0].arguments["selectionExtent"], 20);
        assert_eq!(controller.text(), "Flutter is the best!");
        assert!(
            !runtime
                .publish_flutter_text_input_snapshot(&mut controls)
                .unwrap()
        );
    }
}

#[test]
fn repeating_a_host_value_after_blur_does_not_reopen_the_keyboard_or_refocus() {
    use incular_platform::{
        FlutterTextInputConfiguration, FlutterTextInputControls, FlutterTextInputWireCall,
    };

    let controller = TextEditingController::new();
    let focus = FocusNode::new();
    let mut runtime = Runtime::new(field(&controller, &focus, true).into()).unwrap();
    frame(&mut runtime);
    let client = attached(&mut runtime);
    assert!(focus.has_primary_focus());
    let mut controls = FlutterTextInputControls::new(false);
    assert!(controls.attach_existing(client, FlutterTextInputConfiguration::default(), |_| {}));
    assert!(
        runtime
            .publish_flutter_text_input_snapshot(&mut controls)
            .unwrap()
    );
    let _ = controls.take_platform_calls();
    let same = update(
        json!(client.get()),
        json!({
            "text": "a", "selectionBase": 0, "selectionExtent": 0,
        }),
    );
    assert_eq!(controls.handle_platform_edit(&same).unwrap(), Some(true));
    assert_eq!(
        runtime
            .handle_flutter_text_input_editing_call(&same)
            .unwrap(),
        Some(true)
    );
    frame(&mut runtime);
    assert!(
        !runtime
            .publish_flutter_text_input_snapshot(&mut controls)
            .unwrap()
    );
    assert!(controls.take_platform_calls().is_empty());
    let _ = runtime.take_text_input_commands();

    focus.unfocus();
    frame(&mut runtime);
    assert!(!focus.has_focus());
    let native = runtime.take_text_input_commands();
    assert!(native.iter().any(|command| matches!(
        command, TextInputCommand::Clear { client: id } if *id == client
    )));
    assert!(controls.close(client));
    assert!(controls.flush_pending_hide());
    assert_eq!(
        controls.take_platform_calls(),
        [
            FlutterTextInputWireCall {
                method: "TextInput.clearClient",
                arguments: Value::Null
            },
            FlutterTextInputWireCall {
                method: "TextInput.hide",
                arguments: Value::Null
            },
        ]
    );

    assert_eq!(controls.handle_platform_edit(&same).unwrap(), Some(false));
    assert_eq!(
        runtime
            .handle_flutter_text_input_editing_call(&same)
            .unwrap(),
        Some(false)
    );
    frame(&mut runtime);
    assert!(!focus.has_focus());
    assert!(runtime.take_text_input_commands().is_empty());
    assert!(
        !runtime
            .publish_flutter_text_input_snapshot(&mut controls)
            .unwrap()
    );
    assert!(controls.take_platform_calls().is_empty());
    assert_eq!(controller.text(), "a");
}

#[test]
fn persian_keyboard_updates_move_the_rtl_caret_left_even_after_trailing_space() {
    let text = TextEditingController::new();
    let node = FocusNode::new();
    let bounds = Constraints::tight(Size::new(800., 600.));
    let mut runtime = Runtime::new(
        EditableText::new(text.clone())
            .focus_node(node.clone())
            .text_direction(TextDirection::Rtl)
            .autofocus(true)
            .into(),
    )
    .unwrap();
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Android);
    runtime.run_frame(bounds).unwrap();
    let client = attached(&mut runtime);
    let editor = runtime.focused_element().unwrap();
    let mut positions = Vec::new();
    for content in ["گ", "گی", "گیگ", "گیگ "] {
        let utf16 = content.encode_utf16().count();
        let editing = json!({
            "text": content,
            "selectionBase": utf16,
            "selectionExtent": utf16,
            "selectionAffinity": "TextAffinity.downstream",
            "composingBase": -1,
            "composingExtent": -1,
        });
        assert_eq!(
            runtime
                .handle_flutter_text_input_editing_call(&update(json!(client.get()), editing))
                .unwrap(),
            Some(true)
        );
        runtime.run_frame(bounds).unwrap();
        assert!(node.has_primary_focus());
        assert_eq!(text.selection(), TextSelection::collapsed(content.len()));
        let caret = runtime
            .tree()
            .editable_local_caret_rect(editor, text.selection().extent, text.caret_affinity())
            .unwrap();
        positions.push(caret.origin.x);
    }
    assert_eq!(text.text(), "گیگ ");
    assert!(
        positions.windows(2).all(|edge| edge[1] < edge[0]),
        "{positions:?}"
    );
}

#[test]
fn a_partial_grapheme_selection_renders_and_exact_split_offsets_round_trip() {
    use incular_platform::{FlutterTextInputConfiguration, FlutterTextInputControls};
    use incular_rendering::PaintCommand;

    const FAMILY: &str = "👨‍👩‍👦";
    let text = TextEditingController::with_text("12345");
    let node = FocusNode::new();
    let mut runtime = Runtime::new(
        field(&text, &node, true)
            .min_lines(Some(2))
            .max_lines(Some(2))
            .text_align(incular_text::TextAlign::Right)
            .into(),
    )
    .unwrap();
    frame(&mut runtime);
    let client = attached(&mut runtime);
    let mut controls = FlutterTextInputControls::new(false);
    assert!(controls.attach_existing(client, FlutterTextInputConfiguration::default(), |_| {}));
    runtime
        .publish_flutter_text_input_snapshot(&mut controls)
        .unwrap();
    controls.take_platform_calls();

    // Offsets 1 and 2 project to the same scalar edge, but the host still
    // owns different selections. Reverse direction must survive as well.
    for (base, extent, projected) in [
        (0, 1, TextSelection::new(0, '👨'.len_utf8())),
        (0, 2, TextSelection::new(0, '👨'.len_utf8())),
        (1, 0, TextSelection::new('👨'.len_utf8(), 0)),
    ] {
        let packet = update(
            json!(client.get()),
            json!({
                "text": FAMILY, "selectionBase": base, "selectionExtent": extent,
                "selectionAffinity": "TextAffinity.downstream", "selectionIsDirectional": true,
                "composingBase": -1, "composingExtent": -1,
            }),
        );
        assert_eq!(controls.handle_platform_edit(&packet).unwrap(), Some(true));
        assert_eq!(
            runtime
                .handle_flutter_text_input_editing_call(&packet)
                .unwrap(),
            Some(true)
        );
        let (display, _) = runtime
            .run_frame(Constraints::tight(Size::new(180., 80.)))
            .unwrap();
        assert_eq!(text.text(), FAMILY);
        assert_eq!(text.selection(), projected);
        let raw = text.flutter_selection();
        assert_eq!((raw.base_offset, raw.extent_offset), (base, extent));
        assert!(raw.is_directional);
        assert!(node.has_primary_focus());
        assert!(display.expanded().commands().iter().any(|command| {
            matches!(command, PaintCommand::GlyphRun { run, .. } if !run.glyphs.is_empty())
        }));
        assert!(
            !runtime
                .publish_flutter_text_input_snapshot(&mut controls)
                .unwrap()
        );
        assert!(controls.take_platform_calls().is_empty());
    }

    let bad_composition = update(
        json!(client.get()),
        json!({
            "text": FAMILY, "selectionBase": 0, "selectionExtent": 1,
            "composingBase": 0, "composingExtent": 1,
        }),
    );
    assert!(matches!(
        runtime.handle_flutter_text_input_editing_call(&bad_composition),
        Err(FlutterTextInputEditingError::SplitScalar {
            range: "composing",
            offset: 1
        })
    ));
    assert_eq!(text.flutter_selection().base_offset, 1);
    assert_eq!(text.flutter_selection().extent_offset, 0);
}

#[test]
fn local_and_remote_values_publish_only_when_the_host_has_a_different_value() {
    use incular_platform::{FlutterTextInputConfiguration, FlutterTextInputControls};
    use incular_text::TextEditingValue;
    use incular_widgets::CallbackTextInputFormatter;

    let editor = TextEditingController::new();
    let focus = FocusNode::new();
    let proposal = "I will be modified by the formatter.";
    let mut runtime = Runtime::new(
        field(&editor, &focus, true)
            .input_formatter(CallbackTextInputFormatter::new(
                move |_: &TextEditingValue, next: &TextEditingValue| {
                    if next.text == proposal {
                        TextEditingValue::new("Flutter is the best!")
                            .with_selection(TextSelection::collapsed(20))
                    } else {
                        next.clone()
                    }
                },
            ))
            .into(),
    )
    .unwrap();
    frame(&mut runtime);
    let client = attached(&mut runtime);
    let mut controls = FlutterTextInputControls::new(false);
    assert!(controls.attach_existing(client, FlutterTextInputConfiguration::default(), |_| {}));
    runtime
        .publish_flutter_text_input_snapshot(&mut controls)
        .unwrap();
    let _ = controls.take_platform_calls();

    let wire = |value: &str| {
        json!({
            "text":value, "selectionBase":value.len(), "selectionExtent":value.len(),
            "selectionAffinity":"TextAffinity.downstream", "selectionIsDirectional":false,
            "composingBase":-1, "composingExtent":-1,
        })
    };
    let host_edit = |runtime: &mut Runtime, controls: &mut FlutterTextInputControls, value| {
        let message = update(json!(client.get()), wire(value));
        assert_eq!(controls.handle_platform_edit(&message).unwrap(), Some(true));
        assert_eq!(
            runtime
                .handle_flutter_text_input_editing_call(&message)
                .unwrap(),
            Some(true)
        );
    };
    let publish =
        |runtime: &Runtime, controls: &mut FlutterTextInputControls, expected: Option<&str>| {
            assert_eq!(
                runtime
                    .publish_flutter_text_input_snapshot(controls)
                    .unwrap(),
                expected.is_some(),
            );
            let calls = controls.take_platform_calls();
            if let Some(expected) = expected {
                assert_eq!(calls.len(), 1);
                assert_eq!(calls[0].method, "TextInput.setEditingState");
                assert_eq!(calls[0].arguments, wire(expected));
            } else {
                assert!(calls.is_empty());
            }
        };

    host_edit(&mut runtime, &mut controls, "a");
    assert_eq!(editor.text(), "a");
    publish(&runtime, &mut controls, None);

    host_edit(&mut runtime, &mut controls, proposal);
    publish(&runtime, &mut controls, Some("Flutter is the best!"));

    for value in ["I love flutter!", proposal] {
        editor.set_value(
            TextEditingValue::new(value).with_selection(TextSelection::collapsed(value.len())),
        );
        publish(&runtime, &mut controls, Some(value));
    }
    publish(&runtime, &mut controls, None);
}

#[test]
fn the_first_keyboard_show_follows_initial_text_and_only_local_follow_ups_are_published() {
    use incular_platform::FlutterTextInputControls;
    use incular_text::TextEditingValue;

    let initial = "flutter is the best!";
    let editor = TextEditingController::with_text(initial);
    let focus = FocusNode::new();
    let mut runtime = Runtime::new(
        field(&editor, &focus, true)
            .max_lines(Some(2))
            .input_type(incular_platform::TextInputType::Text)
            .size(Size::new(100., 75.))
            .into(),
    )
    .unwrap();
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Android);
    frame(&mut runtime);
    let (id, config) = runtime.flutter_text_input_configuration().unwrap();
    let mut controls = FlutterTextInputControls::new(false);
    assert!(controls.attach_existing(id, config, |_| {}));
    assert!(runtime.show_flutter_text_input(id, &mut controls).unwrap());
    let original = controls.take_platform_calls();
    let methods: Vec<_> = original.iter().map(|call| call.method).collect();
    assert_eq!(
        methods,
        [
            "TextInput.setClient",
            "TextInput.setEditableSizeAndTransform",
            "TextInput.setMarkedTextRect",
            "TextInput.setStyle",
            "TextInput.setEditingState",
            "TextInput.show",
            "TextInput.requestAutofill",
            "TextInput.setCaretRect",
        ]
    );
    assert_eq!(original[4].arguments["text"], initial);

    let remote = update(
        json!(id.get()),
        json!({
            "text": "...", "selectionBase":3, "selectionExtent":3,
            "selectionAffinity":"TextAffinity.downstream", "selectionIsDirectional":false,
            "composingBase":-1, "composingExtent":-1,
        }),
    );
    assert_eq!(controls.handle_platform_edit(&remote).unwrap(), Some(true));
    assert_eq!(
        runtime
            .handle_flutter_text_input_editing_call(&remote)
            .unwrap(),
        Some(true)
    );
    assert_eq!(editor.text(), "...");
    assert!(
        !runtime
            .publish_flutter_text_input_snapshot(&mut controls)
            .unwrap()
    );
    assert!(controls.take_platform_calls().is_empty());

    let local = format!("{initial}...");
    editor.set_value(
        TextEditingValue::new(local.clone()).with_selection(TextSelection::collapsed(local.len())),
    );
    assert!(
        runtime
            .publish_flutter_text_input_snapshot(&mut controls)
            .unwrap()
    );
    let calls = controls.take_platform_calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].method, "TextInput.setEditingState");
    assert_eq!(calls[0].arguments["text"], local);
    assert_eq!(calls[0].arguments["selectionBase"], local.len());
    assert_eq!(calls[0].arguments["selectionExtent"], local.len());
    assert!(focus.has_primary_focus());
    assert!(controls.is_attached(id));
}

#[test]
fn nested_wire_batches_leave_all_local_edits_visible_but_send_only_the_last_value() {
    use incular_platform::FlutterTextInputControls;

    let editor = TextEditingController::new();
    let focus = FocusNode::new();
    let mut runtime = Runtime::new(field(&editor, &focus, true).into()).unwrap();
    frame(&mut runtime);
    let (client, config) = runtime.flutter_text_input_configuration().unwrap();
    let mut controls = FlutterTextInputControls::new(false);
    assert!(controls.attach_existing(client, config, |_| {}));
    runtime
        .publish_flutter_text_input_snapshot(&mut controls)
        .unwrap();

    let incoming = update(
        json!(client.get()),
        json!({
            "text":"remote value", "selectionBase":12, "selectionExtent":12,
            "selectionAffinity":"TextAffinity.downstream", "selectionIsDirectional":false,
            "composingBase":-1, "composingExtent":-1,
        }),
    );
    assert_eq!(
        controls.handle_platform_edit(&incoming).unwrap(),
        Some(true)
    );
    assert_eq!(
        runtime
            .handle_flutter_text_input_editing_call(&incoming)
            .unwrap(),
        Some(true)
    );
    assert_eq!(editor.text(), "remote value");
    controls.take_platform_calls();

    let silent = |runtime: &Runtime, controls: &mut FlutterTextInputControls| {
        assert!(
            !runtime
                .publish_flutter_text_input_snapshot(controls)
                .unwrap()
        );
        assert!(controls.take_platform_calls().is_empty());
    };
    runtime
        .batch_flutter_text_input_updates(&mut controls, |runtime, controls| {
            editor.set_text("new change 1");
            assert_eq!(editor.text(), "new change 1");
            silent(runtime, controls);

            runtime
                .batch_flutter_text_input_updates(controls, |runtime, controls| {
                    editor.set_text("new change 2");
                    assert_eq!(editor.text(), "new change 2");
                    silent(runtime, controls);
                })
                .unwrap();
            assert!(controls.take_platform_calls().is_empty());
            silent(runtime, controls);

            editor.set_text("new change 3");
            assert_eq!(editor.text(), "new change 3");
            silent(runtime, controls);
        })
        .unwrap();
    let calls = controls.take_platform_calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].method, "TextInput.setEditingState");
    assert_eq!(calls[0].arguments["text"], "new change 3");
    silent(&runtime, &mut controls);
}

#[test]
fn a_batch_lease_cannot_suppress_a_different_editors_input_connection() {
    use incular_platform::FlutterTextInputControls;

    let [old_text, new_text] = ["old", "new"].map(TextEditingController::with_text);
    let [old_focus, new_focus] = [FocusNode::new(), FocusNode::new()];
    let mut runtime = Runtime::new(
        Column::new([
            field(&old_text, &old_focus, true),
            field(&new_text, &new_focus, false),
        ])
        .into(),
    )
    .unwrap();
    frame(&mut runtime);
    let (old, config) = runtime.flutter_text_input_configuration().unwrap();
    let mut controls = FlutterTextInputControls::new(false);
    assert!(controls.attach_existing(old, config, |_| {}));
    runtime
        .publish_flutter_text_input_snapshot(&mut controls)
        .unwrap();
    controls.take_platform_calls();

    runtime
        .batch_flutter_text_input_updates(&mut controls, |runtime, controls| {
            old_text.set_text("must not reach the next connection");
            new_focus.request_focus();
            frame(runtime);
            let (new, config) = runtime.flutter_text_input_configuration().unwrap();
            assert_ne!(old, new);
            assert!(controls.close(old));
            assert!(controls.attach_existing(new, config, |_| {}));
            assert!(
                runtime
                    .publish_flutter_text_input_snapshot(controls)
                    .unwrap()
            );
            let calls = controls.take_platform_calls();
            assert_eq!(calls[2].method, "TextInput.setEditingState");
            assert_eq!(calls[2].arguments["text"], "new");
            assert!(!controls.is_editing_batched(new));
        })
        .unwrap();
    assert!(controls.take_platform_calls().is_empty());
    assert!(!old_focus.has_primary_focus());
    assert!(new_focus.has_primary_focus());
}

#[test]
fn focused_full_edit_uses_raw_utf16_origin_to_decide_whether_to_keep_affinity() {
    use incular_text::TextAffinity;
    use std::{cell::RefCell, rc::Rc};

    let controller = TextEditingController::with_text("before");
    let focus = FocusNode::new();
    let mut runtime = Runtime::new(field(&controller, &focus, true).into()).unwrap();
    frame(&mut runtime);
    let client = attached(&mut runtime);
    let observed = Rc::new(RefCell::new(Vec::new()));
    let _observe = controller.observe({
        let observed = observed.clone();
        let controller = controller.clone();
        move |_| observed.borrow_mut().push(controller.flutter_selection())
    });
    let mut apply = |offset, affinity| {
        assert_eq!(
            runtime
                .handle_flutter_text_input_editing_call(&update(
                    json!(client.get()),
                    json!({
                        "text":"a🦄z", "selectionBase":offset, "selectionExtent":offset,
                        "selectionAffinity":affinity,
                    }),
                ))
                .unwrap(),
            Some(true)
        );
        frame(&mut runtime);
        assert!(
            !runtime
                .take_text_input_commands()
                .iter()
                .any(|cmd| matches!(cmd, TextInputCommand::Update { .. }))
        );
    };
    apply(2, "TextAffinity.upstream");
    assert_eq!(controller.flutter_selection().extent_offset, 2);
    assert_eq!(controller.selection(), TextSelection::collapsed(1));
    assert_eq!(controller.caret_affinity(), TextAffinity::Upstream);

    apply(2, "TextAffinity.downstream");
    assert_eq!(controller.flutter_selection().extent_offset, 2);
    assert_eq!(controller.selection(), TextSelection::collapsed(1));
    assert_eq!(controller.caret_affinity(), TextAffinity::Upstream);
    assert_eq!(observed.borrow().len(), 1);

    apply(1, "TextAffinity.downstream");
    assert_eq!(controller.flutter_selection().extent_offset, 1);
    assert_eq!(controller.selection(), TextSelection::collapsed(1));
    assert_eq!(controller.caret_affinity(), TextAffinity::Downstream);
    assert_eq!(observed.borrow().len(), 2);
    apply(2, "TextAffinity.downstream");
    assert_eq!(controller.flutter_selection().extent_offset, 2);
    assert_eq!(controller.selection(), TextSelection::collapsed(5));
    assert_eq!(controller.caret_affinity(), TextAffinity::Downstream);
    let observed = observed.borrow();
    assert_eq!(observed.len(), 3);
    assert_eq!(observed[0].extent_offset, 2);
    assert_eq!(observed[1].extent_offset, 1);
    assert_eq!(observed[2].extent_offset, 2);
    assert!(focus.has_primary_focus());
}

#[test]
fn a_user_keyboard_edit_renders_a_partial_family_emoji_with_selection_handles() {
    use std::{cell::RefCell, rc::Rc};

    use incular_core::Color;
    use incular_rendering::PaintCommand;
    use incular_text::{
        FlutterTextEditingValue, FlutterTextSelection, SelectionChangedCause, TextAlign, TextStyle,
    };
    use incular_widgets::{EditableText, FocusNode, SizedBox};

    const FAMILY: &str = "👨‍👩‍👦";
    let controller = TextEditingController::new();
    let focus = FocusNode::new();
    let observed = Rc::new(RefCell::new(Vec::new()));
    let builder_used = Rc::new(RefCell::new(Vec::new()));
    let editor = EditableText::new(controller.clone())
        .focus_node(focus.clone())
        .autofocus(true)
        .multiline(true)
        .min_lines(Some(2))
        .max_lines(Some(2))
        .text_direction(TextDirection::Ltr)
        .text_align(TextAlign::Right)
        .style(TextStyle::new().font_size(16.))
        .cursor_color(Color::rgba(33, 150, 243, 255))
        .background_cursor_color(Color::rgba(158, 158, 158, 255))
        .show_selection_handles(true)
        .selection_handles_builder({
            let seen = builder_used.clone();
            move |_, handles| {
                seen.borrow_mut().push(*handles);
                SizedBox::square(10.).into()
            }
        })
        .on_selection_changed({
            let controller = controller.clone();
            let observed = observed.clone();
            move |bytes, cause| {
                observed
                    .borrow_mut()
                    .push((bytes, controller.flutter_selection(), cause));
            }
        });
    let mut runtime = Runtime::new(editor.into()).unwrap();
    let bounds = Constraints::tight(Size::new(800., 600.));
    runtime.run_frame(bounds).unwrap();
    let client = attached(&mut runtime);
    let target = runtime.focused_element().unwrap();
    let enter_text = update(
        json!(client.get()),
        json!({"text":"12345", "selectionBase":5, "selectionExtent":5}),
    );
    assert_eq!(
        runtime
            .handle_flutter_text_input_editing_call(&enter_text)
            .unwrap(),
        Some(true)
    );
    runtime.run_frame(bounds).unwrap();
    observed.borrow_mut().clear();
    builder_used.borrow_mut().clear();

    let selection = FlutterTextSelection::new(0, 1);
    assert!(
        runtime
            .user_update_editable_flutter_value(
                target,
                FlutterTextEditingValue {
                    text: FAMILY.into(),
                    selection,
                    composing: None
                },
                SelectionChangedCause::Keyboard,
            )
            .unwrap()
    );
    let (display, _) = runtime.run_frame(bounds).unwrap();
    runtime.run_frame(bounds).unwrap();
    assert!(focus.has_primary_focus());
    assert_eq!(runtime.focused_element(), Some(target));
    assert_eq!(controller.text(), FAMILY);
    assert_eq!(controller.flutter_selection(), selection);
    assert_eq!(
        observed.borrow().as_slice(),
        &[(
            TextSelection::new(0, '👨'.len_utf8()),
            selection,
            SelectionChangedCause::Keyboard
        )],
    );
    assert!(display.expanded().commands().iter().any(|command| {
        matches!(command, PaintCommand::GlyphRun { run, .. } if !run.glyphs.is_empty())
    }));
    let state = runtime.tree().text_field_selection_handles(target).unwrap();
    let handles = state.handles().unwrap();
    let end = handles.end.expect("a selected range has a second handle");
    assert!(handles.start.anchor.x.is_finite() && end.anchor.x.is_finite());
    assert!(handles.start.anchor.y.is_finite() && end.anchor.y.is_finite());
    assert!(builder_used.borrow().contains(&handles));
}

#[test]
fn copying_utf16_subranges_does_not_include_unselected_surrogate_halves() {
    use incular_core::{Code, InputEvent, KeyboardEvent, KeyboardKey, Modifiers};
    use incular_platform::{
        Clipboard, ClipboardCapabilities, ClipboardError, ClipboardWriteReport, DataTransfer,
        FlutterClipboardCodec, MemoryClipboard, TransferReadRequest,
    };
    use std::{cell::RefCell, rc::Rc};

    #[derive(Default)]
    struct Utf16Clipboard {
        fallback: MemoryClipboard,
        payloads: Rc<RefCell<Vec<Vec<u8>>>>,
    }

    impl Clipboard for Utf16Clipboard {
        fn capabilities(&self) -> ClipboardCapabilities {
            self.fallback.capabilities()
        }

        fn read(&mut self, request: TransferReadRequest) -> Result<DataTransfer, ClipboardError> {
            self.fallback.read(request)
        }

        fn write(
            &mut self,
            transfer: DataTransfer,
        ) -> Result<ClipboardWriteReport, ClipboardError> {
            self.fallback.write(transfer)
        }

        fn write_text_utf16(
            &mut self,
            units: &[u16],
        ) -> Result<ClipboardWriteReport, ClipboardError> {
            self.payloads
                .borrow_mut()
                .push(FlutterClipboardCodec::set_data_utf16_request(units)?);
            self.fallback.write_text_utf16(units)
        }
    }
    use incular_text::SelectionChangedCause;

    const TEXT: &str = "a😀b";
    let text = TextEditingController::with_text(TEXT);
    let focus = FocusNode::new();
    let mut runtime = Runtime::new(field(&text, &focus, true).into()).unwrap();
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Linux);
    let clipboard = Utf16Clipboard::default();
    let payloads = clipboard.payloads.clone();
    runtime.set_clipboard(Box::new(clipboard));
    frame(&mut runtime);
    let client = attached(&mut runtime);
    let target = runtime.focused_element().unwrap();

    let cases = [
        (2, 4, "\u{fffd}b", Some(r"\ude00\u0062")),
        (4, 2, "\u{fffd}b", Some(r"\ude00\u0062")),
        (0, 2, "a\u{fffd}", Some(r"\u0061\ud83d")),
        (2, 0, "a\u{fffd}", Some(r"\u0061\ud83d")),
        (1, 3, "😀", None),
        (3, 1, "😀", None),
        (0, 1, "a", None),
    ];
    for (base, extent, expected, escaped) in cases {
        let packet = update(
            json!(client.get()),
            json!({
                "text": TEXT, "selectionBase": base, "selectionExtent": extent,
            }),
        );
        assert_eq!(
            runtime
                .handle_flutter_text_input_editing_call(&packet)
                .unwrap(),
            Some(true)
        );
        frame(&mut runtime);

        for shortcut in [true, false] {
            runtime.set_clipboard_text("not copied");
            if shortcut {
                let letter = KeyboardKey::Character("c".into());
                let mut down = KeyboardEvent::key_down(letter.clone(), Code::KeyC);
                let mut up = KeyboardEvent::key_up(letter, Code::KeyC);
                down.modifiers = Modifiers::CONTROL;
                up.modifiers = Modifiers::CONTROL;
                for event in [down, up] {
                    let _ = runtime.handle_input(InputEvent::Key(event));
                }
            } else {
                assert!(runtime.copy_text_selection(target, SelectionChangedCause::Toolbar));
            }
            frame(&mut runtime);
            let actual = runtime
                .read_clipboard(TransferReadRequest::all())
                .unwrap()
                .plain_text_value()
                .unwrap()
                .unwrap();
            assert_eq!(
                actual.as_ref(),
                expected,
                "selection {base}→{extent}; shortcut {shortcut}"
            );
            let raw = payloads.take();
            if let Some(escaped) = escaped {
                let request = format!(
                    "{{\"method\":\"Clipboard.setData\",\"args\":{{\"text\":\"{escaped}\"}}}}"
                );
                assert_eq!(raw, [request.into_bytes()]);
            } else {
                assert!(raw.is_empty(), "ordinary copy stays on the UTF-8 transport");
            }
            assert_eq!(text.text(), TEXT);
            let raw = text.flutter_selection();
            assert_eq!((raw.base_offset, raw.extent_offset), (base, extent));
            assert!(focus.has_primary_focus());
        }
    }
}

#[test]
fn malformed_utf16_packets_leave_an_obscured_and_focused_editor_usable() {
    let node = FocusNode::new();
    let controller = TextEditingController::new();
    let mut runtime =
        Runtime::new(field(&controller, &node, true).obscure_text(true).into()).unwrap();
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Android);
    frame(&mut runtime);
    let client = attached(&mut runtime);
    let before = controller.value();

    for (escaped, selection) in [
        (r"👨‍👩‍\uD83D", 7),
        (r"\uD83D\uD83D\uD83D\uD83D\uD83D\uD83D", 6),
        (r"\uDC66\uDC66\uDC66\uDC66\uDC66\uDC66", 6),
    ] {
        let payload = format!(
            r#"{{"method":"TextInputClient.updateEditingState","args":[{},{{"text":"{escaped}","selectionBase":{selection},"selectionExtent":{selection}}}]}}"#,
            client.get()
        );
        assert!(
            matches!(
                runtime.handle_flutter_text_input_editing_call(payload.as_bytes()),
                Err(FlutterTextInputEditingError::Codec(_))
            ),
            "the invalid UTF-16 JSON string must not enter a Rust String"
        );
        assert!(node.has_primary_focus());
        assert_eq!(controller.value(), before);
        frame(&mut runtime);
        assert!(
            !runtime
                .take_text_input_commands()
                .iter()
                .any(|command| matches!(
                    command,
                    TextInputCommand::Update { .. } | TextInputCommand::Clear { .. }
                ))
        );
    }

    let recovered = json!({"text":"👨‍👩‍👦", "selectionBase":8, "selectionExtent":8});
    assert_eq!(
        runtime
            .handle_flutter_text_input_editing_call(&update(json!(client.get()), recovered))
            .unwrap(),
        Some(true)
    );
    assert!(node.has_primary_focus());
    assert_eq!(controller.text(), "👨‍👩‍👦");
}

#[test]
fn explicitly_showing_a_focused_editor_then_assigning_locally_appends_one_wire_state() {
    use incular_platform::{FlutterTextInputControls, TextInputType};

    let initial = "flutter is the best!";
    let controller = TextEditingController::with_text(initial);
    let focus = FocusNode::new();
    let mut runtime = Runtime::new(
        field(&controller, &focus, false)
            .max_lines(Some(2))
            .input_type(TextInputType::Text)
            .size(Size::new(100., 75.))
            .into(),
    )
    .unwrap();
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Android);
    frame(&mut runtime);
    assert!(runtime.flutter_text_input_configuration().is_none());
    focus.request_focus();
    frame(&mut runtime);
    let (client, config) = runtime.flutter_text_input_configuration().unwrap();
    let mut controls = FlutterTextInputControls::new(false);
    assert!(controls.attach_existing(client, config, |_| {}));
    assert!(
        runtime
            .show_flutter_text_input(client, &mut controls)
            .unwrap()
    );

    let desired = format!("{initial}...");
    controller.set_value(
        TextEditingValue::new(desired.clone())
            .with_selection(TextSelection::collapsed(desired.len())),
    );
    assert!(
        runtime
            .publish_flutter_text_input_snapshot(&mut controls)
            .unwrap()
    );
    let calls = controls.take_platform_calls();
    assert_eq!(
        calls.iter().map(|call| call.method).collect::<Vec<_>>(),
        [
            "TextInput.setClient",
            "TextInput.setEditableSizeAndTransform",
            "TextInput.setMarkedTextRect",
            "TextInput.setStyle",
            "TextInput.setEditingState",
            "TextInput.show",
            "TextInput.requestAutofill",
            "TextInput.setCaretRect",
            "TextInput.setEditingState",
        ]
    );
    assert_eq!(calls[4].arguments["text"], initial);
    assert_eq!(calls[8].arguments["text"], desired);
    assert_eq!(calls[8].arguments["selectionBase"], 23);
    assert_eq!(calls[8].arguments["selectionExtent"], 23);
    assert!(focus.has_primary_focus());
    assert!(
        !runtime
            .publish_flutter_text_input_snapshot(&mut controls)
            .unwrap()
    );
    assert!(controls.take_platform_calls().is_empty());
}

#[test]
fn removing_the_only_mounted_editor_inside_a_batch_sends_no_stale_final_state() {
    use incular_platform::FlutterTextInputControls;

    let editor = TextEditingController::with_text("remote value");
    let focus = FocusNode::new();
    let mut runtime = Runtime::new(Column::new([field(&editor, &focus, true)]).into()).unwrap();
    frame(&mut runtime);
    let root = runtime.tree().root().unwrap();
    let (client, config) = runtime.flutter_text_input_configuration().unwrap();
    let mut controls = FlutterTextInputControls::new(false);
    assert!(controls.attach_existing(client, config, |_| {}));
    assert!(
        runtime
            .show_flutter_text_input(client, &mut controls)
            .unwrap()
    );
    let _ = controls.take_platform_calls();

    runtime
        .batch_flutter_text_input_updates(&mut controls, |runtime, controls| {
            assert!(controls.is_editing_batched(client));
            editor.set_text("an edit that must not be sent");
            runtime
                .tree_mut()
                .update(root, Column::new(Vec::<Widget>::new()).into())
                .unwrap();
            frame(runtime);
            assert!(!focus.has_primary_focus());
            assert!(runtime.flutter_text_input_configuration().is_none());
            assert!(controls.close(client));
        })
        .unwrap();
    assert!(!controls.is_attached(client));
    assert!(!controls.is_editing_batched(client));
    let calls = controls.take_platform_calls();
    assert_eq!(
        calls.iter().map(|call| call.method).collect::<Vec<_>>(),
        ["TextInput.clearClient"]
    );
}
