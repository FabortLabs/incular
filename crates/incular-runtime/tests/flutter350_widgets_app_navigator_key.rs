//! Mounted port of Flutter 3.50.0 app_navigator_key_test.dart:16.
use incular_config::Constraints;
use incular_core::{Color, Size};
use incular_runtime::Runtime;
use incular_widgets::{
    GlobalKey, Placeholder, SizedBox, Text, Widget, WidgetsApp, WidgetsAppController,
};

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
}

fn app(key: Option<GlobalKey>) -> WidgetsApp {
    let app = WidgetsApp::empty();
    app.controller().clear_home();
    app.color(Color::rgba(17, 34, 51, 255))
        .on_generate_route(|route| match route.location() {
            "/" => Some(Widget::from(Placeholder::new()).with_key("generated home")),
            "/details" => Some(Text::new("Details").into()),
            _ => None,
        })
        .navigator_key(key)
}

fn has_text(runtime: &Runtime, text: &str) -> bool {
    runtime
        .tree()
        .semantics()
        .iter()
        .any(|(_, node)| node.label.as_deref() == Some(text))
}

#[test]
fn navigator_key_resolves_its_mounted_controller_then_clears_and_returns() {
    let key = GlobalKey::new();
    let descriptor = app(Some(key));
    let mut runtime = Runtime::new(descriptor.clone().into()).unwrap();
    frame(&mut runtime);
    let root = runtime.tree().root().unwrap();
    let first_id = runtime.tree().element_with_key(&key.into()).unwrap();
    let controller = WidgetsAppController::for_navigator_key(runtime.tree(), key).unwrap();
    assert_eq!(controller.current_route().location(), "/");
    assert!(
        runtime
            .tree()
            .element_with_key(&"generated home".into())
            .is_some()
    );

    controller.push_route("/details").unwrap();
    frame(&mut runtime);
    assert!(has_text(&runtime, "Details"));
    runtime.schedule_update(root, descriptor.into()).unwrap();
    frame(&mut runtime);
    assert_eq!(runtime.tree().element_with_key(&key.into()), Some(first_id));
    let still_mounted = WidgetsAppController::for_navigator_key(runtime.tree(), key).unwrap();
    assert_eq!(still_mounted.current_route().location(), "/details");
    assert!(has_text(&runtime, "Details"));

    runtime.schedule_update(root, app(None).into()).unwrap();
    frame(&mut runtime);
    assert!(WidgetsAppController::for_navigator_key(runtime.tree(), key).is_none());
    assert!(!has_text(&runtime, "Details"));

    runtime
        .schedule_update(root, app(Some(key)).into())
        .unwrap();
    frame(&mut runtime);
    let restored = WidgetsAppController::for_navigator_key(runtime.tree(), key).unwrap();
    assert_ne!(runtime.tree().element_with_key(&key.into()), Some(first_id));
    assert_eq!(restored.current_route().location(), "/");
    assert!(!restored.can_pop());
    assert!(
        runtime
            .tree()
            .element_with_key(&"generated home".into())
            .is_some()
    );
}

#[test]
fn merely_constructing_a_keyed_app_or_keying_another_widget_cannot_resolve_a_navigator() {
    let key = GlobalKey::new();
    let descriptor = app(Some(key));
    let other_widget = Widget::from(SizedBox::square(20.)).with_key(key);
    let mut runtime = Runtime::new(other_widget).unwrap();
    frame(&mut runtime);
    assert!(runtime.tree().element_with_key(&key.into()).is_some());
    assert!(WidgetsAppController::for_navigator_key(runtime.tree(), key).is_none());

    let mut without_child =
        Runtime::new(descriptor.builder(|_| SizedBox::shrink().into()).into()).unwrap();
    frame(&mut without_child);
    assert!(WidgetsAppController::for_navigator_key(without_child.tree(), key).is_none());

    let mut router =
        Runtime::new(app(Some(key)).router_widget(SizedBox::square(20.)).into()).unwrap();
    frame(&mut router);
    assert!(WidgetsAppController::for_navigator_key(router.tree(), key).is_none());
}
