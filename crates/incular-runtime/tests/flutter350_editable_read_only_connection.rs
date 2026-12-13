use std::{cell::Cell, rc::Rc};

use incular_config::{Constraints, TextDirection};
use incular_core::{
    Code, InputEvent, KeyboardEvent, KeyboardKey, NamedKey, Offset, PointerPhase, Size,
};
use incular_platform::{PlatformEvent, TextInputCommand, TextInputState};
use incular_runtime::{Runtime, TextShortcutPlatform};
use incular_text::{TextEditingController, TextEditingValue, TextSelection};
use incular_widgets::{
    CallbackTextInputFormatter, Column, EditableText, FocusNode, FocusScope, Widget,
};

const TEXT: &str = "Lorem ipsum dolor sit amet";
const PLATFORMS: [(&str, TextShortcutPlatform); 6] = [
    ("Android", TextShortcutPlatform::Android),
    (
        "Fuchsia (shared Android mapping)",
        TextShortcutPlatform::Android,
    ),
    ("iOS", TextShortcutPlatform::Ios),
    ("Linux", TextShortcutPlatform::Linux),
    ("macOS", TextShortcutPlatform::MacOs),
    ("Windows", TextShortcutPlatform::Windows),
];

fn editor(controller: &TextEditingController, focus: &FocusNode, read_only: bool) -> EditableText {
    EditableText::new(controller.clone())
        .focus_node(focus.clone())
        .read_only(read_only)
        .size(Size::new(400., 32.))
        .text_direction(TextDirection::Ltr)
}

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(400., 200.)))
        .unwrap();
}

fn click(runtime: &mut Runtime) {
    for phase in [PointerPhase::Down, PointerPhase::Up] {
        let _ = runtime.handle_input(InputEvent::Pointer {
            phase,
            position: Offset::new(3., 5.),
        });
    }
    frame(runtime);
}

#[test]
fn a_read_only_native_editor_can_focus_and_select_without_attaching_an_ime() {
    for (platform, shortcuts) in PLATFORMS {
        if shortcuts == TextShortcutPlatform::MacOs {
            continue;
        }
        let text = TextEditingController::with_text(TEXT);
        let focus = FocusNode::new();
        let mut runtime = Runtime::new(editor(&text, &focus, true).into()).unwrap();
        runtime.set_text_shortcut_platform(shortcuts);
        frame(&mut runtime);
        click(&mut runtime);
        assert!(focus.has_primary_focus(), "{platform}");
        text.set_selection(TextSelection::new(0, 5));
        frame(&mut runtime);
        assert_eq!(text.selection(), TextSelection::new(0, 5));
        assert_eq!(text.text(), TEXT);
        assert!(runtime.take_text_input_commands().is_empty(), "{platform}");
        assert!(runtime.flutter_text_input_configuration().is_none());
    }
}

#[test]
fn rejected_native_updates_neither_mutate_nor_invoke_the_formatter() {
    let text = TextEditingController::with_text(TEXT);
    let focus = FocusNode::new();
    let calls = Rc::new(Cell::new(0));
    let fmt_calls = calls.clone();
    let mut runtime = Runtime::new(
        editor(&text, &focus, true)
            .input_formatter(CallbackTextInputFormatter::new(
                move |_: &TextEditingValue, next: &TextEditingValue| {
                    fmt_calls.set(fmt_calls.get() + 1);
                    next.clone()
                },
            ))
            .into(),
    )
    .unwrap();
    frame(&mut runtime);
    click(&mut runtime);
    text.set_selection(TextSelection::new(0, 5));
    let _ = runtime.handle_platform_event(PlatformEvent::TextEditingState(TextInputState {
        text: "Foo bar".into(),
        selection_start: 0,
        selection_end: 3,
        composing: Some((3, 4)),
    }));
    frame(&mut runtime);
    assert!(focus.has_primary_focus());
    assert_eq!(text.text(), TEXT);
    assert_eq!(text.selection(), TextSelection::new(0, 5));
    assert_eq!(text.composing(), None);
    assert_eq!(calls.get(), 0);
    assert!(runtime.take_text_input_commands().is_empty());
}

