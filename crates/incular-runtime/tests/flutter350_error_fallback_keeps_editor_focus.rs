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
