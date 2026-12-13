#![cfg(panic = "unwind")]

use std::{cell::RefCell, rc::Rc};

use incular_config::{Constraints, TextDirection};
use incular_core::{
    Code, Color, FlutterError, InputEvent, KeyboardEvent, KeyboardKey, NamedKey, Offset,
    PointerPhase, Size,
};
use incular_rendering::PaintCommand;
use incular_runtime::Runtime;
use incular_text::{TextEditingController, TextSelection};
use incular_widgets::{Builder, EditableText, FocusNode, Positioned, SizedBox, Stack, Widget};

const FAILURE: &str = "neighbor failed to build";

#[test]
fn a_default_fallback_does_not_steal_the_editors_focus_or_selection() {
    let focus = FocusNode::new();
    let text = TextEditingController::with_text("draft");
    let key = "draft editor".into();
    let scene = |failing: bool| {
        let editor = Widget::from(
            EditableText::new(text.clone())
                .focus_node(focus.clone())
                .text_direction(TextDirection::Ltr),
        )
        .with_key("draft editor");
        let neighbor = Builder::new(move |_| {
            assert!(!failing, "{FAILURE}");
            SizedBox::expand().into()
        });
        Stack::new([
            Positioned::new(editor)
                .left(10.)
                .top(10.)
                .width(200.)
                .height(36.),
            Positioned::new(neighbor)
                .left(10.)
                .top(60.)
                .width(200.)
                .height(100.),
        ])
        .text_direction(TextDirection::Ltr)
        .into()
    };
    let mut runtime = Runtime::new(scene(false)).unwrap();
    let bounds = Constraints::tight(Size::new(320., 240.));
    runtime.run_frame(bounds).unwrap();
    let editor = runtime.tree().element_with_key(&key).unwrap();
    for phase in [PointerPhase::Down, PointerPhase::Up] {
        let _ = runtime.handle_input(InputEvent::Pointer {
            phase,
            position: Offset::new(20., 20.),
        });
    }
    runtime.run_frame(bounds).unwrap();
    assert!(focus.has_primary_focus());
    text.set_selection(TextSelection::new(1, 3));

    let reports = Rc::new(RefCell::new(Vec::new()));
    FlutterError::with_error_handler(
        {
            let reports = reports.clone();
            move |details| {
                reports
                    .borrow_mut()
                    .push(details.summary().as_str().to_owned())
            }
        },
        || {
            let root = runtime.tree().root().unwrap();
            runtime.schedule_update(root, scene(true)).unwrap();
            let (failed, _) = runtime.run_frame(bounds).unwrap();
            let background = if cfg!(debug_assertions) {
                Color::rgba(0x90, 0, 0, 0xf0)
            } else {
                Color::rgba(0xc0, 0xc0, 0xc0, 0xf0)
            };
            let paints_error = |commands: &[PaintCommand]| {
                commands.iter().any(|command| {
                    matches!(command, PaintCommand::Rect { rect, color }
                if *color == background && rect.size == Size::new(200., 100.))
                })
            };
            assert!(paints_error(failed.expanded().commands()));
            assert_eq!(*reports.borrow(), [FAILURE]);
            assert_eq!(runtime.tree().element_with_key(&key), Some(editor));
            assert!(focus.has_primary_focus());
            assert_eq!(text.selection(), TextSelection::new(1, 3));

            let backspace = KeyboardKey::Named(NamedKey::Backspace);
            assert!(runtime.dispatch_keyboard_event(KeyboardEvent::key_down(
                backspace.clone(),
                Code::Backspace
            )));
            let _ =
                runtime.dispatch_keyboard_event(KeyboardEvent::key_up(backspace, Code::Backspace));
            assert_eq!(text.text(), "dft");
            assert_eq!(text.selection(), TextSelection::collapsed(1));

            runtime.schedule_update(root, scene(false)).unwrap();
            let (recovered, _) = runtime.run_frame(bounds).unwrap();
            assert!(!paints_error(recovered.expanded().commands()));
            assert_eq!(*reports.borrow(), [FAILURE]);
            assert_eq!(runtime.tree().element_with_key(&key), Some(editor));
            assert!(focus.has_primary_focus());
            assert_eq!(text.selection(), TextSelection::collapsed(1));
            runtime.tree().verify_invariants().unwrap();
        },
    );
}

