use incular_config::{Constraints, TextDirection};
use incular_core::{InputEvent, Offset, PointerPhase, Size};
use incular_runtime::Runtime;
use incular_widgets::{
    Center, EditableText, FocusNode, Widget, WidgetsApp, WidgetsAppController,
    internal::TextEditingController,
};

fn draw(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(320., 240.)))
        .unwrap();
}

fn editor(
    name: &'static str,
    focus: &FocusNode,
    text: &TextEditingController,
    autofocus: bool,
) -> Widget {
    Widget::from(Center::new(
        EditableText::new(text.clone())
            .focus_node(focus.clone())
            .text_direction(TextDirection::Ltr)
            .size(Size::new(160., 32.))
            .autofocus(autofocus),
    ))
    .with_key(name)
}

fn verify_editor_focus(nested: bool) {
    let home = FocusNode::new();
    let next = FocusNode::new();
    let home_text = TextEditingController::new();
    let next_text = TextEditingController::new();
    let home_widget = editor("home editor", &home, &home_text, false);
    let home_widget = if nested {
        let inner = WidgetsAppController::new();
        inner.set_home_widget(home_widget);
        inner.into_widget()
    } else {
        home_widget
    };
    let app = WidgetsApp::new(home_widget)
        .route_widget("/next", editor("next editor", &next, &next_text, true));
    let controller = app.controller();
    let mut runtime = Runtime::new(app.into()).unwrap();
    draw(&mut runtime);
    let home_key = "home editor".into();
    let home_id = runtime.tree().element_with_key(&home_key).unwrap();
    assert!(
        !home.has_primary_focus(),
        "control: the first page does not autofocus"
    );
    for phase in [PointerPhase::Down, PointerPhase::Up] {
        let _ = runtime.handle_input(InputEvent::Pointer {
            phase,
            position: Offset::new(160., 120.),
        });
    }
    draw(&mut runtime);
    assert!(home.has_primary_focus(), "the user tapped the editor");
    let _ = runtime.handle_input(InputEvent::Text("home".into()));
    assert_eq!(home_text.text(), "home");

    controller.push_route("/next").unwrap();
    draw(&mut runtime);
    assert!(next.has_primary_focus());
    assert!(!home.has_focus());
    let _ = runtime.handle_input(InputEvent::Text("next".into()));
    assert_eq!(next_text.text(), "next");
    assert_eq!(home_text.text(), "home");

    assert!(controller.dispatch_back());
    draw(&mut runtime);
    assert_eq!(runtime.tree().element_with_key(&home_key), Some(home_id));
    assert!(
        home.has_primary_focus(),
        "Back restores the last focused editor without an extra tap"
    );
    assert!(!next.has_focus());
    let _ = runtime.handle_input(InputEvent::Text(" restored".into()));
    assert!(home_text.text().contains(" restored"));
    assert_eq!(next_text.text(), "next");
}

#[test]
fn back_restores_real_editor_focus_to_the_retained_named_page() {
    verify_editor_focus(false);
}

#[test]
fn back_restores_the_editor_inside_a_still_active_nested_route() {
    verify_editor_focus(true);
}
