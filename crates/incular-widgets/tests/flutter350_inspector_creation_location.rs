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
    roots.add([source.file.rsplit_once(['/', '\\']).unwrap().0]);
    assert!(roots.is_local(&source.file));
}

#[test]
fn an_equivalent_widget_can_refresh_its_source_without_relayout() {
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
    // Debug builds record a line without being asked: here `text`'s own.
    assert_eq!(untracked.source.is_some(), cfg!(debug_assertions));
    assert_eq!(untracked.render, initial.render);
    assert_eq!(untracked.state.layouts, initial.state.layouts);
}

#[test]
fn the_application_text_is_local_but_container_generated_padding_is_not() {
    use incular_config::EdgeInsets;
    use incular_core::{DiagnosticsSerializationOptions, Offset};
    use incular_widgets::{Container, Directionality};

    let (target, source) = at_application_call_site(text("target").with_key("target"));
    let mut roots = FlutterInspectorProjectRoots::default();
    roots.add([source.file.rsplit_once(['/', '\\']).unwrap().0]);
    assert!(roots.is_widget_local(&target));

    let mut tree = WidgetTree::new();
    tree.mount(
        Directionality::new(
            TextDirection::Ltr,
            // Keep generated Padding below the Container's nominal
            // diagnostic node, even when its outer sizing is lowered.
            Container::with_child(target)
                .width(300.)
                .padding(EdgeInsets::all(8.)),
        )
        .into(),
    )
    .unwrap();
    tree.layout(bounds()).unwrap();
    let target = tree.element_with_key(&"target".into()).unwrap();
    let padding = tree.parent(target).unwrap();
    let diagnostics = tree.element_diagnostics(padding).unwrap();
    assert_eq!(
        diagnostics.to_json(DiagnosticsSerializationOptions::default(), &())["widgetRuntimeType"],
        "Padding"
    );
    let container = tree.parent(padding).unwrap();
    assert_eq!(
        tree.element_diagnostics(container)
            .unwrap()
            .to_json(DiagnosticsSerializationOptions::default(), &())["widgetRuntimeType"],
        "Container"
    );
    assert_eq!(
        tree.element_bounds(target).unwrap().origin - tree.element_bounds(padding).unwrap().origin,
        Offset::new(8., 8.)
    );
    assert_eq!(
        tree.is_element_local_creation(target, &roots),
        cfg!(debug_assertions)
    );
    assert!(!tree.is_element_local_creation(padding, &roots));

    // Classification follows root changes without remounting either object.
    roots.reset();
    assert!(!tree.is_element_local_creation(target, &roots));
    roots.add([source.file.rsplit_once(['/', '\\']).unwrap().0]);
    assert_eq!(
        tree.is_element_local_creation(target, &roots),
        cfg!(debug_assertions)
    );
    tree.mount(text("replacement")).unwrap();
    assert!(!tree.is_element_local_creation(target, &roots));
}

#[test]
fn a_debug_build_tracks_application_widgets_by_itself() {
    let plain = text("target");
    let tracked = plain.clone().track_inspector_source();
    let mut roots = FlutterInspectorProjectRoots::default();
    roots.add([file!().rsplit_once(['/', '\\']).unwrap().0]);
    assert!(roots.is_widget_local(&tracked));
    assert_eq!(roots.is_widget_local(&plain), cfg!(debug_assertions));

    let mut tree = WidgetTree::new();
    let target = tree.mount(plain).unwrap();
    tree.layout(bounds()).unwrap();
    assert_eq!(
        tree.is_element_local_creation(target, &roots),
        cfg!(debug_assertions)
    );
    assert_eq!(
        inspect(&tree, target).source.is_some(),
        cfg!(debug_assertions)
    );
}
