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

#[test]
fn semantic_paste_follows_clipboard_status_focus_and_editability() {
    let controller = TextEditingController::with_text("abcd");
    let focus = FocusNode::new();
    let mut runtime = Runtime::new(field(&controller, &focus, false, false, true)).unwrap();
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Linux);
    runtime.set_clipboard(Box::<MemoryClipboard>::default());
    runtime.set_clipboard_text("XY");
    frame(&mut runtime);
    let root = runtime.tree().root().unwrap();
    let (node, _) = runtime
        .tree()
        .semantics()
        .iter()
        .find(|(_, node)| node.role == SemanticRole::TextField)
        .unwrap();
    let editor = runtime.tree().element_for_semantic_node(node).unwrap();
    let can_paste = |runtime: &Runtime| {
        runtime
            .tree()
            .semantics()
            .node(node)
            .unwrap()
            .actions
            .contains(&SemanticActionKind::Paste)
    };

    assert!(!can_paste(&runtime));
    assert!(!runtime.dispatch_semantic_action(node, SemanticAction::Paste));
    for phase in [PointerPhase::Down, PointerPhase::Up] {
        let _ = runtime.handle_input(InputEvent::Pointer {
            phase,
            position: Offset::new(2., 2.),
        });
    }
    controller.set_selection(TextSelection::new(1, 3));
    frame(&mut runtime);
    assert_eq!(runtime.focused_element(), Some(editor));
    assert!(can_paste(&runtime));
    assert!(
        !runtime
            .tree()
            .text_field_context_menu(editor)
            .unwrap()
            .is_showing()
    );
    assert!(runtime.dispatch_semantic_action(node, SemanticAction::Paste));
    assert_eq!(controller.text(), "aXYd");
    assert_eq!(controller.selection(), TextSelection::collapsed(3));

    runtime
        .schedule_update(root, field(&controller, &focus, true, false, true))
        .unwrap();
    frame(&mut runtime);
    assert!(!can_paste(&runtime));
    assert!(!runtime.dispatch_semantic_action(node, SemanticAction::Paste));
    runtime
        .schedule_update(root, field(&controller, &focus, false, true, true))
        .unwrap();
    frame(&mut runtime);
    assert!(can_paste(&runtime));

    runtime.set_clipboard_text("");
    frame(&mut runtime);
    assert!(!can_paste(&runtime));
    assert!(!runtime.dispatch_semantic_action(node, SemanticAction::Paste));
    assert_eq!(controller.text(), "aXYd");
}

struct ClipboardProbe {
    optimistic: bool,
    text: std::rc::Rc<std::cell::RefCell<String>>,
    presence_checks: std::rc::Rc<std::cell::Cell<u32>>,
    reads: std::rc::Rc<std::cell::Cell<u32>>,
}

impl incular_platform::Clipboard for ClipboardProbe {
    fn capabilities(&self) -> incular_platform::ClipboardCapabilities {
        incular_platform::Clipboard::capabilities(&MemoryClipboard::default())
    }

    fn read(
        &mut self,
        _: TransferReadRequest,
    ) -> Result<incular_platform::DataTransfer, incular_platform::ClipboardError> {
        panic!("the semantics pass must not take the editor's clipboard read path");
    }

    fn write(
        &mut self,
        _: incular_platform::DataTransfer,
    ) -> Result<incular_platform::ClipboardWriteReport, incular_platform::ClipboardError> {
        panic!("not needed by this fixture");
    }

    fn has_text(&mut self) -> bool {
        assert!(
            !self.optimistic,
            "a browser permission prompt must not be triggered"
        );
        self.presence_checks.set(self.presence_checks.get() + 1);
        !self.text.borrow().is_empty()
    }

    fn can_offer_semantic_paste(&mut self) -> bool {
        self.optimistic || self.has_text()
    }

    fn start_text_read(&mut self, complete: incular_platform::ClipboardTextReadCompletion) -> bool {
        self.reads.set(self.reads.get() + 1);
        complete(Ok(Some(self.text.borrow().clone())));
        true
    }
}

#[test]
fn only_explicit_semantic_paste_reads_text_and_passive_status_is_not_polled() {
    use incular_runtime::ApplicationLifecycle;
    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
    };

    for optimistic in [false, true] {
        let text = Rc::new(RefCell::new(String::new()));
        let presence_checks = Rc::new(Cell::new(0));
        let reads = Rc::new(Cell::new(0));
        let controller = TextEditingController::new();
        let focus = FocusNode::new();
        let mut runtime = Runtime::new(field(&controller, &focus, false, false, true)).unwrap();
        runtime.set_text_shortcut_platform(TextShortcutPlatform::Linux);
        runtime.set_clipboard(Box::new(ClipboardProbe {
            optimistic,
            text: text.clone(),
            presence_checks: presence_checks.clone(),
            reads: reads.clone(),
        }));
        frame(&mut runtime);
        assert_eq!(presence_checks.get(), 0);
        focus.request_focus();
        frame(&mut runtime);
        let editor = runtime.focused_element().unwrap();
        let node = runtime.tree().semantic_node_for_element(editor).unwrap();
        let offers_paste = |runtime: &Runtime| {
            runtime
                .tree()
                .semantics()
                .node(node)
                .unwrap()
                .actions
                .contains(&SemanticActionKind::Paste)
        };
        assert_eq!(presence_checks.get(), u32::from(!optimistic));
        assert_eq!(offers_paste(&runtime), optimistic);
        assert_eq!(reads.get(), 0);

        *text.borrow_mut() = "text from clipboard".to_owned();
        frame(&mut runtime);
        assert_eq!(presence_checks.get(), u32::from(!optimistic));
        assert_eq!(offers_paste(&runtime), optimistic);
        assert!(runtime.transition_lifecycle(ApplicationLifecycle::Active));
        frame(&mut runtime);
        assert_eq!(presence_checks.get(), 2 * u32::from(!optimistic));
        assert!(offers_paste(&runtime));
        assert_eq!(reads.get(), 0);

        assert!(runtime.dispatch_semantic_action(node, SemanticAction::Paste));
        assert_eq!(reads.get(), 1);
        frame(&mut runtime);
        assert_eq!(controller.text(), "text from clipboard");
    }
}
