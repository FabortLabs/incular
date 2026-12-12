//! Mounted counterparts for child semantic configuration routing and rejection.
use incular_config::{Constraints, TextDirection};
use incular_core::{Size, time::Instant};
use incular_semantics::{
    ChildSemanticsConfigurationsResultBuilder, DuplicateChildSemanticsConfiguration, SemanticsTag,
};
use incular_widgets::{
    ChildSemanticsConfigurationsDelegate, Column, Directionality, MergeSemantics, Semantics,
    SizedBox, Widget,
    internal::{TreeError, WidgetTree},
};

#[derive(Clone, Copy)]
enum Choice {
    Siblings,
    Omit,
    RepeatedUp,
    RepeatedAcross,
}

fn scene(choice: Choice, first_label: &str, merge: bool) -> Widget {
    let first = SemanticsTag::new("1");
    let second = SemanticsTag::new("2");
    let third = SemanticsTag::new("3");
    let selected = [first.clone(), third.clone()];
    let annotated = |key: &str, label: &str, tag: SemanticsTag| -> Widget {
        let widget: Widget = Semantics::new(SizedBox::new().width(100.).height(100.))
            .label(label)
            .tag_for_children(tag)
            .into();
        widget.with_key(key)
    };
    let rows: Widget = Column::new([
        annotated("first", first_label, first),
        annotated("second", "2", second),
        annotated("third", "3", third),
    ])
    .into();
    let rows = rows.with_child_semantics_configurations_delegate(
        ChildSemanticsConfigurationsDelegate::new(move |configurations| {
            assert_eq!(configurations.len(), 3);
            let mut builder = ChildSemanticsConfigurationsResultBuilder::new();
            if matches!(choice, Choice::RepeatedUp | Choice::RepeatedAcross) {
                let first = configurations[0].clone();
                builder.mark_as_merge_up(first.clone());
                match choice {
                    Choice::RepeatedUp => builder.mark_as_merge_up(first),
                    Choice::RepeatedAcross => builder.mark_as_sibling_merge_group([first]),
                    _ => unreachable!(),
                }
            } else {
                let mut siblings = Vec::new();
                for config in configurations {
                    if selected.iter().any(|tag| config.tags_children_with(tag)) {
                        if matches!(choice, Choice::Siblings) {
                            siblings.push(config.clone());
                        }
                    } else {
                        builder.mark_as_merge_up(config.clone());
                    }
                }
                if matches!(choice, Choice::Siblings) {
                    builder.mark_as_sibling_merge_group(siblings);
                }
            }
            builder.build()
        }),
    );
    let parent: Widget = Semantics::new(rows).label("parent").into();
    if merge {
        Directionality::new(TextDirection::Ltr, MergeSemantics::new(parent)).into()
    } else {
        Directionality::new(TextDirection::Ltr, parent).into()
    }
}

fn frame(tree: &mut WidgetTree) -> Result<(), TreeError> {
    tree.layout(Constraints::tight(Size::new(800., 600.)))?;
    let _ = tree.update_compositor(Instant::now())?;
    tree.try_update_semantics()
}

fn root_labels(tree: &WidgetTree) -> Vec<&str> {
    tree.semantics()
        .roots()
        .iter()
        .map(|id| {
            let node = tree.semantics().node(*id).unwrap();
            assert!(
                node.children.is_empty(),
                "expected flat sibling publications"
            );
            assert!(node.actions.is_empty());
            assert_eq!(node.state.text_direction, Some(TextDirection::Ltr));
            node.label.as_deref().expect("label")
        })
        .collect()
}

#[test]
fn chosen_merge_up_and_sibling_group_create_two_actual_roots() {
    let mut tree = WidgetTree::new();
    tree.mount(scene(Choice::Siblings, "1", false)).unwrap();
    frame(&mut tree).unwrap();
    assert_eq!(root_labels(&tree), ["parent\n2", "1\n3"]);
}

#[test]
fn unpublished_configurations_disappear_without_removing_the_visual_children() {
    let mut tree = WidgetTree::new();
    tree.mount(scene(Choice::Omit, "1", false)).unwrap();
    frame(&mut tree).unwrap();
    assert_eq!(root_labels(&tree), ["parent\n2"]);
    for key in ["first", "second", "third"] {
        let id = tree
            .element_with_key(&key.into())
            .expect("retained visual child");
        assert_eq!(tree.element_bounds(id).unwrap().size, Size::new(100., 100.));
    }
}

#[test]
fn duplicate_merge_up_fails_before_replacing_the_live_semantic_tree() {
    rejection(Choice::RepeatedUp);
}

#[test]
fn duplicate_across_two_destinations_fails_before_replacing_the_live_semantic_tree() {
    rejection(Choice::RepeatedAcross);
}

fn rejection(choice: Choice) {
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(Choice::Omit, "1", false)).unwrap();
    frame(&mut tree).unwrap();
    let roots = tree.semantics().roots().to_vec();
    tree.update(root, scene(choice, "updated", false)).unwrap();
    assert_eq!(
        frame(&mut tree),
        Err(TreeError::DuplicateChildSemanticsConfiguration(
            DuplicateChildSemanticsConfiguration
        ))
    );
    assert_eq!(tree.semantics().roots(), roots);
    assert_eq!(root_labels(&tree), ["parent\n2"]);
}

#[test]
fn merged_descendants_keep_the_group_in_the_delegate_order_on_update() {
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(Choice::Siblings, "1", true)).unwrap();
    frame(&mut tree).unwrap();
    assert_eq!(root_labels(&tree), ["parent\n2\n1\n3"]);
    let retained = tree.semantics().roots()[0];
    tree.update(root, scene(Choice::Siblings, "1 updated", true))
        .unwrap();
    frame(&mut tree).unwrap();
    assert_eq!(root_labels(&tree), ["parent\n2\n1 updated\n3"]);
    assert_eq!(tree.semantics().roots(), [retained]);
}

