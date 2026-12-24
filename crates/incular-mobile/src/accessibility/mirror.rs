use super::SemanticTraits;
use incular_accessibility::{MobileAccessibilityUpdate, SemanticAnnotationFlag, SemanticNode};
use std::{collections::HashMap, sync::Arc};

/// The host's view, above the tree. A projection counts its nodes from 1.
pub const ROOT: i32 = 0;

/// A node as the system last heard of it.
#[derive(Clone, Debug)]
pub struct MirrorNode {
    pub semantic: Arc<SemanticNode>,
    /// In reading order.
    pub children: Vec<i32>,
    /// [`ROOT`] for a node nothing contains.
    pub parent: i32,
}

/// What an update did to a [`SemanticMirror`].
#[derive(Debug, Default)]
pub struct MirrorChanges {
    /// New and changed nodes, with what they were before.
    pub changed: Vec<(i32, Option<Arc<SemanticNode>>)>,
    pub removed: Vec<i32>,
    /// The native views of removed nodes, which a reader may no longer enter.
    pub removed_platform_views: Vec<u64>,
    /// The page that came up, which a reader announces.
    pub shown_route: Option<i32>,
}

/// A copy of the projected semantic tree, by the projection's node numbers.
///
/// Both systems keep numbers in 32 bits, and a node that no longer fits is
/// left out.
#[derive(Debug, Default)]
pub struct SemanticMirror {
    nodes: HashMap<i32, MirrorNode>,
    roots: Vec<i32>,
    /// The nodes that scope a page, in reading order.
    routes: Vec<i32>,
    shown_route: Option<i32>,
}

impl SemanticMirror {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The number the system knows a projected node by.
    #[must_use]
    pub fn id(native_id: u64) -> Option<i32> {
        i32::try_from(native_id).ok()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    #[must_use]
    pub fn get(&self, id: i32) -> Option<&MirrorNode> {
        self.nodes.get(&id)
    }

    #[must_use]
    pub fn node(&self, id: i32) -> Option<&SemanticNode> {
        self.nodes.get(&id).map(|node| &*node.semantic)
    }

    /// The nodes inside `id`, or the roots for [`ROOT`].
    #[must_use]
    pub fn children(&self, id: i32) -> &[i32] {
        if id == ROOT {
            &self.roots
        } else {
            self.nodes.get(&id).map_or(&[], |node| &node.children)
        }
    }

    /// Changes a node ahead of the app's answer, so that the answer reports
    /// nothing twice.
    pub fn edit(&mut self, id: i32, change: impl FnOnce(&mut SemanticNode)) {
        if let Some(node) = self.nodes.get_mut(&id) {
            change(Arc::make_mut(&mut node.semantic));
        }
    }

    pub fn apply(&mut self, update: MobileAccessibilityUpdate) -> MirrorChanges {
        let scopes = |node: &SemanticNode| node.flag(SemanticAnnotationFlag::ScopesRoute);
        let removed: Vec<_> = update.removed.into_iter().filter_map(Self::id).collect();
        let mut routes_changed = !removed.is_empty();
        let mut changed = Vec::with_capacity(update.nodes.len());
        for node in update.nodes {
            let Some(id) = Self::id(node.native_id) else {
                continue;
            };
            let children: Vec<_> = node.children.into_iter().filter_map(Self::id).collect();
            let old = self.nodes.remove(&id);
            routes_changed |= old.as_ref().is_none_or(|old| {
                old.children != children || scopes(&old.semantic) != scopes(&node.semantic)
            });
            self.nodes.insert(
                id,
                MirrorNode {
                    semantic: node.semantic,
                    children,
                    parent: old.as_ref().map_or(ROOT, |old| old.parent),
                },
            );
            changed.push((id, old.map(|old| old.semantic)));
        }
        for &(id, _) in &changed {
            for child in self.children(id).to_vec() {
                self.set_parent(child, id);
            }
        }
        self.roots = update.roots.into_iter().filter_map(Self::id).collect();
        for root in self.roots.clone() {
            self.set_parent(root, ROOT);
        }
        let removed_platform_views = removed
            .iter()
            .filter_map(|id| self.nodes.remove(id)?.semantic.state.platform_view_id)
            .collect();
        MirrorChanges {
            changed,
            removed,
            removed_platform_views,
            shown_route: routes_changed.then(|| self.follow_routes()).flatten(),
        }
    }

    fn set_parent(&mut self, id: i32, parent: i32) {
        if let Some(node) = self.nodes.get_mut(&id) {
            node.parent = parent;
        }
    }

    /// Finds the last page that is new, or the last one when some went.
    fn follow_routes(&mut self) -> Option<i32> {
        let mut routes = Vec::new();
        self.collect_routes(ROOT, &mut routes);
        let shown = routes
            .iter()
            .rfind(|route| !self.routes.contains(route))
            .or(routes.last())
            .copied()
            .filter(|&route| self.shown_route != Some(route) || routes.len() != self.routes.len());
        self.routes = routes;
        if shown.is_some() {
            self.shown_route = shown;
        }
        shown
    }

    fn collect_routes(&self, id: i32, routes: &mut Vec<i32>) {
        if self
            .node(id)
            .is_some_and(|node| node.flag(SemanticAnnotationFlag::ScopesRoute))
        {
            routes.push(id);
        }
        for &child in self.children(id) {
            self.collect_routes(child, routes);
        }
    }

    /// The first name `name` finds in a page, among the nodes that name one.
    pub fn route_name<T>(
        &self,
        route: i32,
        name: &impl Fn(&SemanticNode) -> Option<T>,
    ) -> Option<T> {
        self.node(route)
            .filter(|node| node.flag(SemanticAnnotationFlag::NamesRoute))
            .and_then(name)
            .or_else(|| {
                self.children(route)
                    .iter()
                    .find_map(|&child| self.route_name(child, name))
            })
    }
}
