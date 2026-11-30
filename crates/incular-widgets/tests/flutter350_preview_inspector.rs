use incular_config::{Constraints, TextDirection};
use incular_core::Size;
use incular_widgets::{
    Column, Directionality, Text, Widget,
    internal::WidgetTree,
    widget_previews::{PreviewBuilder, PreviewInspectorSelection, PreviewSourceLocation},
};

fn source(uri: &str, line: u32, column: u32) -> PreviewSourceLocation {
    PreviewSourceLocation {
        uri: uri.into(),
        line: Some(line),
        column: Some(column),
    }
}

#[test]
fn inspect_the_preview_root_at_its_annotation_and_children_at_their_own_source() {
    let annotation = source("file:///script/containing/preview.rs", 123, 456);
    let child_location = source("file:///script/containing/ordinary.rs", 8, 13);
    let mut builder = PreviewBuilder::new();
    builder.source_location = Some(annotation.clone());
    let preview = builder.build();
    let mut tree = WidgetTree::new();
    tree.mount(
        Directionality::new(
            TextDirection::Ltr,
            preview
                .compose(Column::new([
                    child_location
                        .clone()
                        .mark_widget(Text::new("ordinary child"))
                        .with_key("own-source"),
                    Widget::from(Text::new("unmarked child")).with_key("unmarked"),
                ]))
                .with_key("preview"),
        )
        .into(),
    )
    .unwrap();
    tree.layout(Constraints::loose(Size::new(800., 600.)))
        .unwrap();
    let entry = tree.element_with_key(&"preview".into()).unwrap();
    let marked = tree.element_with_key(&"own-source".into()).unwrap();
    let unmarked = tree.element_with_key(&"unmarked".into()).unwrap();

    #[cfg(feature = "devtools")]
    {
        use incular_devtools_protocol::{DevWidgetId, DevWindowId, SourceLocation};

        let details = |element| {
            tree.devtools_node_details(element, DevWidgetId::new(1, 0), DevWindowId::new(1, 0))
                .unwrap()
                .source
        };
        assert_eq!(
            details(entry),
            Some(SourceLocation {
                file: annotation.uri.clone(),
                line: 123,
                column: 456,
            }),
        );
        assert_eq!(details(marked).unwrap().file, child_location.uri);
        assert!(details(unmarked).is_none());
    }

    let mut events = Vec::new();
    let mut inspector = PreviewInspectorSelection::new(|location: &PreviewSourceLocation| {
        events.push(location.clone());
    });
    assert!(inspector.select(&tree, entry));
    assert!(!inspector.select(&tree, entry));
    assert!(inspector.select(&tree, marked));
    assert!(inspector.select(&tree, unmarked));
    assert!(!inspector.select(&tree, unmarked));
    inspector.clear();
    assert!(inspector.select(&tree, entry));
    assert_eq!(events, [annotation.clone(), child_location, annotation]);
}
