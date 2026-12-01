//! Validated semantic routing, independent of the physical child list.

use super::*;
use incular_semantics::SemanticsConfiguration;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Disposition {
    Omitted,
    MergeUp,
    Sibling,
}

#[derive(Default)]
struct DelegateRoutes {
    merge_up: Vec<ElementId>,
    siblings: Vec<ElementId>,
    independent: Vec<ElementId>,
}

#[derive(Default)]
pub(in crate::tree) struct ChildConfigurationRoutes {
    dispositions: FastHashMap<ElementId, Disposition>,
    delegates: FastHashMap<ElementId, DelegateRoutes>,
    group_members: FastHashMap<ElementId, Vec<ElementId>>,
}

impl ChildConfigurationRoutes {
    pub(super) fn omitted(&self, element: ElementId) -> bool {
        self.dispositions.get(&element) == Some(&Disposition::Omitted)
    }

    pub(super) fn merges_up(&self, element: ElementId) -> bool {
        self.dispositions.get(&element) == Some(&Disposition::MergeUp)
    }

    pub(super) fn sibling(&self, element: ElementId) -> bool {
        self.group_members.contains_key(&element)
    }

    pub(super) fn group(&self, element: ElementId) -> Option<&[ElementId]> {
        self.group_members.get(&element).map(Vec::as_slice)
    }

    pub(super) fn delegate(
        &self,
        element: ElementId,
    ) -> Option<(&[ElementId], &[ElementId], &[ElementId])> {
        self.delegates.get(&element).map(|routes| {
            (
                routes.merge_up.as_slice(),
                routes.siblings.as_slice(),
                routes.independent.as_slice(),
            )
        })
    }

    /// The group's first selected configuration is its retained owner.
    /// Promote that node to a sibling of the nearest annotated ancestor.
    pub(super) fn promote_siblings(
        &self,
        builds: &[Collected],
        edges: &mut [(u32, u32, ElementId)],
    ) {
        if self.group_members.is_empty() {
            return;
        }
        let parents: FastHashMap<_, _> = edges
            .iter()
            .map(|&(parent, _, child)| (child, parent))
            .collect();
        for (parent, _, child) in edges {
            if self.sibling(*child)
                && let Some(owner) = builds.get(*parent as usize)
                && let Some(&above) = parents.get(&owner.element())
            {
                *parent = above;
            }
        }
    }
}

impl WidgetTree {
    /// A native Node-only update below a delegate is not a new child
    /// fragment arrangement. The holder itself, structural changes below
    /// it, or reconfiguration above it can invalidate that decision.
    pub(super) fn child_configuration_routes_need_refresh(&self) -> bool {
        if self.tracked.child_semantics_delegates.len()
            != self.child_configuration_routes.delegates.len()
        {
            return true;
        }
        self.tracked
            .child_semantics_delegates
            .iter()
            .copied()
            .any(|holder| {
                let entry = self.element_live(holder, "mounted child semantics delegate");
                if !self
                    .child_configuration_routes
                    .delegates
                    .contains_key(&holder)
                    || self
                        .render_live(entry.render, "delegate render")
                        .semantics_dirty
                        .any_content()
                {
                    return true;
                }
                let mut parent = entry.parent;
                while let Some(id) = parent {
                    let entry = self.element_live(id, "delegate's retained ancestor");
                    if self
                        .render_live(entry.render, "delegate ancestor render")
                        .semantics_dirty
                        .subtree_content()
                    {
                        return true;
                    }
                    parent = entry.parent;
                }
                false
            })
    }

    /// Recollect the host graph when it is about to replace a child list
    /// containing a promoted sibling. Independent node invalidations do
    /// not reach this path and keep using ordinary retained collection.
    pub(super) fn child_configuration_scope_needs_assembly(&self) -> bool {
        if self.child_configuration_routes.group_members.is_empty() {
            return false;
        }
        self.tracked
            .child_semantics_delegates
            .iter()
            .copied()
            .any(|holder| {
                let mut next = Some(holder);
                while let Some(id) = next {
                    let entry = self.element_live(id, "delegate assembly ancestor");
                    let dirty = self
                        .render_live(entry.render, "delegate assembly render")
                        .semantics_dirty;
                    if dirty.any_content() || dirty.own_bounds() || dirty.has_descendant_bounds() {
                        return true;
                    }
                    next = entry.parent;
                }
                false
            })
    }

