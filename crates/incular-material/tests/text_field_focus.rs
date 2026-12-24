//! A Material text field is one focus target: its editor.

use incular_config::Constraints;
use incular_core::{Code, InputEvent, KeyboardEvent, KeyboardKey, NamedKey, Size};
use incular_material::TextField;
use incular_runtime::{Runtime, Signal};
use incular_text::TextEditingController;
use incular_widgets::{
    AutofillGroup, Builder, Column, Directionality, EditableText, FocusNode, StateSetter,
    StatefulBuilder, TextDirection, Widget,
};
use std::{cell::RefCell, rc::Rc};

const VIEW: Size = Size {
    width: 300.,
    height: 200.,
};

fn mount(fields: Vec<Widget>) -> Runtime {
    let page = Directionality::new(TextDirection::Ltr, Column::new(fields));
    let mut runtime = Runtime::new(page.into()).expect("mount");
    frame(&mut runtime);
    runtime
}

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(VIEW))
        .expect("a frame");
}

fn tab(runtime: &mut Runtime) {
    for event in [
        KeyboardEvent::key_down(KeyboardKey::Named(NamedKey::Tab), Code::Tab),
        KeyboardEvent::key_up(KeyboardKey::Named(NamedKey::Tab), Code::Tab),
    ] {
        let _ = runtime.handle_input(InputEvent::Key(event));
        frame(runtime);
    }
}

#[test]
fn a_field_with_a_focus_node_is_one_tab_stop() {
    let nodes = [FocusNode::new(), FocusNode::new(), FocusNode::new()];
    let texts = [(); 3].map(|()| TextEditingController::new());
    let fields = nodes
        .iter()
        .zip(&texts)
        .map(|(node, text)| Widget::from(TextField::new(text.clone()).focus_node(node.clone())));
    let mut runtime = mount(fields.collect());
    for (index, text) in texts.iter().enumerate() {
        tab(&mut runtime);
        let focused: Vec<_> = nodes.iter().map(FocusNode::has_primary_focus).collect();
        assert_eq!(focused, [0, 1, 2].map(|node| node == index));
        let _ = runtime.handle_input(InputEvent::Text("a".into()));
        assert_eq!(text.text(), "a", "the focused field takes what is typed");
    }
}

#[test]
fn a_field_takes_focus_without_a_node_of_the_application() {
    let text = TextEditingController::new();
    let mut runtime = mount(vec![TextField::new(text.clone()).autofocus(true).into()]);
    let _ = runtime.handle_input(InputEvent::Text("a".into()));
    assert_eq!(text.text(), "a");
}

#[test]
fn a_field_keeps_the_focus_when_its_parent_is_built_again() {
    let text = TextEditingController::new();
    let setter: Rc<RefCell<Option<StateSetter>>> = Rc::default();
    let form = StatefulBuilder::new({
        let (text, setter) = (text.clone(), Rc::clone(&setter));
        move |_, set_state| {
            *setter.borrow_mut() = Some(set_state);
            TextField::new(text.clone()).autofocus(true).into()
        }
    });
    let mut runtime = mount(vec![form.into()]);
    for (letter, typed) in [("a", "a"), ("b", "ab"), ("c", "abc")] {
        let _ = runtime.handle_input(InputEvent::Text(letter.into()));
        assert_eq!(text.text(), typed);
        assert!(setter.borrow().as_ref().unwrap().set_state(|| ()));
        frame(&mut runtime);
    }
}

#[test]
fn a_field_that_cannot_request_focus_is_no_tab_stop() {
    let nodes = [FocusNode::new(), FocusNode::new()];
    let field =
        |node: &FocusNode| TextField::new(TextEditingController::new()).focus_node(node.clone());
    let mut runtime = mount(vec![
        field(&nodes[0]).can_request_focus(false).into(),
        field(&nodes[1]).into(),
    ]);
    tab(&mut runtime);
    assert!(!nodes[0].has_focus());
    assert!(nodes[1].has_primary_focus());
}

#[test]
fn a_tap_from_an_accessibility_tool_starts_editing() {
    use incular_platform::TextInputCommand;
    use incular_semantics::{SemanticAction, SemanticActionKind, SemanticRole};

    let tap = |field: TextField| {
        let mut runtime = mount(vec![field.into()]);
        let (id, offered) = runtime
            .tree()
            .semantics()
            .iter()
            .find_map(|(id, node)| {
                (node.role == SemanticRole::TextField)
                    .then(|| (id, node.actions.contains(&SemanticActionKind::Activate)))
            })
            .expect("one node stands for the field");
        assert_eq!(
            runtime.dispatch_semantic_action(id, SemanticAction::Activate),
            offered
        );
        frame(&mut runtime);
        (offered, id, runtime)
    };
    let shows_keyboard = |runtime: &mut Runtime| {
        runtime
            .take_text_input_commands()
            .iter()
            .any(|command| matches!(command, TextInputCommand::Show { .. }))
    };
    let text = TextEditingController::new();
    let (offered, field, mut runtime) = tap(TextField::new(text.clone()));
    assert!(offered);
    assert!(shows_keyboard(&mut runtime));
    // The user may have closed the keyboard in the meantime.
    for action in [SemanticAction::Activate, SemanticAction::Focus] {
        assert!(!shows_keyboard(&mut runtime));
        assert!(runtime.dispatch_semantic_action(field, action));
        frame(&mut runtime);
        assert!(shows_keyboard(&mut runtime));
    }
    let _ = runtime.handle_input(InputEvent::Text("a".into()));
    assert_eq!(text.text(), "a");
    assert!(!tap(TextField::new(TextEditingController::new()).read_only(true)).0);
    assert!(!tap(TextField::new(TextEditingController::new()).enabled(false)).0);
}

#[test]
fn a_form_that_takes_the_place_of_a_text_field_is_seen_by_autofill() {
    let page = Signal::new(0_u32);
    let focus = FocusNode::new();
    let body = {
        let (page, focus) = (page.clone(), focus.clone());
        let [name, password]: [_; 2] = std::array::from_fn(|_| TextEditingController::new());
        Builder::new(move |_| {
            let body: Widget = if page.get() == 0 {
                TextField::new(name.clone()).into()
            } else {
                AutofillGroup::new(Column::new([
                    EditableText::new(name.clone())
                        .focus_node(focus.clone())
                        .autofill_hints(Some(["username"])),
                    EditableText::new(password.clone()).autofill_hints(Some(["password"])),
                ]))
                .into()
            };
            Directionality::new(TextDirection::Ltr, body).into()
        })
    };
    let limits = Constraints::tight(Size::new(400., 600.));
    let mut runtime = Runtime::new(body.into()).unwrap();
    runtime.run_frame(limits).unwrap();
    page.set(1);
    runtime.run_frame(limits).unwrap();
    focus.request_focus();
    runtime.run_frame(limits).unwrap();
    assert_eq!(runtime.autofill_fields().len(), 2);
}
