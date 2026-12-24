//! A Material text field is one focus target: its editor.

use incular_config::Constraints;
use incular_core::{Code, InputEvent, KeyboardEvent, KeyboardKey, NamedKey, Size};
use incular_material::TextField;
use incular_runtime::Runtime;
use incular_text::TextEditingController;
use incular_widgets::{
    Column, Directionality, FocusNode, StateSetter, StatefulBuilder, TextDirection, Widget,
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
