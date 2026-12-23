//! Popups whose content is built only while they show still open, act and
//! close as before.

use std::{cell::Cell, rc::Rc};

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, InputEvent, Offset, PointerPhase, Size};
use incular_material::{
    Dialog, DropdownMenu, DropdownMenuEntry, Tooltip, TooltipController, show_dialog,
};
use incular_runtime::Runtime;
use incular_widgets::{Column, Directionality, Text, Widget};

fn mount(child: impl Into<Widget>) -> Runtime {
    let page = Directionality::new(TextDirection::Ltr, Column::new([child.into()]));
    let mut runtime = Runtime::new(page.into()).expect("mount");
    frame(&mut runtime);
    runtime
}

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(400., 600.)))
        .expect("frame");
}

fn shows(runtime: &Runtime, label: &str) -> bool {
    runtime
        .tree()
        .semantics()
        .iter()
        .any(|(_, node)| node.label.as_deref() == Some(label))
}

fn click(runtime: &mut Runtime, position: Offset) {
    for phase in [PointerPhase::Down, PointerPhase::Up] {
        let _ = runtime.handle_input(InputEvent::Pointer { phase, position });
    }
    frame(runtime);
}

#[test]
fn a_dropdown_menu_opens_with_its_entries_and_closes_on_a_choice() {
    let chosen = Rc::new(Cell::new(None));
    let menu = DropdownMenu::new([
        DropdownMenuEntry::new(1, "One"),
        DropdownMenuEntry::new(2, "Two"),
    ])
    .width(200.)
    .on_selected({
        let chosen = chosen.clone();
        move |value| chosen.set(value)
    });
    let mut runtime = mount(menu);
    assert!(!shows(&runtime, "One") && !shows(&runtime, "Two"));

    click(&mut runtime, Offset::new(20., 15.));
    assert!(shows(&runtime, "One") && shows(&runtime, "Two"));

    let entry = runtime
        .tree()
        .semantics()
        .iter()
        .find_map(|(id, node)| (node.label.as_deref() == Some("Two")).then_some(id))
        .expect("entry");
    assert!(runtime.dispatch_semantic_action(entry, incular_semantics::SemanticAction::Activate));
    frame(&mut runtime);
    assert_eq!(chosen.get(), Some(2));
    assert!(!shows(&runtime, "One"), "a choice closes the menu");
}

#[test]
fn a_dialog_handle_shows_its_dialog_only_while_open() {
    let handle = show_dialog(Dialog::builder().child(Text::new("Delete it?")).build());
    handle.close();
    let mut runtime = mount(handle.present(Text::new("Page")));
    for _ in 0..2 {
        assert!(shows(&runtime, "Page") && !shows(&runtime, "Delete it?"));
        handle.open();
        frame(&mut runtime);
        assert!(shows(&runtime, "Delete it?"));
        handle.close();
        frame(&mut runtime);
    }
    assert!(shows(&runtime, "Page") && !shows(&runtime, "Delete it?"));
}

#[test]
fn a_tooltip_opens_again_after_it_closed() {
    let controller = TooltipController::new();
    let anchor = Widget::box_(Size::new(10., 10.), Color::WHITE);
    let mut runtime = mount(Tooltip::new("Hint", anchor).controller(controller.clone()));
    let elements = runtime.tree().element_count();
    for _ in 0..2 {
        controller.show();
        frame(&mut runtime);
        assert!(runtime.tree().element_count() > elements);
        controller.hide();
        frame(&mut runtime);
        assert_eq!(runtime.tree().element_count(), elements);
    }
}