    pub(super) fn prepare_child_configuration_routes(
        &self,
    ) -> Result<ChildConfigurationRoutes, TreeError> {
        let mut output = ChildConfigurationRoutes::default();
        for &id in &self.tracked.child_semantics_delegates {
            let entry = self.element_live(id, "mounted child semantics delegate");
            if self.semantics_hidden(entry) {
                output.delegates.insert(id, DelegateRoutes::default());
                continue;
            }
            let Some(delegate) = entry
                .widget
                .semantic_properties()
                .child_configurations_delegate
                .as_ref()
            else {
                continue;
            };
            let mut elements = Vec::new();
            let mut configs = Vec::new();
            let mut independent = Vec::new();
            let mut stack = self
                .visible_semantic_children(id, entry)
                .iter()
                .rev()
                .copied()
                .collect::<Vec<_>>();
            while let Some(child) = stack.pop() {
                let entry = self.element_live(child, "mounted child semantics fragment");
                if !self.can_contribute_merged_semantics(entry) {
                    continue;
                }
                let properties = entry.widget.semantic_properties();
                if properties.child_configurations_delegate.is_some() {
                    continue; // A nested delegate owns its own inputs.
                }
                if is_simple_semantic_text_fragment(entry, true) {
                    let mut configuration = SemanticsConfiguration::new();
                    if let Some(label) = element_own_label(entry) {
                        configuration.set_label(label);
                    }
                    if let Some(value) = properties
                        .explicit
                        .as_deref()
                        .and_then(routed_semantic_value)
                    {
                        configuration.set_attributed_value(value);
                    }
                    if let Some(hint) = properties
                        .explicit
                        .as_ref()
                        .and_then(|node| node.description.as_deref())
                    {
                        configuration.set_hint(hint);
                    }
                    if let Some(tag) = properties.tag_for_children.clone() {
                        configuration.add_tag_for_children(tag);
                    }
                    elements.push(child);
                    configs.push(Rc::new(configuration));
                    continue;
                }
                if properties
                    .explicit
                    .as_ref()
                    .is_some_and(|node| node.state.container || node.state.explicit_child_nodes)
                    || matches!(
                        entry.widget.kind(),
                        WidgetKind::Button(_)
                            | WidgetKind::TextField(_)
                            | WidgetKind::Text { .. }
                            | WidgetKind::Image { .. }
                            | WidgetKind::Scroll { .. }
                            | WidgetKind::SliverViewport { .. }
                    )
                {
                    independent.push(child);
                    continue; // Independent semantics are not selectable fragments.
                }
                stack.extend(
                    self.visible_semantic_children(child, entry)
                        .iter()
                        .rev()
                        .copied(),
                );
            }

            let choices = delegate.arrange(&configs)?;
            let by_instance: FastHashMap<_, _> = configs
                .iter()
                .map(Rc::as_ptr)
                .zip(elements.iter().copied())
                .collect();
            let source = |config: &Rc<SemanticsConfiguration>| {
                by_instance
                    .get(&Rc::as_ptr(config))
                    .copied()
                    .ok_or(TreeError::ForeignChildSemanticsConfiguration)
            };
            let mut routes = DelegateRoutes {
                independent,
                ..Default::default()
            };
            for &child in &elements {
                output.dispositions.insert(child, Disposition::Omitted);
            }
            for selected in choices.merge_up() {
                let child = source(selected)?;
                output.dispositions.insert(child, Disposition::MergeUp);
                routes.merge_up.push(child);
            }
            for group in choices.sibling_merge_groups() {
                let members = group.iter().map(source).collect::<Result<Vec<_>, _>>()?;
                if let Some(&anchor) = members.first() {
                    output.dispositions.insert(anchor, Disposition::Sibling);
                    output.group_members.insert(anchor, members);
                    routes.siblings.push(anchor);
                }
            }
            output.delegates.insert(id, routes);
        }
        Ok(output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        ChildSemanticsConfigurationsDelegate, Column, Directionality, Semantics, SizedBox, Text,
    };
    use incular_semantics::ChildSemanticsConfigurationsResultBuilder;

    fn boundary(key: &str, child: Widget) -> Widget {
        let widget: Widget = Semantics::new(SizedBox::new().child(child))
            .container(true)
            .into();
        widget.with_key(key)
    }

    #[test]
    fn mounted_child_semantics_delegate_marks_the_expected_boundaries() {
        let inner = boundary("inner", Text::new("inner").into());
        let wrapper = Semantics::new(SizedBox::new().child(inner)).label("label");
        let column: Widget = Column::new([wrapper]).into();
        let delegated = column
            .with_child_semantics_configurations_delegate(
                ChildSemanticsConfigurationsDelegate::new(|configs| {
                    let mut result = ChildSemanticsConfigurationsResultBuilder::new();
                    for config in configs {
                        result.mark_as_merge_up(config.clone());
                    }
                    result.build()
                }),
            )
            .with_key("delegate");
        let branch = boundary("grandparent", boundary("parent", delegated));
        let mut tree = WidgetTree::new();
        tree.mount(Directionality::new(TextDirection::Ltr, branch).into())
            .unwrap();
        tree.layout(Constraints::tight(Size::new(800., 600.)))
            .unwrap();
        tree.try_update_semantics().unwrap();

        let element = |tree: &WidgetTree, name: &str| tree.element_with_key(&name.into()).unwrap();
        let ids = ["inner", "parent", "grandparent"].map(|name| element(&tree, name));
        let assembled = |tree: &WidgetTree| {
            ids.map(|id| tree.semantics_scratch.assembled_elements.contains(&id))
        };
        assert_eq!(assembled(&tree), [true, true, true]);
        for (target, expected) in [
            ("inner", [Some(true), Some(false), Some(false)]),
            ("delegate", [None, Some(true), Some(true)]),
            ("parent", [None, Some(true), Some(false)]),
        ] {
            let render = tree.render_id(element(&tree, target)).unwrap();
            assert!(tree.mark_needs_semantics_update(render));
            tree.try_update_semantics().unwrap();
            for (i, (actual, expected)) in assembled(&tree).into_iter().zip(expected).enumerate() {
                if let Some(expected) = expected {
                    assert_eq!(actual, expected, "marking {target} affected boundary {i}");
                }
            }
        }
    }
}
