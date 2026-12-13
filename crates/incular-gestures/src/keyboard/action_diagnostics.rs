use incular_core::DiagnosticsNode;

use super::{Action, CommandId, ErasedActionScope, Intent};
#[cfg(debug_assertions)]
use super::{Actions, Command};
#[cfg(debug_assertions)]
use incular_core::DiagnosticsProperty;
use std::rc::Rc;

impl<C: CommandId> Intent<C> {
    /// The default intent wrapper declares no extra inspector properties.
    #[must_use]
    pub fn debug_properties(&self) -> Vec<DiagnosticsNode> {
        Vec::new()
    }
}

impl<C: CommandId> Action<C> {
    /// Supplies the action's inspector label. This never calls its handler
    /// and has no effect on command equality or resolution.
    #[must_use]
    #[allow(unused_mut)]
    pub fn debug_label(mut self, label: impl Into<Rc<str>>) -> Self {
        #[cfg(debug_assertions)]
        {
            self.debug_label = Some(label.into());
        }
        #[cfg(not(debug_assertions))]
        let _ = label;
        self
    }
}

#[cfg(debug_assertions)]
impl<C: CommandId> Actions<C> {
    pub(super) fn inspector_action_entries(&self) -> Vec<String> {
        let kind = std::any::type_name::<C>();
        let short_kind = kind.rsplit("::").next().unwrap_or(kind);
        let mut seen = std::collections::HashSet::new();
        let mut entries = self
            .scopes
            .iter()
            .rev()
            .flat_map(|scope| &scope.actions)
            .filter(|(command, _)| seen.insert(*command))
            .map(|(command, action)| {
                let erased: &dyn std::any::Any = command;
                let name = erased
                    .downcast_ref::<Command>()
                    .map_or(short_kind, Command::name);
                let label = action.debug_label.as_deref().unwrap_or("Action");
                let id = (Rc::as_ptr(&action.listeners) as usize) & 0xfffff;
                format!("{name}: {label}#{id:05x}")
            })
            .collect::<Vec<_>>();
        entries.sort_unstable();
        entries
    }
}

impl ErasedActionScope {
    /// Debug properties from the real typed owning scope, with a dispatcher
    /// property only when explicitly supplied.
    #[must_use]
    pub fn debug_properties(&self) -> Vec<DiagnosticsNode> {
        #[cfg(debug_assertions)]
        {
            let mut properties = Vec::with_capacity(1 + usize::from(self.dispatcher.is_some()));
            if let Some(dispatcher) = &self.dispatcher {
                let id = (Rc::as_ptr(dispatcher) as *const () as usize) & 0xfffff;
                properties.push(DiagnosticsNode::property(&DiagnosticsProperty::new(
                    "dispatcher",
                    Some(format!("ActionDispatcher#{id:05x}")),
                )));
            }
            let entries = self.registry.describe_actions().join(", ");
            properties.push(DiagnosticsNode::property(&DiagnosticsProperty::new(
                "actions",
                Some(format!("{{{entries}}}")),
            )));
            properties
        }
        #[cfg(not(debug_assertions))]
        Vec::new()
    }
}