#[test]
fn removing_read_only_attaches_without_remounting_and_restoring_it_closes_the_client() {
    let text = TextEditingController::with_text(TEXT);
    let focus = FocusNode::new();
    let mut runtime = Runtime::new(editor(&text, &focus, true).into()).unwrap();
    frame(&mut runtime);
    click(&mut runtime);
    let field = runtime.focused_element().unwrap();
    assert!(runtime.take_text_input_commands().is_empty());
    let selection = TextSelection::new(0, 5);
    text.set_selection(selection);
    runtime
        .schedule_update(field, editor(&text, &focus, false).into())
        .unwrap();
    frame(&mut runtime);
    let updates = runtime.take_text_input_commands();
    let (client, config) = runtime.flutter_text_input_configuration().unwrap();
    assert!(!config.read_only);
    assert!(updates.iter().any(|update| matches!(
        update, TextInputCommand::SetClient { configuration, state, .. }
            if configuration.client == client && &*state.text == TEXT
                && state.selection_start == 0 && state.selection_end == 5
    )));
    assert!(updates.iter().any(|update| matches!(update,
        TextInputCommand::Show { client: shown } if *shown == client
    )));
    assert_eq!(runtime.focused_element(), Some(field));
    assert!(focus.has_primary_focus());
    runtime
        .schedule_update(field, editor(&text, &focus, true).into())
        .unwrap();
    frame(&mut runtime);
    let updates = runtime.take_text_input_commands();
    assert!(updates.iter().any(|update| matches!(update,
        TextInputCommand::Clear { client: cleared } if *cleared == client
    )));
    assert!(
        !updates
            .iter()
            .any(|update| matches!(update, TextInputCommand::Show { .. }))
    );
    assert_eq!(runtime.focused_element(), Some(field));
    assert!(focus.has_primary_focus());
    assert_eq!(text.selection(), selection);
}

#[test]
fn tab_cycles_through_both_editable_and_read_only_editors_on_every_native_platform() {
    for (platform, shortcuts) in PLATFORMS {
        let first = FocusNode::new();
        let second = FocusNode::new();
        let mut runtime = Runtime::new(
            FocusScope::new(
                Column::new([
                    Widget::from(
                        editor(&TextEditingController::new(), &first, false).autofocus(true),
                    ),
                    Widget::from(editor(&TextEditingController::new(), &second, true)),
                ])
                .text_direction(TextDirection::Ltr),
            )
            .into(),
        )
        .unwrap();
        runtime.set_text_shortcut_platform(shortcuts);
        frame(&mut runtime);
        assert!(first.has_primary_focus(), "{platform}");
        assert!(!second.has_primary_focus(), "{platform}");
        for (to, from) in [(&second, &first), (&first, &second)] {
            let key = KeyboardKey::Named(NamedKey::Tab);
            let _ = runtime.handle_input(InputEvent::Key(KeyboardEvent::key_down(
                key.clone(),
                Code::Tab,
            )));
            let _ = runtime.handle_input(InputEvent::Key(KeyboardEvent::key_up(key, Code::Tab)));
            frame(&mut runtime);
            assert!(to.has_primary_focus(), "{platform}");
            assert!(!from.has_primary_focus(), "{platform}");
        }
    }
}

