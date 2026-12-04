use std::{any::Any, rc::Rc};

use crate::internal::TapRegionRouteCurrent;

use super::{ElementId, WidgetKind, WidgetTree};

impl WidgetTree {
    /// Finds the explicit navigator scopes in this view, deepest branch
    /// first. Covered and noncurrent routes no longer participate even if
    /// their elements and their navigator states remain mounted. The
    /// selected child of an IndexedStack is the only active branch even
    /// while its siblings keep their navigator state.
    #[doc(hidden)]
    pub fn active_pop_scopes<T>(
        &self,
        mut select: impl FnMut(&Rc<dyn Any>) -> Option<T>,
    ) -> Vec<(ElementId, T)> {
        enum Visit<T> {
            Enter(ElementId),
            Leave(ElementId, T),
        }

        let mut active = Vec::new();
        let mut pending: Vec<_> = self.root.into_iter().map(Visit::Enter).collect();
        while let Some(visit) = pending.pop() {
            let id = match visit {
                Visit::Enter(id) => id,
                Visit::Leave(id, scope) => {
                    active.push((id, scope));
                    continue;
                }
            };
            let Some(element) = self.elements.get(id.0) else {
                continue;
            };
            let scope = element
                .environment_override
                .as_deref()
                .map(|scope| &scope.value);
            if !Self::pop_branch_is_current(element) {
                continue;
            }
            if let Some(scope) = scope.and_then(&mut select) {
                pending.push(Visit::Leave(id, scope));
            }
            pending.extend(
                Self::pop_branch_children(element)
                    .iter()
                    .copied()
                    .map(Visit::Enter),
            );
        }
        active
    }

    /// Revalidates one previously selected mounted scope without rescanning
    /// all active branches for every high-frequency swipe sample.
    #[doc(hidden)]
    pub fn is_active_pop_scope<T: Any>(&self, scope: ElementId, expected: &T) -> bool {
        let matches = self
            .elements
            .get(scope.0)
            .and_then(|element| element.environment_override.as_deref())
            .and_then(|scope| scope.value.downcast_ref::<T>())
            .is_some_and(|value| std::ptr::eq(value, expected));
        if !matches {
            return false;
        }
        let mut parent = Some(scope);
        let mut descendant = None;
        while let Some(id) = parent {
            let Some(element) = self.elements.get(id.0) else {
                return false;
            };
            if !Self::pop_branch_is_current(element) {
                return false;
            }
            if let Some(child) = descendant
                && matches!(element.widget.kind(), WidgetKind::IndexedStack { .. })
                && !Self::pop_branch_children(element).contains(&child)
            {
                return false;
            }
            descendant = Some(id);
            parent = element.parent;
        }
        true
    }

    fn pop_branch_children(element: &super::Element) -> &[ElementId] {
        match element.widget.kind() {
            WidgetKind::IndexedStack { index, .. } => index
                .and_then(|slot| element.children.get(slot))
                .map_or(&[], std::slice::from_ref),
            _ => &element.children,
        }
    }

    fn pop_branch_is_current(element: &super::Element) -> bool {
        !matches!(
            element.widget.kind(),
            WidgetKind::Visibility { visible: false, .. }
        ) && !element
            .environment_override
            .as_deref()
            .and_then(|scope| scope.value.downcast_ref::<TapRegionRouteCurrent>())
            .is_some_and(|status| !status.0)
    }
}
