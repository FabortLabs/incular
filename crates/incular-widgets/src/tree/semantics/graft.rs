//! Named accessibility traversal links leave physical hit-test ancestry intact.

use super::*;

type Edges = Vec<(u32, u32, ElementId)>;
type HitOrders = FastHashMap<Option<ElementId>, Vec<(u32, ElementId)>>;
const DETACHED: u32 = u32::MAX - 2;

struct PortalSemanticTarget {
    anchor: Option<u32>,
    painted_parent: u32,
}

impl WidgetTree {
    pub(super) fn graft_semantic_traversal(
        &self,
        builds: &mut Vec<Collected>,
        edges: &mut Edges,
        detached: &mut Vec<SemanticNodeId>,
        invalid_parent: &mut Option<(ElementId, ElementId)>,
    ) -> HitOrders {
        detached.clear();
        *invalid_parent = None;
        let mut hit_orders = HitOrders::default();
        if self.tracked.semantic_traversal_links.is_empty()
            && self.measured_overlay_slots.is_empty()
        {
            return hit_orders;
        }
        let by_element = builds
            .iter()
            .enumerate()
            .map(|(index, build)| (build.element(), index as u32))
            .collect::<FastHashMap<_, _>>();
        let mut targets = FastHashMap::<Arc<str>, Option<u32>>::default();
        for element in &self.tracked.semantic_traversal_links {
            let Some(&index) = by_element.get(element) else {
                continue;
            };
            let properties = self
                .element_live(*element, "semantic link remains live")
                .widget
                .semantic_properties();
            if let Some(target) = &properties.traversal_parent {
                // A duplicate name cannot select a deterministic parent.
                let slot = targets.entry(target.clone()).or_insert(Some(index));
                if *slot != Some(index) {
                    *slot = None;
                }
            }
        }
        let portal_targets = self.measured_portal_semantic_targets(&by_element);
        let browser = cfg!(target_arch = "wasm32");
        if browser {
            self.write_portal_aria_ownership(builds, &portal_targets, &by_element);
        }
        let mut traversal_parent = vec![DETACHED; builds.len()];
        let mut changed_parents = FastHashSet::default();
        for &(parent, _, child) in edges.iter() {
            let properties = self
                .element_live(child, "semantic child remains live")
                .widget
                .semantic_properties();
            let new_parent = if let Some(name) = &properties.traversal_child {
                targets.get(name).copied().flatten().unwrap_or(DETACHED)
            } else {
                portal_targets
                    .get(&child)
                    .and_then(|target| target.anchor)
                    .unwrap_or(parent)
            };
            traversal_parent[by_element[&child] as usize] = new_parent;
            if parent != new_parent {
                changed_parents.insert(parent);
                changed_parents.insert(new_parent);
            }
            if !browser
                && let Some(target) = portal_targets.get(&child)
                && target.painted_parent != parent
            {
                changed_parents.insert(parent);
                changed_parents.insert(target.painted_parent);
            }
        }
        if changed_parents.is_empty() {
            return hit_orders;
        }
        // The browser expresses traversal with aria-owns rather than
        // changing DOM or framework ancestry. Other hosts graft the
        // semantic tree, preserving a separate physical hit order.
        let mut physical_parents = vec![TOP_LEVEL; builds.len()];
        for &(parent, _, child) in edges.iter() {
            physical_parents[by_element[&child] as usize] = parent;
        }
        if !browser {
            // Independently of any other grafts, a named traversal
            // parent cannot lie inside its own child's hit-test subtree.
            for (child, target) in traversal_parent.iter_mut().enumerate() {
                if *target == DETACHED || *target == physical_parents[child] {
                    continue;
                }
                let mut ancestor = *target;
                while ancestor != TOP_LEVEL {
                    if ancestor as usize == child {
                        invalid_parent.get_or_insert((
                            builds[*target as usize].element(),
                            builds[child].element(),
                        ));
                        *target = DETACHED;
                        break;
                    }
                    ancestor = physical_parents[ancestor as usize];
                }
            }
        }
        let attached = attached_nodes(&traversal_parent);
        // A removed parent can already be gone from the retained arena by
        // this pass. Seed removal from each pruned member, not only from its
        // previously published parent's children.
        detached.extend(
            builds
                .iter()
                .zip(&attached)
                .filter_map(|(build, attached)| {
                    (!attached)
                        .then(|| self.semantic_ids.get(&build.element()).copied())
                        .flatten()
                }),
        );
        let element_for_parent = |index: u32| {
            if index == TOP_LEVEL {
                None
            } else {
                Some(builds[index as usize].element())
            }
        };
        if !browser {
            for &parent in &changed_parents {
                if parent == TOP_LEVEL || (parent != DETACHED && attached[parent as usize]) {
                    hit_orders.entry(element_for_parent(parent)).or_default();
                }
            }
            for &(physical_parent, sequence, child) in edges.iter() {
                let point_parent = portal_targets
                    .get(&child)
                    .map_or(physical_parent, |target| target.painted_parent);
                if (point_parent == TOP_LEVEL || attached[point_parent as usize])
                    && attached[by_element[&child] as usize]
                    && let Some(order) = hit_orders.get_mut(&element_for_parent(point_parent))
                {
                    order.push((sequence, child));
                }
            }
        }
        let mut relocated = vec![DETACHED; builds.len()];
        let mut next = 0;
        for (index, attached) in attached.iter().copied().enumerate() {
            if attached {
                relocated[index] = next;
                next += 1;
            }
        }
        edges.retain_mut(|(parent, _, child)| {
            let index = by_element[child] as usize;
            if !attached[index] {
                return false;
            }
            let mut target = traversal_parent[index];
            if browser {
                target = physical_parents[index];
                // A linked descendant may survive a pruned physical
                // branch. Reattach it at its closest retained ancestor.
                while target != TOP_LEVEL && !attached[target as usize] {
                    target = physical_parents[target as usize];
                }
            }
            *parent = if target == TOP_LEVEL {
                target
            } else {
                relocated[target as usize]
            };
            true
        });
        let mut index = 0;
        builds.retain(|_| {
            let keep = attached[index];
            index += 1;
            keep
        });
        hit_orders
    }

