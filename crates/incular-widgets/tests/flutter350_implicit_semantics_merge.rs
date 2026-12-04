use incular_config::{Constraints, TextDirection};
use incular_core::Size;
use incular_widgets::{
    Column, Directionality, Semantics, SizedBox, Text, Widget, internal::WidgetTree,
};

fn viewport() -> Constraints {
    Constraints::tight(Size::new(800., 600.))
}

#[test]
fn implicit_semantics_switches_between_merged_and_explicit_children() {
    const NAME: &str = "Michael Goderbauer";
    const EMAIL: &str = "goderbauer@google.com";
    const BASIC: &str = "Michael Goderbauer\ngoderbauer@google.com";
    const WITH_PREFIX: &str = "Signed in as\nMichael Goderbauer\ngoderbauer@google.com";
    let build = |explicit, prefix| -> Widget {
        let column: Widget = Column::new([Text::new(NAME), Text::new(EMAIL)]).into();
        let children = if prefix {
            Semantics::new(column).label("Signed in as").into()
        } else {
            column
        };
        Directionality::new(
            TextDirection::Ltr,
            Semantics::new(children)
                .container(true)
                .explicit_child_nodes(explicit),
        )
        .into()
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(build(false, false)).unwrap();
    let mut retained = None;
    for (explicit, prefix, expected_parent, expected_children) in [
        (false, false, Some(BASIC), &[][..]),
        (true, false, None, &[NAME, EMAIL][..]),
        (true, true, None, &[WITH_PREFIX][..]),
        (false, true, Some(WITH_PREFIX), &[][..]),
    ] {
        tree.update(root, build(explicit, prefix)).unwrap();
        tree.layout(viewport()).unwrap();
        tree.update_semantics();
        let graph = tree.semantics();
        let [parent] = graph.roots() else {
            panic!("expected one semantics boundary");
        };
        assert_eq!(*parent, *retained.get_or_insert(*parent));
        let node = graph.node(*parent).unwrap();
        assert_eq!(node.label.as_deref(), expected_parent);
        if expected_parent.is_some() {
            assert_eq!(node.state.text_direction, Some(TextDirection::Ltr));
        }
        let children: Vec<_> = node
            .children
            .iter()
            .map(|&child| {
                let child = graph.node(child).unwrap();
                assert_eq!(child.state.text_direction, Some(TextDirection::Ltr));
                child.label.as_deref().unwrap()
            })
            .collect();
        assert_eq!(children, expected_children);
        assert_eq!(graph.iter().count(), expected_children.len() + 1);
    }
}

#[test]
fn selected_nodes_conflict_even_when_all_values_are_true() {
    let labels = ["node 1", "node 2", "node 3"];
    let children = labels.map(|label| {
        Semantics::new(SizedBox::square(10.))
            .label(label)
            .selected(true)
    });
    let root = Directionality::new(
        TextDirection::Ltr,
        Semantics::new(Column::new(children)).container(true),
    );
    let mut tree = WidgetTree::new();
    tree.mount(root.into()).unwrap();
    tree.layout(viewport()).unwrap();
    tree.update_semantics();
    let graph = tree.semantics();
    let [parent] = graph.roots() else {
        panic!("expected one semantics boundary");
    };
    let node = graph.node(*parent).unwrap();
    assert!(node.label.is_none());
    assert_eq!(node.children.len(), 3);
    for (&id, label) in node.children.iter().zip(labels) {
        let child = graph.node(id).unwrap();
        assert_eq!(child.label.as_deref(), Some(label));
        assert_eq!(child.state.text_direction, Some(TextDirection::Ltr));
        assert!(child.state.has_selected_state && child.state.selected);
    }
}

fn expansion_and_toggle_scene(
    second_expanded: Option<bool>,
    second_toggled: Option<bool>,
) -> Widget {
    let first = Semantics::new(SizedBox::from_size(Size::new(120., 20.)))
        .label("closed")
        .expanded(false);
    let mut second = Semantics::new(SizedBox::from_size(Size::new(120., 20.))).label("on");
    if let Some(expanded) = second_expanded {
        second = second.expanded(expanded);
    }
    if let Some(toggled) = second_toggled {
        second = second.toggled(toggled);
    }
    Directionality::new(
        TextDirection::Ltr,
        Semantics::new(Column::new([first, second])).container(true),
    )
    .into()
}

#[test]
fn compatible_expanded_and_toggled_fragments_keep_flags_across_relayout() {
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(expansion_and_toggle_scene(None, Some(true)))
        .unwrap();
    let mut retained = None;
    for width in [800., 640.] {
        tree.layout(Constraints::tight(Size::new(width, 600.)))
            .unwrap();
        tree.update_semantics();
        let graph = tree.semantics();
        let [parent] = graph.roots() else {
            panic!("expected one semantics boundary");
        };
        assert_eq!(*parent, *retained.get_or_insert(*parent));
        let node = graph.node(*parent).unwrap();
        assert_eq!(node.label.as_deref(), Some("closed\non"));
        assert_eq!(node.state.expanded, Some(false));
        assert_eq!(node.state.toggled, Some(true));
        assert!(node.children.is_empty());
        assert_eq!(node.bounds.size.width, width);
    }

    tree.update(root, expansion_and_toggle_scene(Some(true), None))
        .unwrap();
    tree.layout(viewport()).unwrap();
    tree.update_semantics();
    let graph = tree.semantics();
    let parent = graph.node(retained.unwrap()).unwrap();
    assert_eq!(parent.state.expanded, None);
    assert_eq!(parent.state.toggled, None);
    let expansion: Vec<_> = parent
        .children
        .iter()
        .map(|id| {
            let child = graph.node(*id).unwrap();
            (child.label.as_deref(), child.state.expanded)
        })
        .collect();
    assert_eq!(
        expansion,
        [(Some("closed"), Some(false)), (Some("on"), Some(true))]
    );

    tree.update(root, expansion_and_toggle_scene(None, Some(false)))
        .unwrap();
    tree.layout(viewport()).unwrap();
    tree.update_semantics();
    let graph = tree.semantics();
    let parent = graph.node(retained.unwrap()).unwrap();
    assert!(parent.children.is_empty());
    assert_eq!(parent.label.as_deref(), Some("closed\non"));
    assert_eq!(parent.state.expanded, Some(false));
    assert_eq!(parent.state.toggled, Some(false));
}

#[test]
fn two_declared_toggle_states_remain_separate_children() {
    let children = [("off", false), ("on", true)].map(|(label, toggled)| {
        Semantics::new(SizedBox::from_size(Size::new(120., 20.)))
            .label(label)
            .toggled(toggled)
    });
    let root = Directionality::new(
        TextDirection::Ltr,
        Semantics::new(Column::new(children)).container(true),
    );
    let mut tree = WidgetTree::new();
    tree.mount(root.into()).unwrap();
    tree.layout(viewport()).unwrap();
    tree.update_semantics();
    let graph = tree.semantics();
    let [root] = graph.roots() else {
        panic!("expected one parent with two independent children");
    };
    let root = graph.node(*root).unwrap();
    assert_eq!(root.state.toggled, None);
    let toggles: Vec<_> = root
        .children
        .iter()
        .map(|id| {
            let child = graph.node(*id).unwrap();
            (child.label.as_deref(), child.state.toggled)
        })
        .collect();
    assert_eq!(
        toggles,
        [(Some("off"), Some(false)), (Some("on"), Some(true))]
    );
}

#[test]
fn enablement_merges_without_turning_unspecified_into_enabled() {
    let scene = |first_enabled: bool, second_enabled: Option<bool>| -> Widget {
        let first = Semantics::new(SizedBox::from_size(Size::new(120., 20.)))
            .label("First")
            .enabled(first_enabled);
        let mut second = Semantics::new(SizedBox::from_size(Size::new(120., 20.)))
            .label("Second")
            .toggled(false);
        if let Some(enabled) = second_enabled {
            second = second.enabled(enabled);
        }
        Directionality::new(
            TextDirection::Ltr,
            Semantics::new(Column::new([first, second])).container(true),
        )
        .into()
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(false, None)).unwrap();
    let mut retained = None;
    for (first, second, merged) in [
        (false, None, true),
        (false, Some(true), false),
        (true, None, true),
    ] {
        tree.update(root, scene(first, second)).unwrap();
        tree.layout(viewport()).unwrap();
        tree.update_semantics();
        let graph = tree.semantics();
        let [id] = graph.roots() else {
            panic!("expected one semantics boundary");
        };
        assert_eq!(*id, *retained.get_or_insert(*id));
        let node = graph.node(*id).unwrap();
        if merged {
            assert_eq!(node.label.as_deref(), Some("First\nSecond"));
            assert_eq!(node.state.enabled_state(), Some(first));
            assert_eq!(node.state.enabled, first);
            assert_eq!(node.state.toggled, Some(false));
            assert!(node.children.is_empty());
        } else {
            assert_eq!(node.state.enabled_state(), None);
            let values: Vec<_> = node
                .children
                .iter()
                .map(|id| {
                    let child = graph.node(*id).unwrap();
                    (child.label.as_deref(), child.state.enabled_state())
                })
                .collect();
            assert_eq!(
                values,
                [(Some("First"), Some(false)), (Some("Second"), Some(true))]
            );
        }
    }
}
