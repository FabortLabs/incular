//! Mounted DevTools source locations, not descriptor-only names.
#![cfg(feature = "devtools")]

use std::panic::Location;

use incular_config::{Constraints, TextDirection};
use incular_core::Size;
use incular_devtools_protocol::{DevWindowId, NodeDetails, SourceLocation};
use incular_widgets::{
    Column, FlutterInspectorProjectRoots, Text, Widget,
    internal::{ElementId, WidgetTree},
};

fn inspect(tree: &WidgetTree, element: ElementId) -> NodeDetails {
    let id = tree.devtools_id_for_element(element).unwrap();
    tree.devtools_node_details(element, id, DevWindowId::new(1, 1))
        .unwrap()
}

fn text(value: &str) -> Widget {
    Text::new(value).text_direction(TextDirection::Ltr).into()
}

#[track_caller]
fn at_application_call_site(widget: Widget) -> (Widget, SourceLocation) {
    let expected = Location::caller();
    let source = SourceLocation {
        file: expected.file().into(),
        line: expected.line(),
        column: expected.column(),
    };
    (widget.track_inspector_source(), source)
}

fn bounds() -> Constraints {
    Constraints::tight(Size::new(800., 600.))
}

#[test]
fn selected_text_reports_exact_line_and_column_from_its_application_call_site() {
    let (a, source_a) = at_application_call_site(text("a").with_key("a"));
    let (b, source_b) = at_application_call_site(text("b").with_key("b"));
    let (c, source_c) = at_application_call_site(text("c").with_key("c"));
    let mut tree = WidgetTree::new();
    tree.mount(Column::new([a, b, c]).into()).unwrap();
    tree.layout(bounds()).unwrap();
    let details = |key: &str| inspect(&tree, tree.element_with_key(&key.into()).unwrap());
    for (key, expected) in [("a", &source_a), ("b", &source_b), ("c", &source_c)] {
        let node = details(key);
        assert_eq!(node.type_name, "Text");
        assert_eq!(node.source.as_ref(), Some(expected));
        assert_eq!(expected.file, file!());
        assert_ne!(expected.column, 0);
    }

    assert_eq!(source_a.line + 1, source_b.line);
    assert_eq!(source_b.line + 1, source_c.line);
    assert_eq!(source_a.column, source_b.column);
    assert_eq!(source_b.column, source_c.column);

    let source = details("b").source.unwrap();
    let mut roots = FlutterInspectorProjectRoots::default();
    roots.reset();
    assert!(!roots.is_local(&source.file));
    roots.add([source.file.rsplit_once('/').unwrap().0]);
    assert!(roots.is_local(&source.file));
}

#[test]
fn an_equivalent_widget_can_refresh_or_clear_its_source_without_relayout() {
    let (a, source_a) = at_application_call_site(text("same"));
    let (b, source_b) = at_application_call_site(text("same"));
    assert_ne!(source_a, source_b);
    assert_eq!(a, b, "a different diagnostic address is not new UI");
    let mut tree = WidgetTree::new();
    let root = tree.mount(a).unwrap();
    tree.layout(bounds()).unwrap();
    let initial = inspect(&tree, root);
    assert_eq!(initial.source, Some(source_a));

    tree.update(root, b).unwrap();
    tree.layout(bounds()).unwrap();
    let moved = inspect(&tree, root);
    assert_eq!(moved.source, Some(source_b));
    assert_eq!(moved.id, initial.id);
    assert_eq!(moved.render, initial.render);
    assert_eq!(moved.state.layouts, initial.state.layouts);

    tree.update(root, text("same")).unwrap();
    tree.layout(bounds()).unwrap();
    let untracked = inspect(&tree, root);
    assert_eq!(untracked.source, None);
    assert_eq!(untracked.render, initial.render);
    assert_eq!(untracked.state.layouts, initial.state.layouts);
}
