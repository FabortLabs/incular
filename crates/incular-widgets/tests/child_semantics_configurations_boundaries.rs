//! A mounted `ChildSemanticsConfigurationsDelegate` re-collects only the
//! semantics boundaries a targeted update can affect.

use incular_config::Constraints;
use incular_core::Size;
use incular_semantics::ChildSemanticsConfigurationsResultBuilder;
use incular_widgets::internal::WidgetTree;
use incular_widgets::{
    ChildSemanticsConfigurationsDelegate, Column, Directionality, Semantics, SizedBox, Text,
    TextDirection, Widget,
};

fn boundary(key: &str, child: Widget) -> Widget {
    let widget: Widget = Semantics::new(SizedBox::new().child(child))
        .container(true)
        .into();
    widget.with_key(key)
}

#[test]
fn mounted_child_semantics_delegate_reassembles_only_affected_boundaries() {
    let inner = boundary("inner", Text::new("inner").into());
    let wrapper = Semantics::new(SizedBox::new().child(inner)).label("label");
    let column: Widget = Column::new([wrapper]).into();
    let delegated = column
        .with_child_semantics_configurations_delegate(ChildSemanticsConfigurationsDelegate::new(
            |configs| {
                let mut result = ChildSemanticsConfigurationsResultBuilder::new();
                for config in configs {
                    result.mark_as_merge_up(config.clone());
                }
                result.build()
            },
        ))
        .with_key("delegate");
    let branch = boundary("grandparent", boundary("parent", delegated));
    let mut tree = WidgetTree::new();
    tree.mount(Directionality::new(TextDirection::Ltr, branch).into())
        .unwrap();
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    tree.try_update_semantics().unwrap();
    let assembled = |tree: &WidgetTree| tree.diagnostics().semantics_nodes_assembled;
    let full = assembled(&tree);

    let mut passes = Vec::new();
    for target in ["inner", "delegate", "parent"] {
        let element = tree.element_with_key(&target.into()).unwrap();
        let render = tree.render_id(element).unwrap();
        let before = assembled(&tree);
        assert!(tree.mark_needs_semantics_update(render));
        tree.try_update_semantics().unwrap();
        passes.push(assembled(&tree) - before);
    }
    // Three boundaries: inner, parent and grandparent. `inner` and `parent`
    // re-collect alone; the delegate merges up into `parent`, so dirtying it
    // re-collects every boundary on its path.
    assert_eq!(full, 3);
    assert_eq!(passes, [1, 3, 1]);
}
