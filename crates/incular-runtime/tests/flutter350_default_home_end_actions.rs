use std::{cell::RefCell, rc::Rc};

use incular_config::{Constraints, TargetPlatform, TextDirection};
use incular_core::{Code, KeyboardEvent, KeyboardKey, Modifiers, NamedKey, Size};
use incular_runtime::Runtime;
use incular_text::TextEditingController;
use incular_widgets::{
    ActionScope, Actions, EditableText, ExpandSelectionToDocumentBoundaryIntent as Expand,
    ExtendSelectionToDocumentBoundaryIntent as Document, ExtendSelectionToLineBreakIntent as Line,
    Focus, FocusNode, SizedBox,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Command {
    Line(Line),
    Document(Document),
    Expand(Expand),
}

#[test]
fn home_end_default_intents_include_platform_specific_wrap_and_collapse_flags() {
    for platform in [
        TargetPlatform::Android,
        TargetPlatform::Fuchsia,
        TargetPlatform::Ios,
        TargetPlatform::Linux,
        TargetPlatform::MacOs,
        TargetPlatform::Windows,
    ] {
        let editor = FocusNode::new();
        let parent = FocusNode::new();
        let text = TextEditingController::with_text("dummy text");
        let observed = Rc::new(RefCell::new(Vec::new()));
        let mut lines = Actions::<Line>::typed();
        let mut documents = Actions::<Document>::typed();
        let mut expands = Actions::<Expand>::typed();
        for forward in [false, true] {
            for collapse in [false, true] {
                for wrap in [false, true] {
                    let intent = Line::new(forward, collapse, wrap);
                    let observed = observed.clone();
                    lines.register_handler(intent, move |call| {
                        observed.borrow_mut().push(Command::Line(*call.command()));
                        true
                    });
                }
                let intent = Document::new(forward, collapse);
                let observed = observed.clone();
                documents.register_handler(intent, move |call| {
                    observed
                        .borrow_mut()
                        .push(Command::Document(*call.command()));
                    true
                });
            }
            let intent = Expand::new(forward);
            let observed = observed.clone();
            expands.register_handler(intent, move |call| {
                observed.borrow_mut().push(Command::Expand(*call.command()));
                true
            });
        }
        let mut runtime = Runtime::new(
            ActionScope::new(
                Rc::new(lines),
                ActionScope::new(
                    Rc::new(documents),
                    ActionScope::new(
                        Rc::new(expands),
                        Focus::new(
                            SizedBox::new().width(201.).height(200.).child(
                                EditableText::new(text.clone())
                                    .focus_node(editor.clone())
                                    .text_direction(TextDirection::Ltr),
                            ),
                        )
                        .node(parent.clone()),
                    ),
                ),
            )
            .into(),
        )
        .unwrap();
        runtime.set_text_target_platform(platform);
        let layout = Constraints::tight(Size::new(800., 600.));
        runtime.run_frame(layout).unwrap();
        parent.request_focus();
        runtime.run_frame(layout).unwrap();

        let apple = matches!(platform, TargetPlatform::Ios | TargetPlatform::MacOs);
        let wraps = platform != TargetPlatform::Linux;
        for modifiers in [
            Modifiers::empty(),
            Modifiers::SHIFT,
            Modifiers::CONTROL,
            Modifiers::CONTROL | Modifiers::SHIFT,
        ] {
            for (forward, code, name) in [
                (false, Code::Home, NamedKey::Home),
                (true, Code::End, NamedKey::End),
            ] {
                let expected = if apple {
                    (modifiers == Modifiers::SHIFT).then_some(Command::Expand(Expand::new(forward)))
                } else if modifiers.ctrl() {
                    Some(Command::Document(Document::new(
                        forward,
                        !modifiers.shift(),
                    )))
                } else {
                    Some(Command::Line(Line::new(forward, !modifiers.shift(), wraps)))
                };
                let key = KeyboardKey::Named(name);
                let handled = runtime.dispatch_keyboard_event(KeyboardEvent {
                    modifiers,
                    ..KeyboardEvent::key_down(key.clone(), code)
                });
                let _ = runtime.dispatch_keyboard_event(KeyboardEvent {
                    modifiers,
                    ..KeyboardEvent::key_up(key, code)
                });
                assert_eq!(
                    handled,
                    expected.is_some(),
                    "{platform:?}, {code:?}, {modifiers:?}"
                );
                assert_eq!(
                    observed.take().as_slice(),
                    expected.as_slice(),
                    "{platform:?}, {code:?}, {modifiers:?}"
                );
                assert!(parent.has_primary_focus() && !editor.has_focus());
            }
        }
        assert_eq!(text.text(), "dummy text");
        assert!(text.selection_if_set().is_none());
    }
}
