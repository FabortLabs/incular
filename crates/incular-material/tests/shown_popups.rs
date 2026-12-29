//! Popups whose content is built only while they show still open, act and
//! close as before.

use std::{cell::Cell, rc::Rc};

use incular_config::{Constraints, EdgeInsets, TextDirection};
use incular_core::{Color, InputEvent, Offset, PointerPhase, Rect, Size};
use incular_material::{
    Dialog, DropdownButton, DropdownMenu, DropdownMenuEntry, DropdownMenuItem, PopupMenuButton,
    PopupMenuDivider, PopupMenuEntry, PopupMenuItem, PopupMenuPosition, SearchAnchor, TextField,
    Tooltip, TooltipController, search_suggestion, show_dialog,
};
use incular_runtime::Runtime;
use incular_text::TextEditingController;
use incular_widgets::{Column, Directionality, SizedBox, Text, Widget};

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
    .menu_height(100.)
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
fn opening_a_dropdown_menu_keeps_the_focus_to_filter_by_typing() {
    let text = TextEditingController::new();
    let menu = DropdownMenu::new([
        DropdownMenuEntry::new(1, "One"),
        DropdownMenuEntry::new(2, "Two"),
    ])
    .controller(text.clone())
    .enable_filter(true);
    let mut runtime = mount(menu);
    click(&mut runtime, Offset::new(60., 15.));
    assert!(shows(&runtime, "One") && shows(&runtime, "Two"));

    let _ = runtime.handle_input(InputEvent::Text("tw".into()));
    frame(&mut runtime);
    assert_eq!(text.text(), "tw");
    assert!(!shows(&runtime, "One") && shows(&runtime, "Two"));

    click(&mut runtime, Offset::new(60., 15.));
    assert!(!shows(&runtime, "Two"), "a second click closes the menu");
}

#[test]
fn a_dropdown_button_opens_with_limits_on_its_menu() {
    let button = DropdownButton::new([
        DropdownMenuItem::label("One").value(1),
        DropdownMenuItem::label("Two").value(2),
    ])
    .hint(Text::new("Choose"))
    .menu_width(150.)
    .menu_max_height(60.)
    .on_changed(|_| {});
    let mut runtime = mount(button);
    click(&mut runtime, Offset::new(200., 15.));
    let menu = runtime
        .tree()
        .semantics()
        .iter()
        .find_map(|(_, node)| {
            (node.role == incular_semantics::Role::Menu).then_some(node.bounds.size)
        })
        .expect("open menu");
    assert_eq!(menu, Size::new(150., 60.));
}

