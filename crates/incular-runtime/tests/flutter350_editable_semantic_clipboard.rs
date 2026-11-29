use incular_config::{Constraints, TextDirection};
use incular_core::{InputEvent, Offset, PointerPhase, Size};
use incular_platform::{MemoryClipboard, TransferReadRequest};
use incular_runtime::{Runtime, TextShortcutPlatform};
use incular_semantics::{SemanticAction, SemanticActionKind, SemanticNodeId, SemanticRole};
use incular_text::{TextEditingController, TextSelection};
use incular_widgets::{EditableText, FocusNode, SizedBox, Widget};

const VIEW: Size = Size {
    width: 240.,
    height: 80.,
};

fn field(
    controller: &TextEditingController,
    focus: &FocusNode,
    read_only: bool,
    obscure: bool,
    interactive: bool,
) -> Widget {
    EditableText::new(controller.clone())
        .focus_node(focus.clone())
        .text_direction(TextDirection::Ltr)
        .size(VIEW)
        .context_menu_builder(|_, _| SizedBox::shrink().into())
        .select_all_on_focus(false)
        .read_only(read_only)
        .obscure_text(obscure)
        .enable_interactive_selection(interactive)
        .into()
}

fn frame(runtime: &mut Runtime) {
    runtime.run_frame(Constraints::tight(VIEW)).unwrap();
}

fn check_actions(runtime: &Runtime, node: SemanticNodeId, copy: bool, cut: bool) {
    let actions = &runtime.tree().semantics().node(node).unwrap().actions;
    assert_eq!(
        actions.contains(&SemanticActionKind::Copy),
        copy,
        "{actions:?}"
    );
    assert_eq!(
        actions.contains(&SemanticActionKind::Cut),
        cut,
        "{actions:?}"
    );
}

fn clipboard(runtime: &mut Runtime) -> String {
    runtime
        .read_clipboard(TransferReadRequest::all())
        .unwrap()
        .plain_text_value()
        .unwrap()
        .unwrap()
        .to_string()
}

#[test]
fn copy_and_cut_work_without_a_visible_toolbar_and_respect_editor_state() {
    for platform in [TextShortcutPlatform::Linux, TextShortcutPlatform::Android] {
        exercise_clipboard_actions(platform);
    }
}

fn exercise_clipboard_actions(platform: TextShortcutPlatform) {
    let controller = TextEditingController::with_text("ABCDEFG");
    let focus = FocusNode::new();
    let mut runtime = Runtime::new(field(&controller, &focus, false, false, true)).unwrap();
    runtime.set_text_shortcut_platform(platform);
    runtime.set_clipboard(Box::<MemoryClipboard>::default());
    runtime.set_clipboard_text("unchanged");
    frame(&mut runtime);
    let root = runtime.tree().root().unwrap();
    let node = runtime
        .tree()
        .semantics()
        .iter()
        .find(|(_, node)| node.role == SemanticRole::TextField)
        .unwrap()
        .0;
    let element = runtime.tree().element_for_semantic_node(node).unwrap();

    controller.set_selection(TextSelection::new(0, 7));
    frame(&mut runtime);
    check_actions(&runtime, node, false, false);
    assert!(!runtime.dispatch_semantic_action(node, SemanticAction::Copy));
    assert_eq!(clipboard(&mut runtime), "unchanged");

    for phase in [PointerPhase::Down, PointerPhase::Up] {
        let _ = runtime.handle_input(InputEvent::Pointer {
            phase,
            position: Offset::new(2., 2.),
        });
    }
    controller.set_selection(TextSelection::collapsed(7));
    frame(&mut runtime);
    assert_eq!(runtime.focused_element(), Some(element));
    check_actions(&runtime, node, false, false);

    controller.set_selection(TextSelection::new(0, 7));
    frame(&mut runtime);
    check_actions(&runtime, node, true, true);
    assert!(
        !runtime
            .tree()
            .text_field_context_menu(element)
            .unwrap()
            .is_showing()
    );
    assert!(runtime.dispatch_semantic_action(node, SemanticAction::Copy));
    assert!(
        !runtime
            .tree()
            .text_field_context_menu(element)
            .unwrap()
            .is_showing()
    );
    assert_eq!(clipboard(&mut runtime), "ABCDEFG");
    assert_eq!(controller.text(), "ABCDEFG");
    assert_eq!(
        controller.selection(),
        if platform == TextShortcutPlatform::Android {
            TextSelection::collapsed(7)
        } else {
            TextSelection::new(0, 7)
        },
    );
    controller.set_selection(TextSelection::new(0, 7));

    for (read_only, obscure, interactive) in [
        (true, false, true),
        (false, true, true),
        (false, false, false),
    ] {
        runtime
            .schedule_update(
                root,
                field(&controller, &focus, read_only, obscure, interactive),
            )
            .unwrap();
        frame(&mut runtime);
        assert_eq!(runtime.focused_element(), Some(element));
        check_actions(&runtime, node, read_only, false);
        assert!(!runtime.dispatch_semantic_action(node, SemanticAction::Cut));
        if !read_only {
            assert!(!runtime.dispatch_semantic_action(node, SemanticAction::Copy));
        }
    }
    assert_eq!(clipboard(&mut runtime), "ABCDEFG");

    runtime
        .schedule_update(root, field(&controller, &focus, false, false, true))
        .unwrap();
    controller.set_selection(TextSelection::new(0, 3));
    frame(&mut runtime);
    check_actions(&runtime, node, true, true);
    assert!(runtime.dispatch_semantic_action(node, SemanticAction::Cut));
    assert_eq!(clipboard(&mut runtime), "ABC");
    assert_eq!(controller.text(), "DEFG");
    assert_eq!(controller.selection(), TextSelection::collapsed(0));
}
