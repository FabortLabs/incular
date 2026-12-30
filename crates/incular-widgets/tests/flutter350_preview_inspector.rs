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
        // Without a mark, a debug build still knows the line that wrote it.
        assert_eq!(
            details(unmarked).map(|source| source.file),
            cfg!(debug_assertions).then(|| file!().to_owned())
        );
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

fn frame(tree: &mut WidgetTree) {
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    tree.update_semantics();
}

fn center(bounds: incular_core::Rect) -> incular_core::Offset {
    bounds.origin + incular_core::Offset::new(bounds.size.width / 2., bounds.size.height / 2.)
}

#[test]
fn inspection_mode_picks_three_preview_contents_but_never_the_gallery_chrome_or_error() {
    use incular_core::ValueNotifier;
    use incular_widgets::widget_previews::{
        Preview, PreviewDiagnostic, PreviewGallery, PreviewGalleryEntry,
    };

    let mode = ValueNotifier::new(false);
    let labels = ["first preview", "second preview", "third preview"];
    let items = labels.map(|label| {
        PreviewGalleryEntry::new(
            Preview::default(),
            Widget::from(Text::new(label)).with_key(label),
        )
    });
    let error = PreviewGalleryEntry::new(
        Preview::default(),
        Widget::from(PreviewDiagnostic::new("broken preview", [], 100.)).with_key("error"),
    );
    let body = PreviewGallery::new(items.into_iter().chain([error]), "https://example.test")
        .inspector_mode(mode.clone());
    let mut tree = WidgetTree::new();
    tree.mount(Directionality::new(TextDirection::Ltr, body).into())
        .unwrap();
    frame(&mut tree);
    let retained = labels.map(|label| tree.element_with_key(&label.into()).unwrap());
    let mut selection = PreviewInspectorSelection::new(|_: &PreviewSourceLocation| {});
    for id in retained {
        let point = center(tree.element_bounds(id).unwrap());
        assert!(tree.hit_test(point).is_some());
        assert!(selection.pick(&tree, point).is_none());
    }

    mode.set_value(true);
    frame(&mut tree);
    for (label, id) in labels.into_iter().zip(retained) {
        assert_eq!(tree.element_with_key(&label.into()), Some(id));
        let point = center(tree.element_bounds(id).unwrap());
        assert_eq!(selection.pick(&tree, point), Some(id), "{label}");
    }
    let group = tree.element_with_key(&"Default".into()).unwrap();
    let group_content = tree.children(group).unwrap()[0];
    let heading = tree.children(group_content).unwrap()[0];
    let heading_point = center(tree.element_bounds(heading).unwrap());
    assert!(tree.hit_test(heading_point).is_some());
    assert!(selection.pick(&tree, heading_point).is_none());
    let error_label = tree
        .semantics()
        .iter()
        .find(|(_, node)| {
            node.label.as_deref() == Some("Failed to initialize widget tree: broken preview")
        })
        .unwrap()
        .1;
    let error_point = center(error_label.bounds);
    assert!(tree.hit_test(error_point).is_some());
    assert!(selection.pick(&tree, error_point).is_none());

    mode.set_value(false);
    frame(&mut tree);
    for (label, id) in labels.into_iter().zip(retained) {
        assert_eq!(tree.element_with_key(&label.into()), Some(id));
        assert!(
            selection
                .pick(&tree, center(tree.element_bounds(id).unwrap()))
                .is_none()
        );
    }
}

#[test]
fn an_empty_gallery_never_gets_an_inspector_picker_scope() {
    use incular_core::ValueNotifier;
    use incular_widgets::widget_previews::PreviewGallery;

    let mode = ValueNotifier::new(false);
    let body = PreviewGallery::new([], "https://example.test").inspector_mode(mode.clone());
    let mut tree = WidgetTree::new();
    tree.mount(Directionality::new(TextDirection::Ltr, body).into())
        .unwrap();
    let mut selection = PreviewInspectorSelection::new(|_: &PreviewSourceLocation| {});
    for enabled in [false, true] {
        mode.set_value(enabled);
        frame(&mut tree);
        let help = tree
            .semantics()
            .iter()
            .find(|(_, node)| node.label.as_deref() == Some("No previews detected"))
            .unwrap()
            .1;
        assert!(tree.hit_test(center(help.bounds)).is_some());
        assert!(selection.pick(&tree, center(help.bounds)).is_none());
    }
}
