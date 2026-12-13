use incular_config::{Constraints, TargetPlatform, TextDirection};
use incular_core::Size;
use incular_platform::{FlutterTextInputConfiguration, FlutterTextInputControls};
use incular_runtime::Runtime;
use incular_text::{TextEditingController, TextRange, TextSelection};
use incular_widgets::EditableText;
use serde_json::json;

#[test]
fn focused_incoming_unset_selection_updates_the_caret_and_only_retains_compatible_composition() {
    for platform in [TargetPlatform::Android, TargetPlatform::Linux] {
        let select_all = platform == TargetPlatform::Linux;
        let controller = TextEditingController::new();
        let mut runtime = Runtime::new(
            EditableText::new(controller.clone())
                .autofocus(true)
                .text_direction(TextDirection::Ltr)
                .into(),
        )
        .unwrap();
        runtime.set_text_target_platform(platform);
        let view = Constraints::tight(Size::new(800., 600.));
        runtime.run_frame(view).unwrap();
        let focused = runtime.focused_element();
        assert!(focused.is_some());
        let (client, _) = runtime.flutter_text_input_configuration().unwrap();
        let mut controls = FlutterTextInputControls::new(false);
        assert!(controls.attach_existing(client, FlutterTextInputConfiguration::default(), |_| {}));
        runtime
            .publish_flutter_text_input_snapshot(&mut controls)
            .unwrap();
        let _ = controls.take_platform_calls();
        for (text, caret, start, end, expected) in [
            ("ABCDE", -1, 1, 3, None),
            ("FGHIJ", -1, 1, 5, Some(TextRange::new(1, 5))),
            ("KLMNO", 2, 1, 3, Some(TextRange::new(1, 3))),
        ] {
            let wire = json!({"method":"TextInputClient.updateEditingState","args":[client.get(),{
                "text":text,"selectionBase":caret,"selectionExtent":caret,
                "selectionAffinity":"TextAffinity.downstream","selectionIsDirectional":false,
                "composingBase":start,"composingExtent":end,
            }]})
            .to_string();
            let wire = wire.as_bytes();
            assert_eq!(controls.handle_platform_edit(wire).unwrap(), Some(true));
            assert_eq!(
                runtime
                    .handle_flutter_text_input_editing_call(wire)
                    .unwrap(),
                Some(true)
            );
            runtime.run_frame(view).unwrap();
            assert_eq!(runtime.focused_element(), focused);
            let value = controller.value();
            let corrected = if caret < 0 {
                text.len()
            } else {
                caret as usize
            };
            assert_eq!(value.text, text);
            let base = if select_all && caret < 0 {
                0
            } else {
                corrected
            };
            assert_eq!(value.selection, TextSelection::new(base, corrected));
            assert_eq!(
                value.composing,
                if select_all && caret < 0 {
                    None
                } else {
                    expected
                }
            );
            runtime
                .publish_flutter_text_input_snapshot(&mut controls)
                .unwrap();
            let outgoing: Vec<_> = controls
                .take_platform_calls()
                .into_iter()
                .filter(|call| call.method == "TextInput.setEditingState")
                .collect();
            if caret < 0 {
                assert_eq!(outgoing.len(), 1);
                assert_eq!(outgoing[0].arguments["selectionExtent"], json!(corrected));
                assert_eq!(outgoing[0].arguments["selectionBase"], json!(base));
            } else {
                assert!(outgoing.is_empty());
            }
        }
    }
}

#[test]
fn formatter_sees_composition_before_the_unset_caret_is_repaired() {
    use incular_widgets::{LengthLimitingTextInputFormatter, MaxLengthEnforcement};

    for mode in [
        MaxLengthEnforcement::TruncateAfterCompositionEnds,
        MaxLengthEnforcement::Enforced,
    ] {
        let controller = TextEditingController::new();
        let mut runtime = Runtime::new(
            EditableText::new(controller.clone())
                .autofocus(true)
                .text_direction(TextDirection::Ltr)
                .input_formatter(LengthLimitingTextInputFormatter::with_enforcement(5, mode))
                .into(),
        )
        .unwrap();
        runtime.set_text_target_platform(TargetPlatform::Android);
        runtime
            .run_frame(Constraints::tight(Size::new(800., 600.)))
            .unwrap();
        let client = runtime.flutter_text_input_configuration().unwrap().0;
        let deferred = mode == MaxLengthEnforcement::TruncateAfterCompositionEnds;
        for (text, caret, begin, end) in [
            ("abcde", 5, 1, if deferred { 5 } else { 3 }),
            ("abcdef", -1, 2, 5),
        ] {
            let wire = json!({"method":"TextInputClient.updateEditingState","args":[client.get(),{
                "text":text,"selectionBase":caret,"selectionExtent":caret,
                "selectionAffinity":"TextAffinity.downstream","selectionIsDirectional":false,
                "composingBase":begin,"composingExtent":end,
            }]})
            .to_string();
            assert_eq!(
                runtime
                    .handle_flutter_text_input_editing_call(wire.as_bytes())
                    .unwrap(),
                Some(true)
            );
        }
        let value = controller.value();
        if deferred {
            // Flutter allows the live composition to exceed the limit first.
            // The caret is then repaired and the off-caret range is lost.
            assert_eq!(value.text, "abcdef");
            assert_eq!(value.selection, TextSelection::collapsed(6));
            assert_eq!(value.composing, None);
        } else {
            // A formatter rejection must not normalize the old accepted
            // input state as though it were the rejected incoming value.
            assert_eq!(value.text, "abcde");
            assert_eq!(value.selection, TextSelection::collapsed(5));
            assert_eq!(value.composing, Some(TextRange::new(1, 3)));
        }
    }
}
