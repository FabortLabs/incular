use std::{any::Any, rc::Rc};

use crate::internal::TapRegionRouteCurrent;

use super::{ElementId, WidgetKind, WidgetTree};

impl WidgetTree {
    /// Finds the explicit navigator scopes in this view, deepest branch
    /// first. Covered and noncurrent routes no longer participate even if
    /// their elements and their navigator states remain mounted. The
    /// scan only runs after an actual unhandled back action.
    #[doc(hidden)]
    pub fn active_pop_scopes<T: Any>(&self) -> Vec<Rc<T>> {
        enum Visit<T> {
            Enter(ElementId),
            Leave(Rc<T>),
        }

        let mut active = Vec::new();
        let mut pending: Vec<_> = self.root.into_iter().map(Visit::Enter).collect();
        while let Some(visit) = pending.pop() {
            let id = match visit {
                Visit::Enter(id) => id,
                Visit::Leave(scope) => {
                    active.push(scope);
                    continue;
                }
            };
            let Some(element) = self.elements.get(id.0) else {
                continue;
            };
            let scope = element
                .environment_override
                .as_ref()
                .map(|scope| &scope.value);
            if matches!(
                element.widget.kind(),
                WidgetKind::Visibility { visible: false, .. }
            ) || scope
                .and_then(|scope| scope.downcast_ref::<TapRegionRouteCurrent>())
                .is_some_and(|status| !status.0)
            {
                continue;
            }
            if let Some(scope) = scope.filter(|scope| scope.is::<T>()) {
                if let Ok(scope) = scope.clone().downcast::<T>() {
                    pending.push(Visit::Leave(scope));
                }
            }
            pending.extend(element.children.iter().copied().map(Visit::Enter));
        }
        active
    }
}
