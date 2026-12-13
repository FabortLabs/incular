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

#[test]
fn the_table_snapshot_exposes_the_nine_real_cells_and_their_paragraphs() {
    use incular_config::{RuntimeEnvironment, TextDirection};
    use incular_core::DiagnosticsNode;
    use incular_widgets::{
        Directionality, GlobalKey, MediaQuery, Table, TableColumnWidth, TableRow, Text,
    };

    let font = std::env::var_os("INCULAR_FLUTTER_TEST_FONT_PATH");
    let pinned_font = font.is_some();
    let labels = ["A", "B", "C", "D", "EEE", "F", "G", "H", "III"];
    let rows = std::array::from_fn::<_, 3, _>(|index| {
        TableRow::new(labels[index * 3..index * 3 + 3].iter().map(|label| {
            let text = Text::new(*label);
            if pinned_font {
                text.style(incular_text::TextStyle::new().font_family("FlutterTest"))
            } else {
                text
            }
        }))
    });
    let key = GlobalKey::new();
    let table = Widget::from(
        Table::from_rows(rows)
            .unwrap()
            .default_column_width(TableColumnWidth::Intrinsic),
    )
    .with_key(key);
    let scene = MediaQuery::new(
        RuntimeEnvironment::default(),
        Directionality::new(TextDirection::Ltr, table),
    );
    let mut tree = if let Some(font) = font {
        let mut engine = incular_text::TextEngine::with_system_fonts(false);
        assert!(engine.register_font_bytes_as("FlutterTest", std::fs::read(font).unwrap()));
        WidgetTree::with_text_engine(engine)
    } else {
        WidgetTree::new()
    };
    tree.mount(scene.into()).unwrap();
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    tree.update_compositor(incular_core::time::Instant::now())
        .unwrap();
    let _ = tree.paint();

    let element = tree.element_with_key(&key.into()).unwrap();
    let snapshot = tree.element_diagnostics(element).unwrap();
    let options = DiagnosticsSerializationOptions::default();
    let property = |node: &DiagnosticsNode, name| {
        node.properties()
            .iter()
            .map(|entry| entry.to_json(options, &()))
            .find(|entry| entry["name"] == name)
            .map(|entry| entry["description"].as_str().unwrap().to_owned())
    };
    assert_eq!(snapshot.to_json(options, &())["widgetRuntimeType"], "Table");
    assert!(
        property(&snapshot, "renderObject").is_some_and(|name| name.starts_with("RenderTable#"))
    );
    assert_eq!(property(&snapshot, "columns").as_deref(), Some("3"));
    assert_eq!(property(&snapshot, "rows").as_deref(), Some("3"));
    assert_eq!(snapshot.children().len(), labels.len());

    let mounted = tree.children(element).unwrap();
    assert_eq!(mounted.len(), labels.len());
    let mut ids = std::collections::HashSet::new();
    for (index, (&label, node)) in labels.iter().zip(snapshot.children()).enumerate() {
        assert_eq!(node.to_json(options, &())["widgetRuntimeType"], "Text");
        assert_eq!(property(node, "text").as_deref(), Some(label));
        assert_eq!(
            property(node, "softWrap").as_deref(),
            Some("wrapping at box width")
        );
        assert_eq!(property(node, "maxLines").as_deref(), Some("unlimited"));
        let renderer = property(node, "renderObject").unwrap();
        assert!(renderer.starts_with("RenderParagraph#"));
        assert!(
            ids.insert(renderer),
            "diagnostics must not alias two real cell renderers"
        );
        let cell = tree.element_bounds(mounted[index]).unwrap();
        if pinned_font {
            let column = index % 3;
            let row = index / 3;
            assert_eq!(
                cell,
                incular_core::Rect::from_origin_size(
                    incular_core::Offset::new([0., 248., 524.][column], row as f32 * 14.),
                    Size::new([248., 276., 276.][column], 14.),
                )
            );
        }
        assert!(cell.size.height > 0.);
        if index % 3 != 0 {
            let previous = tree.element_bounds(mounted[index - 1]).unwrap();
            assert!(cell.origin.x > previous.origin.x);
            assert_eq!(cell.origin.y, previous.origin.y);
        } else if index > 0 {
            let previous = tree.element_bounds(mounted[index - 3]).unwrap();
            assert_eq!(cell.origin.x, previous.origin.x);
            assert!(cell.origin.y > previous.origin.y);
        }
    }
    tree.verify_invariants().unwrap();
}