#[test]
fn a_failed_builder_retires_its_own_editors_client_before_the_replacement_can_focus() {
    use incular_platform::TextInputCommand;
    use serde_json::json;

    let focus = FocusNode::new();
    let controller = TextEditingController::with_text("draft");
    let key = "editor inside fallible builder".into();
    let scene = |failing: bool| {
        Builder::new({
            let focus = focus.clone();
            let controller = controller.clone();
            move |_| {
                assert!(!failing, "editor builder failed");
                Widget::from(
                    EditableText::new(controller.clone())
                        .focus_node(focus.clone())
                        .text_direction(TextDirection::Ltr),
                )
                .with_key("editor inside fallible builder")
            }
        })
        .into()
    };
    let bounds = Constraints::tight(Size::new(320., 100.));
    let mut runtime = Runtime::new(scene(false)).unwrap();
    runtime.set_text_shortcut_platform(incular_runtime::TextShortcutPlatform::Android);
    let root = runtime.tree().root().unwrap();
    let tap = |runtime: &mut Runtime| {
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            let _ = runtime.handle_input(InputEvent::Pointer {
                phase,
                position: Offset::new(20., 15.),
            });
        }
        runtime.run_frame(bounds).unwrap();
    };
    runtime.run_frame(bounds).unwrap();
    tap(&mut runtime);
    let mounted = runtime.tree().element_with_key(&key).unwrap();
    assert_eq!(runtime.focused_element(), Some(mounted));
    assert!(focus.has_primary_focus());
    let old_client = runtime.flutter_text_input_configuration().unwrap().0;
    let composing = serde_json::to_vec(&json!({
        "method": "TextInputClient.updateEditingState",
        "args": [old_client.get(), {
            "text": "draftあ", "selectionBase": 6, "selectionExtent": 6,
            "selectionAffinity": "TextAffinity.downstream", "selectionIsDirectional": false,
            "composingBase": 5, "composingExtent": 6,
        }],
    }))
    .unwrap();
    assert_eq!(
        runtime
            .handle_flutter_text_input_editing_call(&composing)
            .unwrap(),
        Some(true)
    );
    assert_eq!(
        controller.composing(),
        Some(incular_text::TextRange::new(5, 8))
    );
    let _ = runtime.take_text_input_commands();
    let reports = Rc::new(RefCell::new(Vec::new()));
    FlutterError::with_error_handler(
        {
            let reports = reports.clone();
            move |details| {
                reports
                    .borrow_mut()
                    .push(details.summary().as_str().to_owned())
            }
        },
        || {
            runtime.schedule_update(root, scene(true)).unwrap();
            let (failed, _) = runtime.run_frame(bounds).unwrap();
            let error_color = if cfg!(debug_assertions) {
                Color::rgba(0x90, 0, 0, 0xf0)
            } else {
                Color::rgba(0xc0, 0xc0, 0xc0, 0xf0)
            };
            assert!(failed.expanded().commands().iter().any(|cmd| matches!(
                cmd, PaintCommand::Rect { color, .. } if *color == error_color
            )));
            assert_eq!(reports.borrow().as_slice(), ["editor builder failed"]);
            assert!(runtime.tree().element_with_key(&key).is_none());
            assert_ne!(runtime.focused_element(), Some(mounted));
            assert!(!focus.has_primary_focus());
            assert!(runtime.flutter_text_input_configuration().is_none());
            assert!(
                runtime
                    .take_text_input_commands()
                    .iter()
                    .any(|cmd| matches!(
                        cmd, TextInputCommand::Clear { client } if *client == old_client
                    ))
            );
            let old_message = serde_json::to_vec(&json!({
                "method": "TextInputClient.updateEditingState",
                "args": [old_client.get(), {
                    "text": "stale", "selectionBase": 5, "selectionExtent": 5,
                    "selectionAffinity": "TextAffinity.downstream", "selectionIsDirectional": false,
                    "composingBase": -1, "composingExtent": -1,
                }],
            }))
            .unwrap();
            assert_eq!(
                runtime
                    .handle_flutter_text_input_editing_call(&old_message)
                    .unwrap(),
                Some(false)
            );
            assert_eq!(controller.text(), "draftあ");
            assert_eq!(
                controller.composing(),
                Some(incular_text::TextRange::new(5, 8))
            );

            runtime.schedule_update(root, scene(false)).unwrap();
            runtime.run_frame(bounds).unwrap();
            let replacement = runtime.tree().element_with_key(&key).unwrap();
            assert_ne!(replacement, mounted);
            assert!(!focus.has_primary_focus());
            focus.request_focus();
            runtime.run_frame(bounds).unwrap();
            assert!(focus.has_primary_focus());
            assert_eq!(runtime.focused_element(), Some(replacement));
            assert_ne!(
                runtime.flutter_text_input_configuration().unwrap().0,
                old_client
            );
            assert_eq!(
                runtime
                    .handle_flutter_text_input_editing_call(&old_message)
                    .unwrap(),
                Some(false)
            );
            assert_eq!(controller.text(), "draftあ");
            assert_eq!(
                controller.composing(),
                Some(incular_text::TextRange::new(5, 8))
            );
            tap(&mut runtime);
            assert_eq!(controller.composing(), None);
            assert_eq!(controller.text(), "draftあ");
            runtime.tree().verify_invariants().unwrap();
        },
    );
}