#[test]
fn macos_read_only_client_accepts_selection_and_traversal_selectors_but_not_deletion() {
    use serde_json::json;
    let text = TextEditingController::with_text(TEXT);
    let focus = FocusNode::new();
    let other = FocusNode::new();
    let mut runtime = Runtime::new(
        FocusScope::new(
            Column::new([
                editor(&text, &focus, true).autofocus(true),
                editor(&TextEditingController::new(), &other, false),
            ])
            .text_direction(TextDirection::Ltr),
        )
        .into(),
    )
    .unwrap();
    runtime.set_text_shortcut_platform(TextShortcutPlatform::MacOs);
    frame(&mut runtime);
    assert!(focus.has_primary_focus());
    let (client, config) = runtime.flutter_text_input_configuration().unwrap();
    assert!(config.read_only);
    text.set_selection(TextSelection::collapsed(0));
    frame(&mut runtime);
    let packet = |selectors: &[&str]| {
        serde_json::to_vec(&json!({
            "method": "TextInputClient.performSelectors",
            "args": [client.get(), selectors],
        }))
        .unwrap()
    };
    assert_eq!(
        runtime
            .handle_flutter_text_input_selectors_call(&packet(&["moveRight:", "deleteBackward:"]))
            .unwrap(),
        Some(true)
    );
    assert_eq!(text.selection(), TextSelection::collapsed(1));
    assert_eq!(text.text(), TEXT);
    assert_eq!(
        runtime
            .handle_flutter_text_input_selectors_call(&packet(&["insertTab:"]))
            .unwrap(),
        Some(true)
    );
    frame(&mut runtime);
    assert!(other.has_primary_focus());
    assert!(!focus.has_primary_focus());
    assert_eq!(
        runtime
            .handle_flutter_text_input_selectors_call(&packet(&["moveRight:"]))
            .unwrap(),
        Some(false)
    );
}

#[test]
fn browser_read_only_client_accepts_selection_but_not_text_or_composition() {
    use incular_platform::FlutterTextInputControls;
    use incular_text::SelectionChangedCause;
    use serde_json::json;

    let text = TextEditingController::with_text(TEXT);
    let focus = FocusNode::new();
    let formatter_calls = Rc::new(Cell::new(0));
    let last_selection = Rc::new(Cell::new(None));
    let build = |read_only| {
        editor(&text, &focus, read_only)
            .input_formatter(CallbackTextInputFormatter::new({
                let calls = formatter_calls.clone();
                move |_: &TextEditingValue, next: &TextEditingValue| {
                    calls.set(calls.get() + 1);
                    next.clone()
                }
            }))
            .on_selection_changed({
                let selection = last_selection.clone();
                move |range, cause| selection.set(Some((range, cause)))
            })
    };

    let mut runtime = Runtime::new(build(true).into()).unwrap();
    runtime.set_browser_text_input(true);
    frame(&mut runtime);
    click(&mut runtime);
    let target = runtime.focused_element().unwrap();
    assert!(focus.has_primary_focus());
    let (client, configuration) = runtime.flutter_text_input_configuration().unwrap();
    assert!(configuration.read_only);
    let mut host = FlutterTextInputControls::new(false);
    assert!(host.attach_existing(client, configuration, |_| {}));
    let attached = host.take_platform_calls();
    assert_eq!(attached.len(), 1);
    assert_eq!(attached[0].method, "TextInput.setClient");
    assert_eq!(attached[0].arguments[1]["readOnly"], true);

    let _ = runtime.take_text_input_commands();
    text.set_selection(TextSelection::new(0, 5));
    frame(&mut runtime);
    let commands = runtime.take_text_input_commands();
    assert!(commands.iter().any(|command| matches!(command,
        TextInputCommand::Update { client: id, state } if *id == client
                && &*state.text == TEXT && state.selection_start == 0 && state.selection_end == 5
    )));

    last_selection.set(None);
    let packet = |id, proposed: &str, extent, composing: bool| {
        let (base, end) = if composing { (3, 4) } else { (-1, -1) };
        serde_json::to_vec(&json!({
            "method": "TextInputClient.updateEditingState",
            "args": [id, {
                "text": proposed,
                "selectionBase": 0,
                "selectionExtent": extent,
                "composingBase": base,
                "composingExtent": end
            }]
        }))
        .unwrap()
    };
    let stale = packet(client.get() + 1, "Foo bar", 3, true);
    assert_eq!(
        runtime
            .handle_flutter_text_input_editing_call(&stale)
            .unwrap(),
        Some(false)
    );
    assert_eq!(text.selection(), TextSelection::new(0, 5));
    assert_eq!(last_selection.get(), None);

    for (extent, composition) in [(3, true), (4, false)] {
        let active = packet(client.get(), "Foo bar", extent, composition);
        assert_eq!(
            runtime
                .handle_flutter_text_input_editing_call(&active)
                .unwrap(),
            Some(true)
        );
        let expected = TextSelection::new(0, extent as usize);
        assert_eq!(text.text(), TEXT);
        assert_eq!(text.selection(), expected);
        assert_eq!(text.composing(), None);
        assert_eq!(
            last_selection.get(),
            Some((expected, SelectionChangedCause::Keyboard))
        );
        assert_eq!(formatter_calls.get(), 0);
    }

    runtime
        .schedule_update(target, build(false).into())
        .unwrap();
    frame(&mut runtime);
    assert_eq!(
        runtime.flutter_text_input_configuration().unwrap().0,
        client
    );
    assert!(
        runtime
            .publish_flutter_text_input_configuration(&mut host, |_| {})
            .unwrap()
    );
    let updated = host.take_platform_calls();
    assert_eq!(updated.len(), 1);
    assert_eq!(updated[0].method, "TextInput.updateConfig");
    assert_eq!(updated[0].arguments["readOnly"], false);
    assert!(host.is_attached(client));
    assert!(focus.has_primary_focus());
}