    /// The popup follows its regular anchor in traversal, but measured
    /// Overlay coordinates and paint ancestry govern point dispatch.
    /// An absent or multiple-node anchor keeps its logical container.
    fn measured_portal_semantic_targets(
        &self,
        builds: &FastHashMap<ElementId, u32>,
    ) -> FastHashMap<ElementId, PortalSemanticTarget> {
        let mut targets = FastHashMap::default();
        if self.measured_overlay_slots.is_empty() {
            return targets;
        }
        let mut work = Vec::new();
        let mut logical_roots = |root: ElementId, on_root: &mut dyn FnMut(ElementId)| {
            work.clear();
            work.push(root);
            while let Some(element) = work.pop() {
                if builds.contains_key(&element) {
                    on_root(element);
                } else if let Some(node) = self.elements.get(element.0) {
                    work.extend(node.children.iter().rev().copied());
                }
            }
        };
        for (_, _, _, _, anchor, popup) in self.transient_portal_entries() {
            let Some(graft) = self
                .render_id(popup)
                .and_then(|render| self.rendered_overlay_spaces.get(&render))
                .and_then(|space| space.graft)
            else {
                continue;
            };
            let mut painted_parent = TOP_LEVEL;
            let mut cursor = self.element_for_render(graft.stack);
            while let Some(id) = cursor {
                if let Some(&index) = builds.get(&id) {
                    painted_parent = index;
                    break;
                }
                cursor = self.elements.get(id.0).and_then(|entry| entry.parent);
            }
            let mut single = None;
            let mut multiple = false;
            logical_roots(anchor, &mut |element| {
                if single.replace(builds[&element]).is_some() {
                    multiple = true;
                }
            });
            let anchor = single.filter(|_| !multiple);
            logical_roots(popup, &mut |element| {
                targets.insert(
                    element,
                    PortalSemanticTarget {
                        anchor,
                        painted_parent,
                    },
                );
            });
        }
        targets
    }

