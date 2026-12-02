//! Mounted comparison for Flutter 3.50.0 inherited_dependencies_test.dart:10.
use std::{cell::RefCell, rc::Rc};

use incular_config::{Constraints, TextDirection};
use incular_core::{DiagnosticLevel, DiagnosticsNode, DiagnosticsSerializationOptions, Size};
use incular_widgets::{
    Builder, Directionality, GlobalKey, SizedBox, Stack, Widget,
    internal::{ElementId, WidgetTree},
};
use serde_json::{Map, Value};

fn frame(tree: &mut WidgetTree) {
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
}

fn wire(diagnostic: &DiagnosticsNode) -> Map<String, Value> {
    diagnostic.to_json(DiagnosticsSerializationOptions::default(), &())
}

fn property<'a>(node: &'a DiagnosticsNode, name: &str) -> Option<&'a DiagnosticsNode> {
    node.properties()
        .iter()
        .find(|item| wire(item)["name"] == name)
}

fn description(diagnostic: &DiagnosticsNode) -> String {
    wire(diagnostic)["description"].as_str().unwrap().to_owned()
}

fn snapshot(tree: &WidgetTree, id: ElementId) -> DiagnosticsNode {
    tree.element_diagnostics(id).unwrap()
}

#[test]
fn the_same_keyed_directionality_reports_updated_value_and_the_actual_builder_dependency() {
    let key = GlobalKey::new();
    let child = GlobalKey::new();
    let reads = Rc::new(RefCell::new(Vec::new()));
    let collector = reads.clone();
    let reader = Widget::from(Builder::new(move |context| {
        collector.borrow_mut().push(Directionality::of(context));
        SizedBox::shrink().into()
    }))
    .with_key(child);
    let widget =
        |direction| Widget::from(Directionality::new(direction, reader.clone())).with_key(key);

    let mut tree = WidgetTree::new();
    let root = tree.mount(widget(TextDirection::Ltr)).unwrap();
    frame(&mut tree);
    let original = tree.element_with_key(&child.into()).unwrap();

    for (i, (direction, display)) in [(TextDirection::Ltr, "ltr"), (TextDirection::Rtl, "rtl")]
        .into_iter()
        .enumerate()
    {
        if i != 0 {
            tree.update(root, widget(direction)).unwrap();
            frame(&mut tree);
        }
        let count = reads.borrow().len();
        let provider_diagnostics = snapshot(&tree, root);
        let consumer = &provider_diagnostics.children()[0];
        let provider = description(&provider_diagnostics);
        assert!(provider.starts_with("Directionality-[GlobalKey#"));
        assert_eq!(wire(consumer)["widgetRuntimeType"], "Builder");
        let value = property(&provider_diagnostics, "textDirection").unwrap();
        assert_eq!(wire(value)["description"], display);
        let dependencies = property(consumer, "dependencies").unwrap();
        assert_eq!(wire(dependencies)["values"], serde_json::json!([provider]));
        assert!(
            consumer
                .to_string_shallow(DiagnosticLevel::Info)
                .contains("dependencies")
        );
        assert_eq!(reads.borrow().last(), Some(&direction));
        assert_eq!(
            reads.borrow().len(),
            count,
            "inspection must not rerun build"
        );
        assert_eq!(tree.element_with_key(&child.into()), Some(original));
    }
    assert_eq!(
        reads.borrow().as_slice(),
        [TextDirection::Ltr, TextDirection::Rtl]
    );
}

#[test]
fn equal_parent_values_and_nontracking_reads_do_not_create_diagnostic_dependencies() {
    let outer = GlobalKey::new();
    let inner = GlobalKey::new();
    let tracked = GlobalKey::new();
    let lookup = GlobalKey::new();
    let reader = Widget::from(Builder::new(|context| {
        assert_eq!(Directionality::of(context), TextDirection::Ltr);
        SizedBox::shrink().into()
    }))
    .with_key(tracked);
    let bystander = Widget::from(Builder::new(|context| {
        assert_eq!(context.find::<TextDirection>(), Some(TextDirection::Ltr));
        SizedBox::shrink().into()
    }))
    .with_key(lookup);
    let inner_provider = Widget::from(Directionality::new(
        TextDirection::Ltr,
        Stack::new([reader, bystander]),
    ))
    .with_key(inner);

    let mut tree = WidgetTree::new();
    let root = tree
        .mount(
            Widget::from(Directionality::new(TextDirection::Ltr, inner_provider)).with_key(outer),
        )
        .unwrap();
    frame(&mut tree);
    let by_key = |key: GlobalKey| snapshot(&tree, tree.element_with_key(&key.into()).unwrap());
    let inner_description = description(&by_key(inner));
    let outer_description = description(&snapshot(&tree, root));
    assert_ne!(inner_description, outer_description);
    let consume = by_key(tracked);
    let dependency = property(&consume, "dependencies").unwrap();
    assert_eq!(
        wire(dependency)["values"],
        serde_json::json!([inner_description])
    );
    assert!(property(&by_key(lookup), "dependencies").is_none());
}
