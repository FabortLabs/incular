use std::{cell::Cell, rc::Rc};

use incular_config::Constraints;
use incular_core::Size;
use incular_platform::{
    autofill::{AutofillEditingValue, AutofillMessageError, AutofillSelectionAffinity},
    message_codecs::{JsonMethodCodec, MethodCall},
};
use incular_runtime::{Runtime, Signal};
use incular_text::{TextAffinity, TextEditingController, TextSelection};
use incular_widgets::{
    AutofillGroup, Builder, Column, EditableText, FocusNode, TextDirection, Widget,
};
use serde_json::{Value, json};

fn limits() -> Constraints {
    Constraints::loose(Size::new(320.0, 400.0))
}

fn field(
    controller: &TextEditingController,
    focus: &FocusNode,
    hint: Option<&str>,
) -> EditableText {
    EditableText::new(controller.clone())
        .text_direction(TextDirection::Ltr)
        .focus_node(focus.clone())
        .autofill_hints(hint.map(|hint| [hint]))
}

fn set_client(runtime: &Runtime) -> Value {
    let opts = json!({"viewId": 5, "enableDeltaModel": true});
    let bytes = runtime
        .encode_flutter_scoped_autofill_client(opts.as_object().unwrap().clone())
        .unwrap()
        .expect("focused client has a group");
    let call = JsonMethodCodec::decode_method_call(&bytes).unwrap();
    assert_eq!(call.method, "TextInput.setClient");
    assert!(call.arguments[0].as_u64().unwrap() > 0);
    call.arguments[1].clone()
}

