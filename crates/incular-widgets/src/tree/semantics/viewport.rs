use super::*;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct PaneChild {
    pub(super) visible_index: Option<usize>,
    pub(super) excluded: bool,
}

impl PaneChild {
    pub(super) fn from_state(
        state: &SemanticState,
        exclude_tag: &incular_semantics::SemanticsTag,
    ) -> Self {
        Self {
            visible_index: if state.hidden { None } else { state.item_index },
            excluded: state.tags.contains(exclude_tag),
        }
    }
}

impl WidgetTree {
    /// Keep the scrolling pane's point dispatch in paint order without
    /// changing its reading order or its logical first-visible index.
    pub(super) fn remember_viewport_pane_point_order(
        &mut self,
        viewport: ElementId,
        pane: SemanticNodeId,
        edges: &[(u32, u32, ElementId)],
    ) {
        let Some(node) = self.semantics.node(pane) else {
            return;
        };
        let children = &node.children;
        let entry = self.element_live(viewport, "semantic viewport remains live");
        let scopes = if let RenderKind::SliverViewport { config } = self
            .render_live(entry.render, "semantic viewport render remains live")
            .object
            .kind()
            && config.paint_order == crate::SliverPaintOrder::FirstIsTop
            && let Some(first) = entry.sliver_child_ids().first()
            && entry
                .sliver_child_ids()
                .iter()
                .any(|id| id.scope() != first.scope())
        {
            Some(
                entry
                    .children
                    .iter()
                    .copied()
                    .zip(entry.sliver_child_ids().iter().map(|id| id.scope()))
                    .collect::<FastHashMap<_, _>>(),
            )
        } else {
            None
        };
        if scopes.is_none() && children.len() == edges.len() {
            self.remember_semantic_point_order(Some(pane), edges);
            return;
        }

        // An excluded header is a sibling of the pane, not eligible inside
        // this permutation. The remaining descendants inherit their sliver
        // rank even when the actual semantic node is a box inside it.
        let selected = (children.len() != edges.len())
            .then(|| children.iter().copied().collect::<FastHashSet<_>>());
        let mut physical: Vec<_> = edges
            .iter()
            .filter_map(|&(_, sequence, element)| {
                let id = *self.semantic_ids.get(&element)?;
                if selected.as_ref().is_some_and(|set| !set.contains(&id)) {
                    return None;
                }
                let mut direct = element;
                let mut rank = 0;
                if let Some(scopes) = &scopes {
                    loop {
                        if let Some(&scope) = scopes.get(&direct) {
                            rank = scope;
                            break;
                        }
                        let Some(parent) = self.elements.get(direct.0)?.parent else {
                            break;
                        };
                        if parent == viewport {
                            break;
                        }
                        direct = parent;
                    }
                }
                Some((std::cmp::Reverse(rank), sequence, id))
            })
            .collect();
        physical.compact_sort_by_key(|&(rank, sequence, _)| (rank, sequence));
        if physical.len() != children.len()
            || physical
                .iter()
                .map(|&(_, _, id)| id)
                .eq(children.iter().copied())
        {
            self.semantic_point_order.remove(&Some(pane));
            return;
        }
        let order = self.semantic_point_order.entry(Some(pane)).or_default();
        order.clear();
        order.extend(physical.into_iter().map(|(_, sequence, id)| (sequence, id)));
    }

