use accesskit::NodeId;
use incular_accessibility::AccessKitProjection;
use incular_config::{Constraints, TextDirection};
use incular_core::Size;
use incular_runtime::Runtime;
use incular_semantics::SemanticAnnotationFlag;
use incular_widgets::{Column, Row, Semantics, SizedBox, Text, Widget, WidgetsApp, internal::Key};

#[test]
fn a_widgets_app_keeps_touching_text_cells_under_its_distinct_route_scope() {
    let names = (0..3)
        .flat_map(|row| (0..3).map(move |column| format!("{row} - {column}")))
        .collect::<Vec<_>>();
    let rows = names
        .chunks(3)
        .map(|row| {
            Widget::from(Row::new(
                row.iter()
                    .map(|name| {
                        Widget::from(Semantics::new(
                            SizedBox::square(50.).child(Text::new(name.clone())),
                        ))
                        .with_key(Key::from(name.as_str()))
                    })
                    .collect::<Vec<_>>(),
            ))
        })
        .collect::<Vec<_>>();

    let mut runtime = Runtime::new(WidgetsApp::new(Column::new(rows)).into()).unwrap();
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();

    let tree = runtime.tree();
    let semantics = tree.semantics();
    let ordered_ids = semantics
        .iter()
        .filter_map(|(id, node)| {
            node.label
                .as_deref()
                .is_some_and(|name| names.iter().any(|cell| cell == name))
                .then_some(id)
        })
        .collect::<Vec<_>>();
    assert_eq!(ordered_ids.len(), 9, "{}", tree.semantics_debug_dump());
    let parent = semantics
        .iter()
        .find_map(|(_, node)| {
            (node.children.len() == 9 && ordered_ids.iter().all(|id| node.children.contains(id)))
                .then_some(node)
        })
        .expect("all cells are children of one accessibility group");
    let navigation_scope = semantics.node(semantics.root().unwrap()).unwrap();
    assert_eq!(navigation_scope.children, [parent.id]);
    assert!(navigation_scope.state.explicit_child_nodes);
    assert!(parent.state.explicit_child_nodes);
    assert_eq!(
        parent
            .state
            .annotation_flags
            .get(SemanticAnnotationFlag::ScopesRoute),
        Some(true)
    );
    assert!(navigation_scope.label.is_none() && parent.label.is_none());
    let actual = parent
        .children
        .iter()
        .map(|&id| {
            let node = semantics.node(id).unwrap();
            assert!(node.children.is_empty());
            assert_eq!(node.state.text_direction, Some(TextDirection::Ltr));
            node.label.as_deref().unwrap()
        })
        .collect::<Vec<_>>();
    assert_eq!(actual, names.iter().map(String::as_str).collect::<Vec<_>>());

    // AccessKit supplies the synthetic host root that corresponds to
    // Flutter's view root; compare the published topology, not arena IDs.
    let mut projection = AccessKitProjection::new();
    let update = projection.sync(semantics, 1.).unwrap().into_accesskit();
    let native = |id| NodeId(projection.native_node_id(id).unwrap());
    let raw = |id| {
        &update
            .nodes
            .iter()
            .find(|(node_id, _)| *node_id == id)
            .unwrap()
            .1
    };
    let host_id = update.tree.as_ref().unwrap().root;
    assert_eq!(host_id, NodeId(0));
    assert_eq!(native(navigation_scope.id), NodeId(1));
    assert_eq!(native(parent.id), NodeId(2));
    let host = raw(host_id);
    let scope = raw(native(navigation_scope.id));
    let route = raw(native(parent.id));
    assert_eq!(host.children(), [native(navigation_scope.id)]);
    assert_eq!(scope.children(), [native(parent.id)]);
    assert_eq!(
        scope.text_direction(),
        Some(accesskit::TextDirection::LeftToRight)
    );
    assert_eq!(route.text_direction(), None);
    assert_eq!(
        route.children(),
        parent
            .children
            .iter()
            .copied()
            .map(native)
            .collect::<Vec<_>>()
    );
    for (index, (&id, label)) in route.children().iter().zip(&names).enumerate() {
        assert_eq!(id, NodeId(3 + index as u64));
        let cell = raw(id);
        assert_eq!(cell.role(), accesskit::Role::Label);
        assert_eq!(cell.value(), Some(label.as_str()));
        assert_eq!(
            cell.text_direction(),
            Some(accesskit::TextDirection::LeftToRight)
        );
        assert!(cell.children().is_empty());
    }

    let bounds = names
        .iter()
        .map(|name| {
            let id = tree.element_with_key(&Key::from(name.as_str())).unwrap();
            tree.element_bounds(id).unwrap()
        })
        .collect::<Vec<_>>();
    for (index, rect) in bounds.iter().enumerate() {
        assert_eq!(rect.size, Size::new(50., 50.));
        assert_eq!(
            semantics.node(parent.children[index]).unwrap().bounds,
            *rect
        );
        if index % 3 > 0 {
            assert_eq!(bounds[index - 1].origin.x + 50., rect.origin.x);
        }
        if index >= 3 {
            assert_eq!(bounds[index - 3].origin.y + 50., rect.origin.y);
        }
    }
}
