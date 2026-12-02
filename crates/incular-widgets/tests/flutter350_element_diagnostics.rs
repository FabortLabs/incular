use incular_config::Constraints;
use incular_core::{DiagnosticsSerializationOptions, Size};
use incular_widgets::{
    Builder, Column, Placeholder, SizedBox, StatefulBuilder, Widget, internal::WidgetTree,
};

#[test]
fn placeholder_element_reports_its_widget_type_not_its_layout_delegate() {
    let mut tree = WidgetTree::new();
    let root = tree.mount(Placeholder::new().into()).unwrap();

    let diagnostics = tree.element_diagnostics(root).unwrap();
    let json = diagnostics.to_json(DiagnosticsSerializationOptions::default(), &());
    assert_eq!(json["widgetRuntimeType"], "Placeholder");
    assert_eq!(json["stateful"], false);
    assert_eq!(json["type"], "_ElementDiagnosticableTreeNode");
    assert!(!json.contains_key("children"));
}

#[test]
fn retained_local_state_is_reported_before_the_first_layout() {
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(StatefulBuilder::new(|_, _| SizedBox::square(10.).into()).into())
        .unwrap();

    let diagnostics = tree.element_diagnostics(root).unwrap();
    let json = diagnostics.to_json(DiagnosticsSerializationOptions::default(), &());
    assert_eq!(json["widgetRuntimeType"], "StatefulBuilder");
    assert_eq!(json["stateful"], true);
}

#[test]
fn reports_retained_children_in_order_and_rejects_stale_ids() {
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(
            Column::new([
                Widget::from(Builder::new(|_| Placeholder::new().into())),
                Widget::from(StatefulBuilder::new(|_, _| SizedBox::square(10.).into())),
                Widget::from(Placeholder::new()),
            ])
            .into(),
        )
        .unwrap();
    tree.layout(Constraints::tight(Size::new(100., 100.)))
        .unwrap();

    let diagnostics = tree.element_diagnostics(root).unwrap();
    let json = diagnostics.to_json(
        DiagnosticsSerializationOptions {
            subtree_depth: 1,
            include_properties: false,
        },
        &(),
    );
    assert_eq!(json["widgetRuntimeType"], "Column");
    let children = json["children"].as_array().unwrap();
    assert_eq!(children.len(), 3);
    assert_eq!(children[0]["stateful"], false);
    assert_eq!(children[1]["stateful"], true);
    assert_eq!(children[2]["widgetRuntimeType"], "Placeholder");
    let new_root = tree.mount(SizedBox::square(2.).into()).unwrap();
    assert_ne!(root, new_root);
    assert!(tree.element_diagnostics(root).is_none());
}

#[test]
fn keyed_column_diagnostics_report_actual_layout_properties_and_child_order() {
    use incular_core::{Color, DiagnosticLevel, DiagnosticsNode};
    use incular_widgets::{ColoredBox, Container, GlobalKey};

    let [root_key, first, second] = std::array::from_fn(|_| GlobalKey::new());
    let green = Color::rgba(0, 255, 0, 255);
    let scene = |first, second| {
        Widget::from(Column::new([
            Widget::from(Container::new()),
            Widget::from(Container::new()).with_key(first),
            ColoredBox::new(green, Container::new()).into(),
            Widget::from(Container::new()).with_key(second),
            Container::new().into(),
        ]))
        .with_key(root_key)
    };
    let property = |node: &DiagnosticsNode, name| {
        node.properties()
            .iter()
            .map(|entry| entry.to_json(DiagnosticsSerializationOptions::default(), &()))
            .find(|entry| entry["name"] == name)
            .map(|entry| entry["description"].as_str().unwrap().to_owned())
    };
    let description = |node: &DiagnosticsNode| {
        node.to_json(DiagnosticsSerializationOptions::default(), &())["description"]
            .as_str()
            .unwrap()
            .to_owned()
    };

    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(first, second)).unwrap();
    let bounds = Constraints::tight(Size::new(800., 600.));
    tree.layout(bounds).unwrap();
    let retained = [first, second].map(|key| tree.element_with_key(&key.into()).unwrap());
    assert_eq!(tree.element_layout_size(root), Some(Size::new(800., 600.)));
    let base = tree.element_diagnostics(root).unwrap();
    assert_eq!(
        description(&base),
        format!("Column-[GlobalKey#{:05x}]", root_key.id())
    );
    assert_eq!(property(&base, "direction").as_deref(), Some("vertical"));
    assert_eq!(
        property(&base, "mainAxisAlignment").as_deref(),
        Some("start")
    );
    assert_eq!(
        property(&base, "crossAxisAlignment").as_deref(),
        Some("center")
    );
    let render = property(&base, "renderObject").unwrap();
    assert!(render.starts_with("RenderFlex#"));
    assert_eq!(base.children().len(), 5);
    let names: Vec<_> = base.children().iter().map(description).collect();
    assert_eq!(
        names,
        [
            "Container".into(),
            format!("Container-[GlobalKey#{:05x}]", first.id()),
            "ColoredBox".into(),
            format!("Container-[GlobalKey#{:05x}]", second.id()),
            "Container".into(),
        ]
    );
    let painted_box = &base.children()[2];
    assert_eq!(
        property(painted_box, "color").as_deref(),
        Some("Color(0xff00ff00)")
    );
    assert_eq!(description(&painted_box.children()[0]), "Container");
    let text = base.to_string_deep_with_widths(DiagnosticLevel::Info, 200, 200);
    assert!(text.contains(&format!("renderObject: {render}")));

    tree.update(root, scene(second, first)).unwrap();
    tree.layout(bounds).unwrap();
    assert_eq!(
        [first, second].map(|key| tree.element_with_key(&key.into()).unwrap()),
        retained
    );
    let reordered = tree.element_diagnostics(root).unwrap();
    assert_eq!(property(&reordered, "renderObject"), Some(render));
    assert_eq!(description(&reordered.children()[1]), names[3]);
    assert_eq!(description(&reordered.children()[3]), names[1]);
}