#[test]
fn a_failing_focus_listener_does_not_interrupt_the_new_editors_keyboard_attachment() {
    use incular_platform::TextInputCommand;
    use incular_widgets::Focus;

    let scope = FocusNode::new();
    let focus = FocusNode::new();
    let text = TextEditingController::with_text("draft");
    let view = Constraints::tight(Size::new(300., 100.));
    let widget = Focus::new(
        EditableText::new(text.clone())
            .focus_node(focus.clone())
            .text_direction(TextDirection::Ltr),
    )
    .node(scope.clone())
    .on_focus_change(|focused| {
        if focused {
            panic!("focus listener failed");
        }
    });
    let mut runtime = Runtime::new(widget.into()).unwrap();
    runtime.run_frame(view).unwrap();
    let listeners = Rc::new(RefCell::new(Vec::new()));
    let _next_listener = scope.observe({
        let scope = scope.clone();
        let listeners = listeners.clone();
        move || listeners.borrow_mut().push(scope.has_focus())
    });
    let faults = Rc::new(RefCell::new(Vec::new()));
    FlutterError::with_error_handler(
        {
            let faults = faults.clone();
            move |details| faults.borrow_mut().push(details.clone())
        },
        || {
            for phase in [PointerPhase::Down, PointerPhase::Up] {
                let _ = runtime.handle_input(InputEvent::Pointer {
                    phase,
                    position: Offset::new(20., 15.),
                });
            }
            runtime.run_frame(view).unwrap();
            assert!(focus.has_primary_focus());
            assert!(scope.has_focus());
            assert!(listeners.borrow().contains(&true));
            assert_eq!(faults.borrow().len(), 1);
            let reports = faults.borrow();
            assert_eq!(reports[0].summary().as_str(), "focus listener failed");
            assert_eq!(
                reports[0].to_string_short(),
                "Exception caught by foundation library"
            );
            let report = reports[0].to_diagnostics_node();
            assert!(
                report.properties()[0]
                    .to_string_deep(incular_core::DiagnosticLevel::Info)
                    .contains("while dispatching notifications")
            );
            drop(reports);

            let client = runtime.flutter_text_input_configuration().unwrap().0;
            assert!(
                runtime
                    .take_text_input_commands()
                    .iter()
                    .any(|command| matches!(
                        command, TextInputCommand::SetClient { configuration, .. }
                            if configuration.client == client
                    ))
            );
            let _ = runtime.handle_input(InputEvent::Text("!".into()));
            assert!(text.text().contains('!'));
            runtime.tree().verify_invariants().unwrap();
        },
    );
}
