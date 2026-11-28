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