    fn write_portal_aria_ownership(
        &self,
        builds: &mut [Collected],
        targets: &FastHashMap<ElementId, PortalSemanticTarget>,
        by_element: &FastHashMap<ElementId, u32>,
    ) {
        use incular_semantics::SemanticTraversalLinks;

        for (&child, target) in targets {
            let Some(target) = target.anchor else {
                continue;
            };
            // Explicit app-authored child links take precedence.
            if self.elements.get(child.0).is_some_and(|element| {
                element
                    .widget
                    .semantic_properties()
                    .traversal_child
                    .is_some()
            }) {
                continue;
            }
            let Some(Collected::Full(parent)) = builds.get_mut(target as usize) else {
                continue;
            };
            let parent_link = parent.state.traversal_links.get_or_insert_with(|| {
                Arc::new(SemanticTraversalLinks {
                    parent_identifier: None,
                    child_identifier: None,
                })
            });
            let identifier = Arc::make_mut(parent_link)
                .parent_identifier
                .get_or_insert_with(|| {
                    Arc::from(format!(
                        "incular-portal-{}-{}-{}",
                        self.tree_id(),
                        parent.element.0.index(),
                        parent.element.0.generation(),
                    ))
                })
                .clone();
            let Some(Collected::Full(child)) = builds.get_mut(by_element[&child] as usize) else {
                continue;
            };
            let child_link = child.state.traversal_links.get_or_insert_with(|| {
                Arc::new(SemanticTraversalLinks {
                    parent_identifier: None,
                    child_identifier: None,
                })
            });
            Arc::make_mut(child_link).child_identifier = Some(identifier);
        }
    }

    /// Named traversal does not rewrite the physical hit ancestry. An
    /// unresolved or cyclic branch is absent from both.
    pub(super) fn apply_grafted_hit_orders(&mut self, hit_orders: HitOrders) {
        for (parent, order) in hit_orders {
            let parent = match parent {
                Some(element) => {
                    let Some(&id) = self.semantic_ids.get(&element) else {
                        continue;
                    };
                    Some(id)
                }
                None => None,
            };
            let mapped = self.semantic_point_order.entry(parent).or_default();
            mapped.clear();
            mapped.extend(order.into_iter().filter_map(|(sequence, child)| {
                self.semantic_ids
                    .get(&child)
                    .copied()
                    .map(|id| (sequence, id))
            }));
            mapped.sort_unstable_by_key(|&(sequence, _)| sequence);
        }
    }
}

/// Each member has at most one traversal parent. Walk links iteratively,
/// promoting chains ending at a root and dropping missing or cyclic chains.
fn attached_nodes(parents: &[u32]) -> Vec<bool> {
    const VISITING: u8 = 1;
    const LINKED: u8 = 2;
    const PRUNED: u8 = 3;
    let mut state = vec![0u8; parents.len()];
    let mut path = Vec::new();
    for index in 0..parents.len() {
        if state[index] != 0 {
            continue;
        }
        let mut current = index as u32;
        while let Some(status) = state.get_mut(current as usize) {
            if *status != 0 {
                break;
            }
            *status = VISITING;
            path.push(current as usize);
            current = parents[current as usize];
        }
        let linked = current == TOP_LEVEL || state.get(current as usize) == Some(&LINKED);
        for slot in path.drain(..) {
            state[slot] = if linked { LINKED } else { PRUNED };
        }
    }
    state.into_iter().map(|status| status == LINKED).collect()
}