fn tag(config: &Value, hint: &str) -> String {
    config["fields"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["autofill"]["hints"][0] == hint)
        .unwrap()["autofill"]["uniqueIdentifier"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn message(values: impl Iterator<Item = (String, Value)>) -> Vec<u8> {
    let values: serde_json::Map<_, _> = values.collect();
    JsonMethodCodec::encode_method_call(&MethodCall {
        method: "TextInputClient.updateEditingStateWithTag".into(),
        // Tagged updates aren't filtered on the native input-client number.
        arguments: json!([0, values]),
    })
    .unwrap()
}

#[test]
fn attachment_and_tagged_values_follow_mounted_scope_without_moving_focus() {
    let first = TextEditingController::with_text("first");
    let second = TextEditingController::with_text("second");
    let nested = TextEditingController::with_text("nested");
    let readonly = TextEditingController::with_text("read only");
    let first_focus = FocusNode::new();
    let second_focus = FocusNode::new();
    let nested_focus = FocusNode::new();
    let readonly_focus = FocusNode::new();
    let enabled = Signal::new(true);
    let edits = Rc::new(Cell::new(0));
    let mut runtime = Runtime::new(
        Builder::new({
            let first = first.clone();
            let second = second.clone();
            let nested = nested.clone();
            let readonly = readonly.clone();
            let first_focus = first_focus.clone();
            let second_focus = second_focus.clone();
            let nested_focus = nested_focus.clone();
            let readonly_focus = readonly_focus.clone();
            let enabled = enabled.clone();
            let edits = edits.clone();
            move |_| {
                let secondary = field(&second, &second_focus, enabled.get().then_some("username"))
                    .on_changed({
                        let edits = edits.clone();
                        move |_| edits.set(edits.get() + 1)
                    });
                let inner: Widget =
                    AutofillGroup::new(field(&nested, &nested_focus, Some("nested"))).into();
                AutofillGroup::new(Column::new([
                    field(&first, &first_focus, Some("email")).into(),
                    secondary.into(),
                    inner,
                    field(&readonly, &readonly_focus, Some("readonly"))
                        .read_only(true)
                        .into(),
                ]))
                .into()
            }
        })
        .into(),
    )
    .unwrap();

    runtime.run_frame(limits()).unwrap();
    assert!(
        runtime
            .encode_flutter_scoped_autofill_client(Default::default())
            .unwrap()
            .is_none()
    );
    nested_focus.request_focus();
    runtime.run_frame(limits()).unwrap();
    let nested_tag = tag(&set_client(&runtime), "nested");
    first_focus.request_focus();
    runtime.run_frame(limits()).unwrap();
    let cfg = set_client(&runtime);
    assert_eq!(cfg["enableDeltaModel"], true);
    assert_eq!(cfg["viewId"], 5);
    assert_eq!(cfg["fields"].as_array().unwrap().len(), 3);
    assert_eq!(
        cfg["fields"][1]["autofill"]["editingValue"]["text"],
        "second"
    );
    assert_eq!(
        cfg["fields"][1]["autofill"]["editingValue"]["selectionBase"],
        -1
    );
    let first_tag = tag(&cfg, "email");
    let second_tag = tag(&cfg, "username");
    let readonly_tag = tag(&cfg, "readonly");

    let edit = AutofillEditingValue {
        text: "A😃z".into(),
        selection: (4, 1),
        composing: (1, 3),
        selection_affinity: AutofillSelectionAffinity::Upstream,
        selection_is_directional: true,
    };
    let update = message(
        [
            (second_tag.clone(), edit.to_json().unwrap()),
            (nested_tag.clone(), json!({"text":"out of scope"})),
            (readonly_tag, json!({"text":"write denied"})),
        ]
        .into_iter(),
    );
    assert_eq!(runtime.handle_flutter_autofill_update(&update).unwrap(), 1);
    assert_eq!(second.text(), "A😃z");
    assert_eq!(second.selection(), TextSelection::new(6, 1));
    assert_eq!(second.composing(), None);
    assert_eq!(second.caret_affinity(), TextAffinity::Upstream);
    assert!(second.selection_is_directional());
    let roundtrip = set_client(&runtime);
    assert_eq!(
        roundtrip["fields"][1]["autofill"]["editingValue"]["selectionIsDirectional"],
        true
    );
    assert_eq!(nested.text(), "nested");
    assert_eq!(readonly.text(), "read only");
    assert_eq!(edits.get(), 1);
    assert!(first_focus.has_focus());
    assert!(!second_focus.has_focus());

    let malformed = message(
        [
            (first_tag, json!({"text":"must stay unchanged"})),
            (
                second_tag.clone(),
                json!({"text":"A😃z","selectionBase":2,"selectionExtent":3}),
            ),
        ]
        .into_iter(),
    );
    assert!(matches!(
        runtime.handle_flutter_autofill_update(&malformed),
        Err(AutofillMessageError::InvalidField("UTF-16 edit boundary"))
    ));
    assert_eq!(first.text(), "first");
    assert_eq!(second.text(), "A😃z");
    assert_eq!(edits.get(), 1);

    let reset = message([(second_tag.clone(), json!({"text":"new second"}))].into_iter());
    assert_eq!(runtime.handle_flutter_autofill_update(&reset).unwrap(), 1);
    assert_eq!(second.selection_if_set(), None);
    assert_eq!(edits.get(), 2);
    enabled.set(false);
    runtime.run_frame(limits()).unwrap();
    assert_eq!(runtime.handle_flutter_autofill_update(&reset).unwrap(), 0);
    assert_eq!(second.text(), "new second");
    assert_eq!(set_client(&runtime)["fields"].as_array().unwrap().len(), 2);
}

#[test]
fn a_tag_from_another_runtime_cannot_edit_the_same_local_client_id() {
    let start = |text: &str| {
        let controller = TextEditingController::with_text(text);
        let focus = FocusNode::new();
        let mut runtime =
            Runtime::new(AutofillGroup::new(field(&controller, &focus, Some("email"))).into())
                .unwrap();
        runtime.run_frame(limits()).unwrap();
        focus.request_focus();
        runtime.run_frame(limits()).unwrap();
        (runtime, controller)
    };
    let (one, first) = start("first");
    let (mut two, second) = start("second");
    let key_one = tag(&set_client(&one), "email");
    let key_two = tag(&set_client(&two), "email");
    assert_eq!(
        key_one.split_once(':').unwrap().1,
        key_two.split_once(':').unwrap().1
    );
    assert_ne!(key_one, key_two);
    let update = message([(key_one, json!({"text":"wrong runtime"}))].into_iter());
    assert_eq!(two.handle_flutter_autofill_update(&update).unwrap(), 0);
    assert_eq!(first.text(), "first");
    assert_eq!(second.text(), "second");
}

#[test]
fn a_disconnected_autofill_recipient_never_acquires_focus() {
    use incular_core::{InputEvent, Offset, PointerPhase};

    let first = TextEditingController::new();
    let second = TextEditingController::new();
    let first_focus = FocusNode::new();
    let second_focus = FocusNode::new();
    let mut runtime = Runtime::new(
        AutofillGroup::new(Column::new([
            field(&first, &first_focus, Some("email")).size(Size::new(300., 36.)),
            field(&second, &second_focus, Some("password")).size(Size::new(300., 36.)),
        ]))
        .into(),
    )
    .unwrap();

    runtime.run_frame(limits()).unwrap();
    for phase in [PointerPhase::Down, PointerPhase::Up] {
        let _ = runtime.handle_input(InputEvent::Pointer {
            phase,
            position: Offset::new(12., 12.),
        });
    }
    runtime.run_frame(limits()).unwrap();
    assert!(first_focus.has_focus());
    assert!(!second_focus.has_focus());
    let active = runtime.focused_element().unwrap();

    let recipient = tag(&set_client(&runtime), "password");
    let update = message(
        [(
            recipient,
            json!({"text": "password", "selectionBase": 8, "selectionExtent": 8}),
        )]
        .into_iter(),
    );
    assert_eq!(runtime.handle_flutter_autofill_update(&update).unwrap(), 1);
    runtime.run_frame(limits()).unwrap();
    assert_eq!(second.text(), "password");
    assert_eq!(second.selection(), TextSelection::collapsed(8));
    assert_eq!(first.text(), "");
    assert_eq!(runtime.focused_element(), Some(active));
    assert!(first_focus.has_focus());
    assert!(!second_focus.has_focus());
}

#[test]
fn tagged_peer_keeps_a_collapsed_utf16_caret_inside_one_scalar_in_a_single_edit() {
    let first = TextEditingController::with_text("active");
    let second = TextEditingController::with_text("peer");
    let first_focus = FocusNode::new();
    let second_focus = FocusNode::new();
    let edits = Rc::new(std::cell::RefCell::new(Vec::new()));
    let observe = second.clone();
    let _observer = second.observe({
        let edits = edits.clone();
        move |value| {
            edits
                .borrow_mut()
                .push((value.text.clone(), observe.flutter_selection()))
        }
    });
    let mut runtime = Runtime::new(
        AutofillGroup::new(Column::new([
            Widget::from(field(&first, &first_focus, Some("name"))),
            Widget::from(field(&second, &second_focus, Some("email"))),
        ]))
        .into(),
    )
    .unwrap();
    first_focus.request_focus();
    runtime.run_frame(limits()).unwrap();
    let cfg = set_client(&runtime);
    let peer_tag = tag(&cfg, "email");
    let active_tag = tag(&cfg, "name");
    let request = message(
        [(
            peer_tag.clone(),
            json!({
                "text": "a🦄z",
                "selectionBase": 2, "selectionExtent": 2,
                "selectionAffinity": "TextAffinity.upstream",
                "selectionIsDirectional": false,
                "composingBase": -1, "composingExtent": -1,
            }),
        )]
        .into_iter(),
    );
    assert_eq!(runtime.handle_flutter_autofill_update(&request).unwrap(), 1);
    assert_eq!(second.text(), "a🦄z");
    assert_eq!(second.selection(), TextSelection::collapsed(1));
    assert_eq!(second.flutter_selection().base_offset, 2);
    assert_eq!(second.flutter_selection().extent_offset, 2);
    assert_eq!(second.caret_affinity(), TextAffinity::Upstream);
    assert_eq!(edits.borrow().len(), 1);
    assert_eq!(edits.borrow()[0].1.extent_offset, 2);
    assert!(first_focus.has_primary_focus() && !second_focus.has_focus());
    assert_eq!(first.text(), "active");

    runtime.run_frame(limits()).unwrap();
    let state = set_client(&runtime)["fields"]
        .as_array()
        .unwrap()
        .iter()
        .find(|field| field["autofill"]["hints"][0] == "email")
        .unwrap()["autofill"]["editingValue"]
        .clone();
    assert_eq!(state["selectionBase"], 2);
    assert_eq!(state["selectionExtent"], 2);

    assert_eq!(runtime.handle_flutter_autofill_update(&request).unwrap(), 1);
    assert_eq!(
        edits.borrow().len(),
        1,
        "unchanged wire value must not notify"
    );
    let invalid = message(
        [
            (active_tag, json!({"text":"would otherwise replace active"})),
            (
                peer_tag.clone(),
                json!({"text":"a🦄z","selectionBase":5,"selectionExtent":5}),
            ),
        ]
        .into_iter(),
    );
    assert!(runtime.handle_flutter_autofill_update(&invalid).is_err());
    assert_eq!(first.text(), "active");
    assert_eq!(second.flutter_selection().extent_offset, 2);
    assert_eq!(edits.borrow().len(), 1);

    let request_with_new_text = || {
        message(
            [(
                peer_tag.clone(),
                json!({
                    "text":"a😃z", "selectionBase":2, "selectionExtent":2,
                }),
            )]
            .into_iter(),
        )
    };
    {
        let _formatter = second.register_edit_transform(|_, next| {
            let mut replaced = next.clone();
            replaced.text = "a🦄x".into();
            replaced
        });
        assert_eq!(
            runtime
                .handle_flutter_autofill_update(&request_with_new_text())
                .unwrap(),
            1
        );
        assert_eq!(second.text(), "a🦄x");
        assert_eq!(second.selection(), TextSelection::collapsed(5));
        assert_eq!(second.flutter_selection().extent_offset, 3);
        assert_eq!(edits.borrow()[1].1.extent_offset, 3);
    }
    assert_eq!(
        runtime
            .handle_flutter_autofill_update(&request_with_new_text())
            .unwrap(),
        1
    );
    assert_eq!(second.text(), "a😃z");
    assert_eq!(second.selection(), TextSelection::collapsed(5));
    assert_eq!(second.flutter_selection().extent_offset, 2);
    assert_eq!(edits.borrow()[2].1.extent_offset, 2);
}

#[test]
fn the_next_tagged_packet_follows_a_focused_editor_through_late_keyed_adoption() {
    use incular_core::{InputEvent, Offset, PointerPhase};
    use incular_platform::TextInputCommand;
    use incular_widgets::{GlobalKey, LayoutBuilder, SizedBox};

    let active = TextEditingController::with_text("draft");
    let a = TextEditingController::with_text("alpha");
    let b = TextEditingController::with_text("beta");
    let active_focus = FocusNode::new();
    let a_focus = FocusNode::new();
    let b_focus = FocusNode::new();
    let key = GlobalKey::new();
    let wrap = |widget: Widget| -> Widget { SizedBox::new().height(40.).child(widget).into() };
    let moving = wrap(Widget::from(field(&active, &active_focus, Some("active"))).with_key(key));
    let peer_a = wrap(field(&a, &a_focus, Some("peer-a")).into());
    let peer_b = wrap(field(&b, &b_focus, Some("peer-b")).into());
    let in_second = Signal::new(false);
    let rebuild = Signal::new(0_u32);
    let root = Builder::new({
        let in_second = in_second.clone();
        let rebuild = rebuild.clone();
        move |_| {
            let revision = rebuild.get();
            let moved = in_second.get();
            let mut a_rows = vec![peer_a.clone()];
            if !moved {
                a_rows.push(moving.clone());
            }
            let right = LayoutBuilder::new({
                let peer_b = peer_b.clone();
                let moving = moving.clone();
                move |_, _| {
                    let mut rows = vec![peer_b.clone()];
                    if moved {
                        rows.push(moving.clone());
                    }
                    Column::new(rows).into()
                }
            })
            .rebuild_key(u64::from(revision));
            Column::new([
                Widget::from(AutofillGroup::new(Column::new(a_rows))).with_key("autofill A"),
                Widget::from(AutofillGroup::new(right)).with_key("autofill B"),
            ])
            .into()
        }
    });
    let mut runtime = Runtime::new(root.into()).unwrap();
    runtime.run_frame(limits()).unwrap();
    b_focus.request_focus();
    runtime.run_frame(limits()).unwrap();
    let tag_b = tag(&set_client(&runtime), "peer-b");
    let editor = runtime.tree().element_with_key(&key.into()).unwrap();
    let bounds = runtime.tree().element_bounds(editor).unwrap();
    let tap = bounds.origin + Offset::new(bounds.size.width * 0.5, bounds.size.height * 0.5);
    for phase in [PointerPhase::Down, PointerPhase::Up] {
        let _ = runtime.handle_input(InputEvent::Pointer {
            phase,
            position: tap,
        });
    }
    runtime.run_frame(limits()).unwrap();
    assert!(active_focus.has_primary_focus());
    assert_eq!(runtime.focused_element(), Some(editor));
    let tag_a = tag(&set_client(&runtime), "peer-a");
    let original_selection = active.selection();
    let active_client = |runtime: &Runtime| {
        let packet = runtime
            .encode_flutter_scoped_autofill_client(Default::default())
            .unwrap()
            .unwrap();
        JsonMethodCodec::decode_method_call(&packet)
            .unwrap()
            .arguments[0]
            .as_u64()
            .unwrap()
    };
    let attached_client = active_client(&runtime);

    let packet = |a: &str, b: &str| {
        message(
            [
                (tag_a.clone(), json!({"text":a})),
                (tag_b.clone(), json!({"text":b})),
            ]
            .into_iter(),
        )
    };
    assert_eq!(
        runtime
            .handle_flutter_autofill_update(&packet("before a", "before b"))
            .unwrap(),
        1
    );
    assert_eq!(
        (a.text(), b.text(), active.text()),
        ("before a".into(), "beta".into(), "draft".into())
    );
    let _ = runtime.take_text_input_commands();
    let attachment = |commands: Vec<TextInputCommand>| {
        commands
            .into_iter()
            .filter(|command| {
                matches!(
                    command,
                    TextInputCommand::SetClient { .. }
                        | TextInputCommand::Clear { .. }
                        | TextInputCommand::Show { .. }
                        | TextInputCommand::Hide { .. }
                )
            })
            .collect::<Vec<_>>()
    };

    rebuild.set(1);
    runtime.run_frame(limits()).unwrap();
    assert!(attachment(runtime.take_text_input_commands()).is_empty());
    assert_eq!(runtime.focused_element(), Some(editor));
    in_second.set(true);
    rebuild.set(2);
    runtime.run_frame(limits()).unwrap();
    assert_eq!(
        runtime.focused_element(),
        Some(editor),
        "no retap after adoption"
    );
    assert_eq!(runtime.tree().element_with_key(&key.into()), Some(editor));
    assert!(active_focus.has_primary_focus());
    let moved_bounds = runtime.tree().element_bounds(editor).unwrap();
    assert!(moved_bounds.origin.y > bounds.origin.y);
    assert_eq!(active_client(&runtime), attached_client);
    let queue = runtime.take_text_input_commands();
    assert!(
        queue.iter().any(|command| matches!(command,
            TextInputCommand::SetCaretRect { client, .. } if client.get() == attached_client
        )),
        "the moved caret must reach the existing client: {queue:?}"
    );
    let commands = attachment(queue);
    assert!(
        commands.is_empty(),
        "adoption must not reopen the client: {commands:?}"
    );

    assert_eq!(
        runtime
            .handle_flutter_autofill_update(&packet("after a", "after b"))
            .unwrap(),
        1
    );
    assert_eq!(
        (a.text(), b.text(), active.text()),
        ("before a".into(), "after b".into(), "draft".into())
    );
    assert!(active_focus.has_primary_focus());
    assert_eq!(active.selection(), original_selection);
    assert!(!a_focus.has_focus() && !b_focus.has_focus());
    runtime.tree().verify_invariants().unwrap();
}

/// A form with a name, a password and a field outside of it.
fn sign_in() -> (Runtime, [TextEditingController; 3], [FocusNode; 3]) {
    let controllers: [_; 3] = std::array::from_fn(|_| TextEditingController::new());
    let focuses: [_; 3] = std::array::from_fn(|_| FocusNode::new());
    let editor = |at: usize, hint| field(&controllers[at], &focuses[at], hint);
    let mut runtime = Runtime::new(
        Column::new([
            Widget::from(AutofillGroup::new(Column::new([
                editor(0, Some("username")).placeholder("Your name"),
                editor(1, Some("password")).obscure_text(true),
            ]))),
            editor(2, None).into(),
        ])
        .into(),
    )
    .unwrap();
    runtime.run_frame(limits()).unwrap();
    (runtime, controllers, focuses)
}

#[test]
fn a_password_manager_sees_and_fills_the_form_of_the_focused_field() {
    use incular_platform::TextInputCommand;

    let (mut runtime, [name, password, _], [first, second, outside]) = sign_in();
    assert!(
        runtime.autofill_fields().is_empty(),
        "nothing has the focus"
    );

    first.request_focus();
    runtime.run_frame(limits()).unwrap();
    let fields = runtime.autofill_fields();
    let [user, secret] = &fields[..] else {
        panic!("{fields:?}");
    };
    assert_eq!(user.traits.autofill_hints.as_deref().unwrap(), ["username"]);
    assert_eq!(user.placeholder.as_deref(), Some("Your name"));
    assert!(user.client.is_some() && !user.obscure_text);
    assert!(secret.client.is_none() && secret.obscure_text);
    assert!(user.grouped && secret.grouped);
    assert!(secret.bounds.origin.y > user.bounds.origin.y);

    let _ = runtime.take_text_input_commands();
    let filled = runtime.autofill(vec![
        (user.id, "robin".into()),
        (secret.id, "hunter2".into()),
    ]);
    assert_eq!(filled, 2);
    assert_eq!((&*name.text(), &*password.text()), ("robin", "hunter2"));
    assert!(first.has_focus() && !second.has_focus());
    runtime.run_frame(limits()).unwrap();
    let commands = runtime.take_text_input_commands();
    assert!(
        commands.iter().any(|command| matches!(
            command,
            TextInputCommand::Update { state, .. } if &*state.text == "robin"
        )),
        "the keyboard hears of its field's new text: {commands:?}"
    );

    let user = user.id;
    outside.request_focus();
    runtime.run_frame(limits()).unwrap();
    assert!(runtime.autofill_fields().is_empty(), "it has no hints");
    assert_eq!(runtime.autofill(vec![(user, "late".into())]), 0);
    assert_eq!(name.text(), "robin");
}