    /// A mounted grid publishes a vertical boundary around an independent
    /// horizontal boundary. Both positions are backed by the same render
    /// element; cells belong to the inner node, not to both.
    pub(super) fn assemble_grid_semantic_pane(
        &mut self,
        element: ElementId,
        outer: SemanticNodeId,
        build: &Collected<SemanticBuild>,
        children: &mut Vec<SemanticNodeId>,
        detached: &mut Vec<SemanticNodeId>,
    ) {
        let render = self
            .render_id(element)
            .and_then(|id| self.renders.get(id.0));
        let Some(RenderKind::TwoDimensionalScrollView { config }) =
            render.map(|render| render.object.kind())
        else {
            return;
        };
        let (role, bounds, hidden) = match build {
            Collected::Full(build) => (build.role, build.bounds, build.state.hidden),
            Collected::Bounds { bounds, hidden, .. } => {
                let Some(old) = self.semantics.node(outer) else {
                    return;
                };
                (old.role, *bounds, hidden.unwrap_or(old.state.hidden))
            }
        };
        if role != SemanticRole::ScrollView || config.exclude_from_semantics {
            if let Some(inner) = self.viewport_semantic_panes.remove(&element) {
                detached.push(inner);
            }
            return;
        }
        let previous = self.viewport_semantic_panes.get(&element).copied();
        if let (Some(inner), Collected::Bounds { hidden, .. }) = (previous, build) {
            self.semantics
                .update_geometry_and_visibility(inner, bounds, children, *hidden);
            children.clear();
            children.push(inner);
            return;
        }
        let [(controller, axis, reverse, physics), _] = config.scroll_interactions();
        let (mut state, mut actions) =
            semantic_scroll_position(controller, axis, reverse, None, physics);
        state.hidden = hidden;
        if self.pointer_actions_blocked(element) {
            for action in actions.drain(..) {
                state.blocked_user_actions.add(action);
            }
        }
        let node = SemanticNode {
            id: previous.unwrap_or(outer),
            role: SemanticRole::ScrollView,
            label: None,
            value: None,
            description: None,
            bounds,
            state,
            actions,
            children: children.clone(),
        };
        let inner = if let Some(id) = previous {
            self.semantics.update(id, node);
            id
        } else {
            let id = self.semantics.insert(node);
            self.viewport_semantic_panes.insert(element, id);
            id
        };
        children.clear();
        children.push(inner);
    }

