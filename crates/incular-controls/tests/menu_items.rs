//! `menu` parts: an item is pressed by pointer, keyboard and assistive
//! technology, a disabled one by none of them, and all of them are announced
//! as one menu.

use incular_config::{Constraints, TextDirection};
use incular_controls::menu::{Group, Item, Popup, Portal, Separator};
use incular_core::{
    Code, InputEvent, KeyboardEvent, KeyboardKey, NamedKey, Offset, PointerPhase, Size,
};
use incular_runtime::Runtime;
use incular_semantics::{Role, SemanticAction, SemanticActionKind, SemanticNode};
use incular_widgets::{Color, Column, Directionality, SizedBox, Text, Widget};
use std::{cell::RefCell, rc::Rc};

type Presses = Rc<RefCell<Vec<&'static str>>>;

fn item(label: &'static str, presses: &Presses) -> Item {
    let presses = Rc::clone(presses);
    Item::new(
        SizedBox::new()
            .width(120.)
            .height(30.)
            .child(Text::new(label)),
    )
    .on_press(move || presses.borrow_mut().push(label))
}

/// An open menu of `Open`, a disabled `Print`, a separator and a group that
/// holds `Delete`.
fn open_menu(presses: &Presses) -> Runtime {
    let items: Vec<Widget> = vec![
        item("Open", presses).into(),
        item("Print", presses).disabled(true).into(),
        Separator::new()
            .child(Widget::box_(Size::new(120., 1.), Color::BLACK))
            .into(),
        Group::new(item("Delete", presses)).into(),
    ];
    let menu = Portal::new(Widget::box_(Size::new(80., 30.), Color::WHITE))
        .overlay(Popup::new(Column::new(items)))
        .open(true);
    let mut runtime =
        Runtime::new(Directionality::new(TextDirection::Ltr, menu).into()).expect("mount menu");
    frame(&mut runtime);
    runtime
}

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(320., 240.)))
        .expect("frame");
}

fn press_key(runtime: &mut Runtime, code: Code) {
    let _ = runtime.handle_input(InputEvent::Key(KeyboardEvent::key_down(
        KeyboardKey::Named(NamedKey::Unidentified),
        code,
    )));
    frame(runtime);
}

fn node<'a>(runtime: &'a Runtime, label: &str) -> &'a SemanticNode {
    runtime
        .tree()
        .semantics()
        .iter()
        .map(|(_, node)| node)
        .find(|node| node.role == Role::MenuItem && node.label.as_deref() == Some(label))
        .expect("menu item node")
}

fn focused_label(runtime: &Runtime) -> Option<String> {
    runtime
        .tree()
        .semantics()
        .iter()
        .find(|(_, node)| node.role == Role::MenuItem && node.state.focused)
        .and_then(|(_, node)| node.label.clone())
}

fn click(runtime: &mut Runtime, label: &str) {
    let bounds = node(runtime, label).bounds;
    let position = bounds.origin + Offset::new(bounds.size.width / 2., bounds.size.height / 2.);
    for phase in [PointerPhase::Move, PointerPhase::Down, PointerPhase::Up] {
        let _ = runtime.handle_input(InputEvent::Pointer { phase, position });
        frame(runtime);
    }
}

#[test]
fn items_are_pressed_by_click_enter_space_and_assistive_technology() {
    let presses = Presses::default();
    let mut runtime = open_menu(&presses);

    click(&mut runtime, "Delete");
    assert_eq!(presses.borrow().as_slice(), ["Delete"]);

    presses.borrow_mut().clear();
    press_key(&mut runtime, Code::Tab);
    assert_eq!(focused_label(&runtime).as_deref(), Some("Open"));
    press_key(&mut runtime, Code::Enter);
    press_key(&mut runtime, Code::Space);
    assert_eq!(presses.borrow().as_slice(), ["Open", "Open"]);

    presses.borrow_mut().clear();
    let delete = node(&runtime, "Delete").id;
    assert!(runtime.dispatch_semantic_action(delete, SemanticAction::Activate));
    assert_eq!(presses.borrow().as_slice(), ["Delete"]);
}

#[test]
fn a_disabled_item_is_neither_pressed_nor_focused() {
    let presses = Presses::default();
    let mut runtime = open_menu(&presses);

    click(&mut runtime, "Print");
    let print = node(&runtime, "Print").id;
    let _ = runtime.dispatch_semantic_action(print, SemanticAction::Activate);
    frame(&mut runtime);
    assert!(presses.borrow().is_empty());

    press_key(&mut runtime, Code::Tab);
    assert_eq!(focused_label(&runtime).as_deref(), Some("Open"));
    for (code, expected) in [
        (Code::ArrowDown, "Delete"),
        (Code::ArrowUp, "Open"),
        (Code::ArrowUp, "Delete"),
    ] {
        press_key(&mut runtime, code);
        assert_eq!(
            focused_label(&runtime).as_deref(),
            Some(expected),
            "{code:?} skips the disabled item"
        );
    }
}

#[test]
fn parts_publish_menu_group_and_item_semantics() {
    let presses = Presses::default();
    let runtime = open_menu(&presses);

    let open = node(&runtime, "Open");
    assert_eq!(open.state.enabled_state(), Some(true));
    assert!(open.actions.contains(&SemanticActionKind::Activate));
    let print = node(&runtime, "Print");
    assert_eq!(print.state.enabled_state(), Some(false));
    assert!(!print.actions.contains(&SemanticActionKind::Activate));
    assert!(!print.actions.contains(&SemanticActionKind::Focus));

    for role in [Role::Menu, Role::Group] {
        assert!(
            runtime
                .tree()
                .semantics()
                .iter()
                .any(|(_, node)| node.role == role),
            "{role:?}"
        );
    }
    // Debug builds report an item that no menu holds.
    let issues = runtime.tree().debug_semantic_role_issues();
    assert!(issues.is_empty(), "{issues:?}");
}

#[test]
fn an_item_without_an_action_does_not_offer_one() {
    let menu = Popup::new(Item::new(Text::new("About")));
    let mut runtime =
        Runtime::new(Directionality::new(TextDirection::Ltr, menu).into()).expect("mount menu");
    frame(&mut runtime);
    assert!(
        !node(&runtime, "About")
            .actions
            .contains(&SemanticActionKind::Activate)
    );
}