#[test]
fn browser_read_only_selection_projects_utf16_against_the_retained_text() {
    use serde_json::json;

    let text = TextEditingController::with_text("a😀b");
    let focus = FocusNode::new();
    let mut runtime = Runtime::new(editor(&text, &focus, true).into()).unwrap();
    runtime.set_browser_text_input(true);
    frame(&mut runtime);
    click(&mut runtime);
    let (client, _) = runtime.flutter_text_input_configuration().unwrap();
    let packet = serde_json::to_vec(&json!({
        "method": "TextInputClient.updateEditingState",
        "args": [client.get(), {
            "text": "changed",
            "selectionBase": 4,
            "selectionExtent": 2,
            "selectionAffinity": "TextAffinity.upstream",
            "selectionIsDirectional": true
        }]
    }))
    .unwrap();
    assert_eq!(
        runtime
            .handle_flutter_text_input_editing_call(&packet)
            .unwrap(),
        Some(true)
    );
    assert_eq!(text.text(), "a😀b");
    assert_eq!(text.selection(), TextSelection::new(6, 1));
    assert_eq!(text.projected_flutter_selection(), Some((4, 2)));
    assert!(text.selection_is_directional());
    assert_eq!(text.composing(), None);
}

#[test]
fn browser_dom_selection_requires_the_live_read_only_client() {
    use incular_core::ImeEvent;

    let text = TextEditingController::with_text("a😀b");
    let focus = FocusNode::new();
    let mut runtime = Runtime::new(editor(&text, &focus, true).into()).unwrap();
    runtime.set_browser_text_input(true);
    frame(&mut runtime);
    click(&mut runtime);
    let target = runtime.focused_element().unwrap();
    let (client, _) = runtime.flutter_text_input_configuration().unwrap();
    let send = |runtime: &mut Runtime, id| {
        let _ = runtime.handle_input(InputEvent::Ime(ImeEvent::ReadOnlySelection {
            client: id,
            base: 4,
            extent: 2,
        }));
    };
    let prior = text.selection();
    send(&mut runtime, client.get() + 1);
    assert_eq!(text.selection(), prior);
    send(&mut runtime, client.get());
    assert_eq!(text.projected_flutter_selection(), Some((4, 2)));
    assert_eq!(text.selection(), TextSelection::new(6, 1));

    runtime
        .schedule_update(target, editor(&text, &focus, false).into())
        .unwrap();
    frame(&mut runtime);
    text.set_selection(TextSelection::collapsed(0));
    send(&mut runtime, client.get());
    assert_eq!(text.selection(), TextSelection::collapsed(0));
    assert_eq!(text.text(), "a😀b");
}