#[test]
fn unrelated_node_invalidations_do_not_rerun_a_mounted_delegate() {
    use std::{cell::Cell, rc::Rc};

    let calls = Rc::new(Cell::new(0));
    let delegate = ChildSemanticsConfigurationsDelegate::new({
        let calls = calls.clone();
        move |configs| {
            calls.set(calls.get() + 1);
            assert_eq!(configs.len(), 1);
            let mut result = ChildSemanticsConfigurationsResultBuilder::new();
            result.mark_as_merge_up(configs[0].clone());
            result.build()
        }
    });

    let independent: Widget = Semantics::new(SizedBox::new().width(100.).height(100.))
        .label("independent")
        .container(true)
        .into();
    let candidate: Widget = Semantics::new(SizedBox::new().width(100.).height(100.))
        .label("candidate")
        .into();
    let rows: Widget = Column::new([candidate, independent.with_key("inner")]).into();
    let holder = rows
        .with_child_semantics_configurations_delegate(delegate)
        .with_key("delegate");
    let outer: Widget = Semantics::new(holder).label("outer").container(true).into();
    let mut tree = WidgetTree::new();
    tree.mount(Directionality::new(TextDirection::Ltr, outer).into())
        .unwrap();
    frame(&mut tree).unwrap();
    assert_eq!(calls.get(), 1);
    let targets = |tree: &WidgetTree, key: &str| {
        tree.render_id(tree.element_with_key(&key.into()).unwrap())
            .unwrap()
    };
    let inner = targets(&tree, "inner");
    let delegate_render = targets(&tree, "delegate");
    let published = tree.semantics_debug_dump();

    assert!(tree.mark_needs_semantics_update(inner));
    tree.try_update_semantics().unwrap();
    assert_eq!(
        calls.get(),
        1,
        "an independent boundary is not a delegate input"
    );
    assert_eq!(tree.semantics_debug_dump(), published);

    assert!(tree.mark_needs_semantics_update(delegate_render));
    tree.try_update_semantics().unwrap();
    assert_eq!(calls.get(), 2, "the delegate itself was invalidated");
    assert_eq!(tree.semantics_debug_dump(), published);
}

#[test]
fn enclosing_merge_semantics_absorbs_delegate_selected_value_and_group_label() {
    let box_child = || SizedBox::new().width(100.).height(100.);
    let rows: Widget = Column::new([
        Semantics::new(box_child()).label("height"),
        Semantics::new(box_child()).value("123"),
        Semantics::new(box_child()).label("feet"),
    ])
    .into();
    let holder = rows.with_child_semantics_configurations_delegate(
        ChildSemanticsConfigurationsDelegate::new(|configs| {
            assert_eq!(configs.len(), 3, "a value-only child is a candidate");
            let mut result = ChildSemanticsConfigurationsResultBuilder::new();
            let mut siblings = Vec::new();
            for config in configs {
                if config.value() == "123" {
                    result.mark_as_merge_up(config.clone());
                } else {
                    siblings.push(config.clone());
                }
            }
            result.mark_as_sibling_merge_group(siblings);
            result.build()
        }),
    );
    let widget = Directionality::new(
        TextDirection::Ltr,
        MergeSemantics::new(Semantics::new(holder).label("Room Height")),
    );
    let mut tree = WidgetTree::new();
    tree.mount(widget.into()).unwrap();
    frame(&mut tree).unwrap();
    assert_eq!(root_labels(&tree), ["Room Height\nheight\nfeet"]);
    let root = tree.semantics().node(tree.semantics().roots()[0]).unwrap();
    assert_eq!(root.value.as_deref(), Some("123"));
}

#[test]
fn sibling_group_republishes_retained_rect_after_layout_resize() {
    use incular_widgets::{Center, ConstrainedBox};

    let delegate = ChildSemanticsConfigurationsDelegate::new(|configs| {
        assert_eq!(configs.len(), 1);
        let mut result = ChildSemanticsConfigurationsResultBuilder::new();
        result.mark_as_sibling_merge_group(configs.iter().cloned());
        result.build()
    });
    let scene = |width| {
        let sibling: Widget = Semantics::new(SizedBox::new().width(50.).height(50.))
            .label("sibling")
            .into();
        // Keep the native proxy as its own element; an unconstrained
        // SizedBox intentionally folds away and would annotate the child.
        let holder: Widget =
            ConstrainedBox::new(Constraints::unbounded(), sibling.with_key("sibling")).into();
        let holder = holder.with_child_semantics_configurations_delegate(delegate.clone());
        Directionality::new(
            TextDirection::Ltr,
            Center::new(SizedBox::new().width(width).height(100.).child(holder)),
        )
        .into()
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(200.)).unwrap();
    frame(&mut tree).unwrap();
    let sibling = |tree: &WidgetTree| {
        let element = tree.element_with_key(&"sibling".into()).unwrap();
        let id = tree.semantic_node_for_element(element).unwrap();
        let node = tree.semantics().node(id).unwrap();
        assert_eq!(node.label.as_deref(), Some("sibling"));
        (id, node.bounds)
    };
    let (id, original) = sibling(&tree);
    tree.update(root, scene(400.)).unwrap();
    frame(&mut tree).unwrap();
    let (new_id, resized) = sibling(&tree);
    assert_eq!(id, new_id, "retain the published node through layout");
    assert_ne!(original, resized, "refresh the published geometry");
    assert_eq!(original.size.width, 200.);
    assert_eq!(resized.size.width, 400.);
}
