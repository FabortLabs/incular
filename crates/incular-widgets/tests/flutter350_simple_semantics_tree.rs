use incular_config::{Constraints, TextDirection};
use incular_core::{Offset, Rect, Size};
use incular_semantics::SemanticAnnotationFlag;
use incular_text::{TextEngine, TextStyle};
use incular_widgets::{
    Center, Semantics, SizedBox, Text, Widget, WidgetsApp,
    internal::{Key, WidgetTree},
};

fn layout(tree: &mut WidgetTree) {
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    tree.update_semantics();
}

#[test]
fn centered_text_is_a_single_semantic_leaf_with_exact_view_geometry() {
    let Some(path) = std::env::var_os("INCULAR_FLUTTER_TEST_FONT_PATH") else {
        return;
    };
    let mut engine = TextEngine::with_system_fonts(false);
    assert!(engine.register_font_bytes_as("FlutterTest", std::fs::read(path).unwrap()));
    let mut tree = WidgetTree::with_text_engine(engine);
    let key = Key::from("Hello!");
    let label = Text::new("Hello!")
        .style(TextStyle::default().font_family("FlutterTest"))
        .text_direction(TextDirection::Ltr);
    tree.mount(Center::new(Widget::from(label).with_key(key.clone())).into())
        .unwrap();
    layout(&mut tree);
    let graph = tree.semantics();
    let [id] = graph.roots() else {
        panic!("expected one leaf");
    };
    let leaf = graph.node(*id).unwrap();
    let origin = Offset::new(358., 293.);
    let size = Size::new(84., 14.);
    assert_eq!(leaf.label.as_deref(), Some("Hello!"));
    assert_eq!(leaf.state.text_direction, Some(TextDirection::Ltr));
    assert!(leaf.children.is_empty());
    assert_eq!(leaf.bounds, Rect::from_origin_size(origin, size));
    let element = tree.element_with_key(&key).unwrap();
    let (transform, measured) = tree.element_geometry(element).unwrap();
    assert_eq!(measured, size);
    assert_eq!(transform.transform_point(Offset::ZERO), origin);
}

#[test]
fn widgets_app_exposes_the_centered_label_below_two_full_viewport_boundaries() {
    let key = Key::from("Hello!");
    let label =
        Widget::from(Semantics::new(SizedBox::square(10.)).label("Hello!")).with_key(key.clone());
    let mut tree = WidgetTree::new();
    tree.mount(WidgetsApp::new(Center::new(label)).into())
        .unwrap();
    layout(&mut tree);
    let graph = tree.semantics();
    let [root] = graph.roots() else {
        panic!("expected one app root");
    };
    let root = graph.node(*root).unwrap();
    let viewport = Rect::from_origin_size(Offset::ZERO, Size::new(800., 600.));
    assert_eq!(root.bounds, viewport);
    assert!(root.label.is_none());
    assert!(root.state.explicit_child_nodes);
    assert!(!root.state.focusable);
    assert!(root.actions.is_empty());
    let [route] = root.children.as_slice() else {
        panic!("expected a viewport route");
    };
    let route = graph.node(*route).unwrap();
    assert_eq!(route.bounds, viewport);
    assert!(route.label.is_none());
    assert!(route.state.explicit_child_nodes);
    assert_eq!(
        route
            .state
            .annotation_flags
            .get(SemanticAnnotationFlag::ScopesRoute),
        Some(true),
    );
    assert!(route.actions.is_empty());
    let [leaf] = route.children.as_slice() else {
        panic!("expected the visible label");
    };
    let leaf = graph.node(*leaf).unwrap();
    let origin = Offset::new(395., 295.);
    let size = Size::new(10., 10.);
    assert_eq!(leaf.label.as_deref(), Some("Hello!"));
    assert!(leaf.children.is_empty());
    assert_eq!(graph.iter().count(), 3);
    assert_eq!(leaf.state.text_direction, Some(TextDirection::Ltr));
    assert_eq!(leaf.bounds, Rect::from_origin_size(origin, size));
    let element = tree.element_with_key(&key).unwrap();
    let (transform, measured) = tree.element_geometry(element).unwrap();
    assert_eq!(measured, size);
    assert_eq!(transform.transform_point(Offset::ZERO), origin);
}
