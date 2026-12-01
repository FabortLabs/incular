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
    pub(super) fn is_empty(&self) -> bool {
        self.delegates.is_empty()
    }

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
    pub(super) fn prepare_child_configuration_routes(
        &self,
    ) -> Result<ChildConfigurationRoutes, TreeError> {
        let mut output = ChildConfigurationRoutes::default();
        for &id in &self.tracked.child_semantics_delegates {
            let entry = self.element_live(id, "mounted child semantics delegate");
            if self.semantics_hidden(entry) {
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
                if is_simple_semantic_text_with_child_tags(entry, true) {
                    let mut configuration = SemanticsConfiguration::new();
                    if let Some(label) = element_own_label(entry) {
                        configuration.set_label(label);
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
