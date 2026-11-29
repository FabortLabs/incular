use incular_config::{Constraints, TextDirection};
use incular_core::Size;
use incular_runtime::Runtime;
use incular_semantics::SemanticAnnotationMetadata;
use incular_widgets::{Semantics, Text};

fn mounted_heading(level: Option<u8>) -> SemanticAnnotationMetadata {
    let suffix = level.map_or_else(|| "null".to_owned(), |value| value.to_string());
    let label = format!("Heading level {suffix}");
    let heading = Semantics::new(Text::new(&label).text_direction(TextDirection::Ltr));
    let heading = if let Some(value) = level {
        heading.heading_level(value)
    } else {
        heading
    };
    let mut runtime = Runtime::new(heading.into()).unwrap();
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    let graph = runtime.tree().semantics();
    let node = graph
        .iter()
        .map(|(_, node)| node)
        .find(|node| node.label.as_deref() == Some(label.as_str()))
        .unwrap();
    assert_eq!(node.state.heading_level, level);
    SemanticAnnotationMetadata {
        heading_level: node.state.heading_level,
        validation_result: node.state.effective_validation_result(),
    }
}

#[test]
fn direct_heading_absorption_favors_a_mounted_parent_then_a_child_level() {
    for (parent, child, expected) in [
        (None, None, None),
        (None, Some(1), Some(1)),
        (None, Some(2), Some(2)),
        (Some(1), None, Some(1)),
        (Some(2), None, Some(2)),
        (Some(3), Some(2), Some(3)),
        (Some(4), Some(1), Some(4)),
        (Some(2), Some(3), Some(2)),
        (Some(1), Some(5), Some(1)),
    ] {
        let mut annotation = mounted_heading(parent);
        annotation.absorb(SemanticAnnotationMetadata {
            heading_level: child,
            ..Default::default()
        });
        assert_eq!(
            annotation.heading_level, expected,
            "parent {parent:?}, child {child:?}"
        );
    }
}

#[test]
fn a_singular_fitted_subtree_leaves_a_transformless_empty_platform_root() {
    use incular_accessibility::AccessKitProjection;
    use incular_widgets::{Column, FittedBox, SingleChildScrollView, SizedBox, Widget};

    let empty = Column::new(Vec::<Widget>::new());
    let viewport = SingleChildScrollView::new(empty);
    let inner = FittedBox::new(SizedBox::new().width(266.).height(55.).child(viewport));
    let root = Column::new([SizedBox::new().height(0.).width(500.).child(inner)]);
    let mut runtime = Runtime::new(root.into()).unwrap();
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    let graph = runtime.tree().semantics();
    assert!(graph.roots().is_empty());
    assert_eq!(graph.iter().count(), 0);
    let mut bridge = AccessKitProjection::new();
    let native = bridge.sync(graph, 1.).unwrap().into_accesskit();
    let root_id = native.tree.unwrap().root;
    let (_, root) = native.nodes.iter().find(|(id, _)| *id == root_id).unwrap();
    assert!(root.transform().is_none());
    assert!(root.children().is_empty());
    assert_eq!(native.nodes.len(), 1);
}
