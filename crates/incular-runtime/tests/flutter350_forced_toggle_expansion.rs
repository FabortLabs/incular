//! Compare forced tri-state merging at the published semantic boundary.
use accesskit::{NodeId, Toggled};
use incular_accessibility::AccessKitProjection;
use incular_config::{Constraints, StackFit, TextDirection};
use incular_core::Size;
use incular_widgets::{MergeSemantics, Semantics, SizedBox, Stack, Widget, internal::WidgetTree};

fn flags(value: Option<bool>) -> Semantics {
    let child = Semantics::new(SizedBox::expand());
    value.map_or_else(
        || child.clone(),
        |active| child.clone().expanded(active).toggled(active),
    )
}

fn scene(forced: bool, values: &[Option<bool>]) -> Widget {
    let labelled = |annotation: Semantics| {
        annotation
            .label("section")
            .text_direction(TextDirection::Ltr)
    };
    if !forced {
        return labelled(flags(values[0])).container(true).into();
    }
    let children = std::iter::once(Widget::from(labelled(flags(None))))
        .chain(values.iter().copied().map(|value| flags(value).into()));
    MergeSemantics::new(
        Stack::new(children)
            .fit(StackFit::Expand)
            .text_direction(TextDirection::Ltr),
    )
    .into()
}

fn exercise(forced: bool, sequence: &[(&[Option<bool>], Option<bool>)]) {
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(forced, sequence[0].0)).unwrap();
    let mut projection = AccessKitProjection::new();
    projection.activate();
    let mut ids = None;
    for &(values, expected) in sequence {
        tree.update(root, scene(forced, values)).unwrap();
        tree.layout(Constraints::tight(Size::new(800., 600.)))
            .unwrap();
        tree.try_update_semantics().unwrap();
        let &[semantic_id] = tree.semantics().roots() else {
            panic!("one merged semantic root");
        };
        let node = tree.semantics().node(semantic_id).unwrap();
        assert_eq!(node.label.as_deref(), Some("section"));
        assert!(node.children.is_empty() && node.actions.is_empty());
        assert_eq!(
            (node.state.expanded, node.state.toggled),
            (expected, expected)
        );
        let update = projection
            .sync(tree.semantics(), 1.)
            .expect("changed flag patch")
            .into_accesskit();
        let native_id = NodeId(projection.native_node_id(semantic_id).unwrap());
        assert_eq!(
            *ids.get_or_insert((semantic_id, native_id)),
            (semantic_id, native_id)
        );
        let published = &update
            .nodes
            .iter()
            .find(|(id, _)| *id == native_id)
            .unwrap()
            .1;
        assert_eq!(published.is_expanded(), expected);
        assert_eq!(
            published.toggled(),
            expected.map(|active| if active {
                Toggled::True
            } else {
                Toggled::False
            })
        );
        assert!(projection.sync(tree.semantics(), 1.).is_none());
    }
}

#[test]
fn direct_annotations_publish_off_on_and_absent() {
    exercise(
        false,
        &[
            (&[Some(false)], Some(false)),
            (&[Some(true)], Some(true)),
            (&[None], None),
        ],
    );
}

#[test]
fn forced_merge_publishes_off_on_and_absent_with_stable_identity() {
    exercise(
        true,
        &[
            (&[Some(false)], Some(false)),
            (&[Some(true)], Some(true)),
            (&[None], None),
        ],
    );
}

#[test]
fn forced_conflict_prefers_true_in_either_order() {
    for conflict in [[Some(true), Some(false)], [Some(false), Some(true)]] {
        exercise(
            true,
            &[(&[Some(false), None], Some(false)), (&conflict, Some(true))],
        );
    }
}
