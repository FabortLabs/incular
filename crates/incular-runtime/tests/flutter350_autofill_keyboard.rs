use incular_config::Constraints;
use incular_core::Size;
use incular_platform::{
    TextInputCommand, TextInputType,
    autofill::{AutofillKeyboardPlatform, infer_autofill_keyboard},
};
use incular_runtime::Runtime;
use incular_text::TextEditingController;
use incular_widgets::{EditableText, FocusNode, TextDirection};

fn attach(
    hints: Option<Vec<&str>>,
    explicit: Option<TextInputType>,
    multiline: bool,
) -> TextInputType {
    let controller = TextEditingController::new();
    let node = FocusNode::new();
    let mut editor = EditableText::new(controller.clone())
        .text_direction(TextDirection::Ltr)
        .focus_node(node.clone())
        .autofill_hints(hints)
        .multiline(multiline);
    if let Some(explicit) = explicit {
        editor = editor.input_type(explicit);
    }
    let bounds = Constraints::loose(Size::new(300.0, 150.0));
    let mut runtime = Runtime::new(editor.into()).unwrap();
    runtime.run_frame(bounds).unwrap();
    node.request_focus();
    runtime.run_frame(bounds).unwrap();
    let commands = runtime.take_text_input_commands();
    let input_type = commands
        .iter()
        .find_map(|command| match command {
            TextInputCommand::SetClient { configuration, .. } => Some(configuration.input_type),
            _ => None,
        })
        .expect("the field was attached");
    controller.set_text("test");
    runtime.run_frame(bounds).unwrap();
    assert!(runtime.take_text_input_commands().iter().any(|command| {
        matches!(command, TextInputCommand::Update { state, .. } if &*state.text == "test")
    }));
    input_type
}

#[test]
fn native_keyboard_uses_only_the_first_hint_and_explicit_type_wins() {
    #[cfg(not(any(target_os = "ios", target_os = "macos")))]
    assert_eq!(
        attach(Some(vec!["streetAddressLine1"]), None, false).flutter_name(),
        "TextInputType.address"
    );
    #[cfg(any(target_os = "ios", target_os = "macos"))]
    assert_eq!(
        attach(Some(vec!["streetAddressLine1"]), None, false).flutter_name(),
        "TextInputType.name"
    );
    assert_eq!(
        attach(
            Some(vec!["streetAddressLine1"]),
            Some(TextInputType::Text),
            false
        )
        .flutter_name(),
        "TextInputType.text"
    );
    assert_eq!(
        attach(Some(vec!["emailOTPCode"]), None, false).flutter_name(),
        "TextInputType.text"
    );
    assert_eq!(
        attach(Some(vec!["unrecognizedHint", "email"]), None, false),
        TextInputType::Text
    );
    assert_eq!(
        attach(Some(vec!["email", "unrecognizedHint"]), None, false),
        TextInputType::Email
    );
    assert_eq!(attach(Some(vec![]), None, true), TextInputType::Multiline);
    assert_eq!(
        attach(None, Some(TextInputType::Text), true),
        TextInputType::Text
    );
}