#[test]
fn a_text_field_with_a_tap_callback_still_takes_focus_and_text() {
    let text = TextEditingController::new();
    let taps = Rc::new(Cell::new(0));
    let mut runtime = mount(TextField::new(text.clone()).on_tap({
        let taps = taps.clone();
        move || taps.set(taps.get() + 1)
    }));
    click(&mut runtime, Offset::new(60., 15.));
    let _ = runtime.handle_input(InputEvent::Text("a".into()));
    assert_eq!((taps.get(), text.text().as_str()), (1, "a"));

    // Dragging a selection is no tap.
    for (phase, x) in [
        (PointerPhase::Down, 20.),
        (PointerPhase::Move, 90.),
        (PointerPhase::Up, 90.),
    ] {
        let position = Offset::new(x, 15.);
        let _ = runtime.handle_input(InputEvent::Pointer { phase, position });
    }
    assert_eq!(taps.get(), 1);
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

/// A popup in a window of its own is drawn again only when its part of the
/// scene differs from the last one, so an animation beside it must not
/// touch that part.
#[test]
fn an_animation_beside_an_open_menu_leaves_the_menu_unchanged() {
    use incular_rendering::{DisplayList, PaintCommand};
    // More entries than fit, so that the menu scrolls.
    let menu = DropdownButton::new(
        (0..30).map(|i| DropdownMenuItem::label(format!("Entry {i}")).value(i)),
    )
    .on_changed(|_| {});
    let page = Column::new([
        Widget::from(menu),
        incular_material::CircularProgressIndicator::new().into(),
    ]);
    let mut runtime = mount(page);
    click(&mut runtime, Offset::new(200., 15.));
    assert!(shows(&runtime, "Entry 1"));
    let mut now = std::time::Instant::now();
    let mut split = |runtime: &mut Runtime| -> (DisplayList, DisplayList) {
        now += std::time::Duration::from_millis(40);
        let (list, _) = runtime
            .run_frame_at(Constraints::tight(Size::new(400., 600.)), now)
            .expect("frame");
        let open = list
            .commands()
            .iter()
            .filter_map(|command| match command {
                PaintCommand::PushSurfacePartition { id } => Some(*id),
                _ => None,
            })
            .collect();
        let (page, popups) = list.detach_surface_partitions(&open);
        (page, popups.into_values().next().expect("an open menu"))
    };
    // The press on the button fades out first.
    for _ in 0..30 {
        split(&mut runtime);
    }
    let (page, menu) = split(&mut runtime);
    let (next_page, next_menu) = split(&mut runtime);
    assert_ne!(page, next_page, "the indicator turns");
    assert_eq!(menu, next_menu);
}

/// Where the node labelled `label` is in the window.
fn bounds(runtime: &Runtime, label: &str) -> Rect {
    runtime
        .tree()
        .semantics()
        .iter()
        .find_map(|(_, node)| (node.label.as_deref() == Some(label)).then_some(node.bounds))
        .unwrap_or_else(|| panic!("no {label}"))
}

fn middle(rect: Rect) -> f32 {
    rect.origin.y + rect.size.height / 2.
}

/// `child` with its top at 300 of the window's 600.
fn mount_low(child: impl Into<Widget>) -> Runtime {
    let page = Column::new([SizedBox::new().height(300.).into(), child.into()])
        .cross_axis_alignment(incular_widgets::CrossAxisAlignment::Start);
    let page = Directionality::new(TextDirection::Ltr, page);
    let mut runtime = Runtime::new(page.into()).expect("mount");
    frame(&mut runtime);
    runtime
}

#[test]
fn a_popup_menu_covers_its_button_and_can_open_below_it() {
    let menu = |position| {
        PopupMenuButton::new(|| -> Vec<PopupMenuEntry<u32>> {
            vec![
                PopupMenuItem::label("One").value(1).into(),
                PopupMenuDivider::new().into(),
                PopupMenuItem::label("Two").value(2).into(),
            ]
        })
        .child(SizedBox::square(40.))
        .position(position)
        .padding(EdgeInsets::zero())
    };
    let mut over = mount_low(menu(PopupMenuPosition::Over));
    click(&mut over, Offset::new(5., 305.));
    // 8 of padding, then half of a 48 px item.
    let one = middle(bounds(&over, "One"));
    assert!((one - 332.).abs() < 0.5, "{one}");
    let two = middle(bounds(&over, "Two"));
    assert!((two - one - 64.).abs() < 0.5, "a divider is 16 high: {two}");

    let mut under = mount_low(menu(PopupMenuPosition::Under));
    click(&mut under, Offset::new(5., 305.));
    let lower = middle(bounds(&under, "One")) - one;
    assert!(lower >= 36., "below the button: {lower}");
}

#[test]
fn a_dropdown_opens_with_its_value_over_the_button() {
    let dropdown = DropdownButton::new([
        DropdownMenuItem::label("One").value(1),
        DropdownMenuItem::label("Two").value(2),
        DropdownMenuItem::label("Three").value(3),
    ])
    .value(3)
    .on_changed(|_| {});
    let mut runtime = mount_low(dropdown);
    let button = middle(bounds(&runtime, "Three"));
    click(&mut runtime, Offset::new(5., button));
    let one = middle(bounds(&runtime, "One"));
    assert!((button - one - 96.).abs() < 1., "{button} {one}");
}

#[test]
fn a_search_view_covers_its_anchor_until_it_is_closed() {
    let anchor = SearchAnchor::bar(
        |controller| vec![search_suggestion(controller, "Apple")],
        "Search fruit",
    )
    .is_full_screen(false);
    let controller = anchor.controller().clone();
    let mut runtime = mount(anchor);
    let mut now = std::time::Instant::now();
    let mut wait = |runtime: &mut Runtime| {
        for _ in 0..4 {
            now += std::time::Duration::from_millis(400);
            runtime
                .run_frame_at(Constraints::tight(Size::new(400., 600.)), now)
                .expect("frame");
        }
    };
    assert!(!shows(&runtime, "Apple"));
    controller.open_view();
    wait(&mut runtime);
    // A bar of 56, a divider of 1 and half of a 56 px suggestion.
    let apple = middle(bounds(&runtime, "Apple"));
    assert!((apple - 85.).abs() < 1., "{apple}");

    click(&mut runtime, Offset::new(100., apple));
    wait(&mut runtime);
    assert!(!controller.is_open());
    assert_eq!(controller.text(), "Apple");
    assert!(!shows(&runtime, "Apple"));

    controller.open_view();
    wait(&mut runtime);
    // Below the view, which is two thirds of the window high.
    click(&mut runtime, Offset::new(100., 500.));
    assert!(!controller.is_open(), "a press outside closes it");
}