    /// Assemble the viewport boundary separately from its scrolling pane.
    /// The outer ID stays attached to the parent; the inner ID serves
    /// scroll actions and survives changes to the visible child list.
    pub(super) fn assemble_viewport_semantic_panes(
        &mut self,
        element: ElementId,
        outer: SemanticNodeId,
        build: Collected<SemanticBuild>,
        ordered: (&[SemanticNodeId], &[(u32, u32, ElementId)]),
        changed_children: &FastHashMap<SemanticNodeId, PaneChild>,
        detached: &mut Vec<SemanticNodeId>,
    ) {
        let (children, traversal_edges) = ordered;
        let old_inner = self.viewport_semantic_panes.get(&element).copied();
        let old_content = old_inner.unwrap_or(outer);
        let role = match &build {
            Collected::Full(build) => build.role,
            Collected::Bounds { .. } => self.semantics.node(old_content).unwrap().role,
        };
        let is_sliver = matches!(
            self.element_live(element, "semantic scroll element remains live")
                .widget
                .kind(),
            WidgetKind::SliverViewport { .. }
        );
        let indexed_state = match &build {
            Collected::Full(build) => &build.state,
            Collected::Bounds { .. } => &self.semantics.node(outer).unwrap().state,
        };
        let indexed_item = indexed_state.item_index.is_some()
            && indexed_state
                .tags
                .contains(crate::Viewport::use_two_pane_semantics_tag());
        // A sliver viewport can introduce two panes. Separately, an indexed
        // item that is itself a scroll boundary needs an outer node for the
        // enclosing viewport's index and tags, not for its scrolling flags.
        let split = role == SemanticRole::ScrollView
            && (indexed_item || (is_sliver && !children.is_empty()));
        let exclude_tag = crate::Viewport::exclude_from_scrolling_tag();
        let pane_child = |id: SemanticNodeId| {
            changed_children.get(&id).copied().unwrap_or_else(|| {
                self.semantics
                    .node(id)
                    .map(|node| PaneChild::from_state(&node.state, exclude_tag))
                    .unwrap_or_default()
            })
        };
        let is_excluded = |id| pane_child(id).excluded;
        // Scroll indices describe logical order, not screen-reader reading
        // order. Reversed/RTL viewports or sort keys can change the latter.
        let first_visible_index = (is_sliver && split)
            .then(|| {
                children
                    .iter()
                    .copied()
                    .zip(traversal_edges)
                    .filter_map(|(id, &(_, sequence, _))| {
                        let child = pane_child(id);
                        (!child.excluded)
                            .then_some(child.visible_index)
                            .flatten()
                            .map(|index| (sequence, index))
                    })
                    .min_by_key(|(sequence, _)| *sequence)
                    .map(|(_, index)| index)
            })
            .flatten();
        let mut excluded = Vec::new();
        let mut included = Vec::new();
        let children = if is_sliver && split && children.iter().copied().any(is_excluded) {
            for &id in children {
                if is_excluded(id) {
                    excluded.push(id);
                } else {
                    included.push(id);
                }
            }
            &included
        } else {
            children
        };
        if let Some(old) = old_inner.and_then(|id| self.semantics.node(id)) {
            // The normal attachment sweep only examines the outer node.
            // An old inner descendant can move, or leave the graph.
            detached.extend(old.children.iter().copied());
        }
        let mut content = match build {
            Collected::Full(build) => SemanticNode {
                id: old_content,
                role: build.role,
                label: build.label,
                value: build.value,
                description: build.description,
                bounds: build.bounds,
                state: build.state,
                actions: build.actions,
                children: children.to_vec(),
            },
            Collected::Bounds { bounds, hidden, .. } => {
                let old_index = self
                    .semantics
                    .node(old_content)
                    .and_then(|node| node.state.scroll_metrics)
                    .and_then(|metrics| metrics.first_visible_index);
                if split == old_inner.is_some() && old_index == first_visible_index {
                    self.semantics.update_geometry_and_visibility(
                        old_content,
                        bounds,
                        children,
                        hidden,
                    );
                    if let Some(inner) = old_inner {
                        let mut outer_children = vec![inner];
                        outer_children.extend(excluded);
                        self.semantics.update_geometry_and_visibility(
                            outer,
                            bounds,
                            &outer_children,
                            hidden,
                        );
                    }
                    return;
                }
                let mut node = self.semantics.node(old_content).unwrap().clone();
                node.bounds = bounds;
                if let Some(hidden) = hidden {
                    node.state.hidden = hidden;
                }
                if old_inner.is_some() {
                    let outer_state = &self.semantics.node(outer).unwrap().state;
                    node.state.tags.clone_from(&outer_state.tags);
                    node.state.sort_key.clone_from(&outer_state.sort_key);
                    node.state
                        .custom_sort_key
                        .clone_from(&outer_state.custom_sort_key);
                    if indexed_item {
                        node.state.item_index = outer_state.item_index;
                        node.state.set_size = outer_state.set_size;
                    }
                }
                node.children = children.to_vec();
                node
            }
        };
        if let Some(metrics) = &mut content.state.scroll_metrics {
            metrics.first_visible_index = first_visible_index;
        }
        if !split {
            if let Some(inner) = self.viewport_semantic_panes.remove(&element) {
                detached.push(inner);
            }
            content.id = outer;
            self.semantics.update(outer, content);
            return;
        }

        let bounds = content.bounds;
        let outer_state = SemanticState {
            hidden: content.state.hidden,
            tags: std::mem::take(&mut content.state.tags),
            sort_key: content.state.sort_key.take(),
            custom_sort_key: content.state.custom_sort_key.take(),
            item_index: if indexed_item {
                content.state.item_index.take()
            } else {
                None
            },
            set_size: if indexed_item {
                content.state.set_size.take()
            } else {
                None
            },
            ..SemanticState::default()
        };
        let inner = if let Some(inner) = old_inner {
            content.id = inner;
            self.semantics.update(inner, content);
            inner
        } else {
            let inner = self.semantics.insert(content);
            self.viewport_semantic_panes.insert(element, inner);
            inner
        };
        let mut outer_children = vec![inner];
        outer_children.extend(excluded);
        self.semantics.update(
            outer,
            SemanticNode {
                id: outer,
                role: SemanticRole::GenericContainer,
                label: None,
                value: None,
                description: None,
                bounds,
                state: outer_state,
                actions: Vec::new(),
                children: outer_children,
            },
        );
    }
}
