//! Custom clipboard affordances on a focused neutral editor.
use std::{cell::Cell, rc::Rc};

use incular_config::{Constraints, TextDirection};
use incular_core::{InputEvent, Offset, PointerPhase, Size};
use incular_runtime::Runtime;
use incular_semantics::{SemanticAction, SemanticActionKind, SemanticNode, SemanticRole};
use incular_text::{TextEditingController, TextSelection};
use incular_widgets::{EditableText, FocusNode, Semantics, Widget};

const SIZE: Size = Size {
    width: 300.,
    height: 40.,
};
const CLIPBOARD: [SemanticActionKind; 3] = [
    SemanticActionKind::Copy,
    SemanticActionKind::Cut,
    SemanticActionKind::Paste,
];

fn editor(runtime: &Runtime) -> &SemanticNode {
    let fields = runtime
        .tree()
        .semantics()
        .iter()
        .filter_map(|(_, node)| (node.role == SemanticRole::TextField).then_some(node))
        .collect::<Vec<_>>();
    let [field] = fields.as_slice() else {
        panic!("expected one editable semantic node")
    };
    field
}

fn frame(rt: &mut Runtime) {
    rt.run_frame(Constraints::tight(SIZE)).unwrap();
}

fn tap(rt: &mut Runtime) {
    for phase in [PointerPhase::Down, PointerPhase::Up] {
        let _ = rt.handle_input(InputEvent::Pointer {
            phase,
            position: Offset::new(200., 14.),
        });
    }
    frame(rt);
}

#[test]
fn custom_editor_clipboard_actions_can_be_enabled_and_dispatched_without_a_toolbar() {
    let controller = TextEditingController::with_text("test");
    controller.set_selection(TextSelection::collapsed(4));
    let focus = FocusNode::new();
    let counters: [Rc<Cell<u32>>; 3] = std::array::from_fn(|_| Rc::new(Cell::new(0)));
    let make = |enabled: [bool; 3]| -> Widget {
        let field = EditableText::new(controller.clone())
            .size(SIZE)
            .focus_node(focus.clone())
            .text_direction(TextDirection::Ltr);
        let mut semantics = Semantics::new(field);
        for (index, available) in enabled.into_iter().enumerate() {
            if available {
                let count = counters[index].clone();
                let callback = move || count.set(count.get() + 1);
                semantics = match index {
                    0 => semantics.on_copy(callback),
                    1 => semantics.on_cut(callback),
                    2 => semantics.on_paste(callback),
                    _ => unreachable!(),
                };
            }
        }
        semantics.into()
    };
    let mut runtime = Runtime::new(make([false; 3])).unwrap();
    frame(&mut runtime);
    tap(&mut runtime);
    assert!(focus.has_primary_focus());
    assert_eq!(controller.selection(), TextSelection::collapsed(4));
    let key = editor(&runtime).id;
    let root = runtime.tree().root().unwrap();
    for (step, enabled) in [
        [false, false, false],
        [true, false, false],
        [false, false, true],
        [false, true, false],
        [true, true, true],
    ]
    .into_iter()
    .enumerate()
    {
        if step > 0 {
            runtime.schedule_update(root, make(enabled)).unwrap();
            frame(&mut runtime);
        }
        let node = editor(&runtime);
        assert_eq!(node.id, key);
        assert_eq!(node.value.as_deref(), Some("test"));
        assert!(node.state.focusable && node.state.focused);
        for (index, action) in CLIPBOARD.into_iter().enumerate() {
            assert_eq!(
                node.actions.contains(&action),
                enabled[index],
                "step {step}: {action:?}"
            );
        }
        for expected in [
            SemanticActionKind::MoveCursorBackwardByCharacter,
            SemanticActionKind::MoveCursorBackwardByWord,
            SemanticActionKind::SetSelection,
            SemanticActionKind::SetText,
            SemanticActionKind::Focus,
        ] {
            assert!(
                node.actions.contains(&expected),
                "step {step}: {expected:?}"
            );
        }
        assert_eq!(
            node.actions.len(),
            5 + enabled.into_iter().filter(|x| *x).count(),
            "step {step}"
        );
    }
    for action in [
        SemanticAction::Copy,
        SemanticAction::Cut,
        SemanticAction::Paste,
    ] {
        assert!(runtime.dispatch_semantic_action(key, action));
    }
    assert_eq!(counters.each_ref().map(|value| value.get()), [1, 1, 1]);
    assert_eq!(controller.text(), "test");
    assert_eq!(controller.selection(), TextSelection::collapsed(4));

    runtime.schedule_update(root, make([false; 3])).unwrap();
    frame(&mut runtime);
    for action in [
        SemanticAction::Copy,
        SemanticAction::Cut,
        SemanticAction::Paste,
    ] {
        assert!(!runtime.dispatch_semantic_action(key, action));
    }
    assert_eq!(counters.each_ref().map(|value| value.get()), [1, 1, 1]);
}