#[test]
fn apple_priority_and_other_keyboard_families_follow_the_pinned_tables() {
    use AutofillKeyboardPlatform::{Apple, Other};
    use TextInputType::{DateTime, Email, Multiline, Name, Phone, StreetAddress, Text};
    for (platform, hint, multiline, expected) in [
        (Apple, Some("streetAddressLine1"), false, Name),
        (Apple, Some("streetAddressLine1"), true, Name),
        (Other, Some("streetAddressLine1"), true, Multiline),
        (Other, Some("streetAddressLine1"), false, StreetAddress),
        (Apple, Some("emailOTPCode"), false, Text),
        (Other, Some("emailOTPCode"), false, Text),
        (Apple, Some("oneTimeCode"), false, TextInputType::NUMBER),
        (Other, Some("oneTimeCode"), false, Text),
        (
            Other,
            Some("transactionAmount"),
            false,
            TextInputType::number_with_options(false, true),
        ),
        (Apple, Some("email"), true, Email),
        (Other, Some("email"), true, Multiline),
        (Other, Some("creditCardExpirationMonth"), false, DateTime),
        (Apple, Some("telephoneNumber"), false, Name),
        (Other, Some("telephoneNumber"), false, Phone),
        (Apple, None, false, Text),
        (Apple, None, true, Multiline),
        (Apple, Some("unrecognizedHint"), true, Multiline),
    ] {
        assert_eq!(
            infer_autofill_keyboard(platform, hint, multiline),
            expected,
            "{platform:?} {hint:?}"
        );
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn both_apple_target_conventions_infer_on_the_focused_native_text_client() {
    use incular_config::TargetPlatform;
    use incular_core::{InputEvent, Offset, PointerPhase};

    for platform in [TargetPlatform::Ios, TargetPlatform::MacOs] {
        for (hint, explicit, expected) in [
            ("streetAddressLine1", None, TextInputType::Name),
            (
                "streetAddressLine1",
                Some(TextInputType::Text),
                TextInputType::Text,
            ),
            ("emailOTPCode", None, TextInputType::Text),
        ] {
            let controller = TextEditingController::new();
            let focus = FocusNode::new();
            // The descriptor exists before the host chooses its platform.
            let editor = EditableText::new(controller.clone())
                .text_direction(TextDirection::Ltr)
                .focus_node(focus.clone())
                .autofill_hints(Some([hint]));
            let editor = match explicit {
                Some(value) => editor.input_type(value),
                None => editor,
            };
            let bounds = Constraints::loose(Size::new(300., 150.));
            let mut runtime = Runtime::new(editor.into()).unwrap();
            runtime.set_text_target_platform(platform);
            runtime.run_frame(bounds).unwrap();
            let _ = runtime.take_text_input_commands();
            for phase in [PointerPhase::Down, PointerPhase::Up] {
                let _ = runtime.handle_input(InputEvent::Pointer {
                    position: Offset::new(5., 5.),
                    phase,
                });
            }
            runtime.run_frame(bounds).unwrap();
            assert!(focus.has_primary_focus(), "{platform:?} {hint}");
            let commands = runtime.take_text_input_commands();
            let configuration = commands
                .iter()
                .find_map(|command| match command {
                    TextInputCommand::SetClient { configuration, .. } => Some(configuration),
                    _ => None,
                })
                .unwrap();
            assert_eq!(
                configuration.input_type, expected,
                "{platform:?} {hint} {explicit:?}"
            );
            assert!(commands.iter().any(|command| matches!(
                command, TextInputCommand::Show { client } if *client == configuration.client
            )));
            controller.set_text("test");
            runtime.run_frame(bounds).unwrap();
            assert!(runtime.take_text_input_commands().iter().any(|command| matches!(
                command, TextInputCommand::Update { client, state } if *client == configuration.client && &*state.text == "test"
            )));
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn updating_the_live_platform_reconfigures_the_same_client_without_reopening_it() {
    use incular_config::TargetPlatform;
    use incular_semantics::SemanticsInputType;
    let controller = TextEditingController::with_text("unchanged");
    let node = FocusNode::new();
    let editor = EditableText::new(controller.clone())
        .text_direction(TextDirection::Ltr)
        .focus_node(node.clone())
        .autofill_hints(Some(["telephoneNumber"]));
    let bounds = Constraints::tight(Size::new(320., 100.));
    let mut runtime = Runtime::new(editor.into()).unwrap();
    let input_kind = |runtime: &Runtime| {
        runtime
            .tree()
            .semantics()
            .iter()
            .find(|(_, node)| node.state.editable)
            .unwrap()
            .1
            .state
            .input_type
    };
    runtime.set_text_target_platform(TargetPlatform::Linux);
    node.request_focus();
    runtime.run_frame(bounds).unwrap();
    assert_eq!(input_kind(&runtime), SemanticsInputType::Phone);
    let client = runtime
        .take_text_input_commands()
        .iter()
        .find_map(|command| match command {
            TextInputCommand::SetClient { configuration, .. }
                if configuration.input_type == TextInputType::Phone =>
            {
                Some(configuration.client)
            }
            _ => None,
        })
        .unwrap();
    runtime.set_text_target_platform(TargetPlatform::Ios);
    runtime.run_frame(bounds).unwrap();
    assert!(node.has_primary_focus());
    assert_eq!(input_kind(&runtime), SemanticsInputType::Text);
    let commands = runtime.take_text_input_commands();
    assert!(commands.iter().any(|command| matches!(
        command, TextInputCommand::SetClient { configuration, state, .. }
            if configuration.client == client && configuration.input_type == TextInputType::Name && &*state.text == "unchanged"
    )));
    assert!(commands.iter().all(|command| !matches!(
        command,
        TextInputCommand::Clear { .. } | TextInputCommand::Show { .. }
    )));
}
