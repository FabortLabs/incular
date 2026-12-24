//! What a screen reader asks of the engine.

use crate::MobileEngine;
use incular_accessibility::{
    MobileAccessibilityProjection, MobileAccessibilityUpdate, SemanticActionRequest, SemanticNode,
    SemanticNodeId,
};
use incular_core::Offset;
use incular_platform::{SemanticsEvent, WindowId};
use std::{cell::RefCell, rc::Rc};

/// What a widget told the reader, and the node it is about.
type NodeEvent = (Option<SemanticNodeId>, SemanticsEvent);

/// Kept here as the system may report a screen reader before the application
/// opened its window.
#[derive(Default)]
pub(crate) struct HostSemantics {
    enabled: bool,
    events: Rc<RefCell<Vec<NodeEvent>>>,
}

impl MobileEngine {
    /// Turns the semantic tree on while something reads it.
    pub fn set_semantics_enabled(&mut self, enabled: bool) {
        if self.semantics.enabled == enabled {
            return;
        }
        self.semantics.enabled = enabled;
        if let Some(id) = self.window_id() {
            self.application.set_semantics_enabled(id, enabled);
        }
    }

    pub(crate) fn bind_semantics(&mut self, id: WindowId) {
        if self.semantics.enabled {
            self.application.set_semantics_enabled(id, true);
        }
        let events = Rc::downgrade(&self.semantics.events);
        self.application
            .set_window_semantics_event_handler(id, move |node, event| {
                if let Some(events) = events.upgrade() {
                    events.borrow_mut().push((node, event));
                }
            });
    }

    /// What changed in the semantic tree since the last call with this
    /// projection. Cheap when nothing did.
    pub fn sync_semantics(
        &mut self,
        projection: &mut MobileAccessibilityProjection,
    ) -> Option<MobileAccessibilityUpdate> {
        let id = self.window_id().filter(|_| self.semantics.enabled)?;
        self.application.sync_semantics_projection(id, projection)
    }

    /// Runs a screen reader's action. Returns whether the node took it.
    pub fn perform_semantic_action(&mut self, request: SemanticActionRequest) -> bool {
        let Some(id) = self.window_id() else {
            return false;
        };
        let performed = self.application.dispatch_accessibility_action(id, request);
        self.apply_window_commands();
        performed
    }

    /// The topmost node at a place in physical pixels that `accept` takes.
    #[must_use]
    pub fn semantic_node_at(
        &self,
        x: f64,
        y: f64,
        accept: impl Fn(&SemanticNode) -> bool,
    ) -> Option<SemanticNodeId> {
        let scale = self.metrics.scale_factor;
        let position = Offset::new((x / scale) as f32, (y / scale) as f32);
        self.application
            .semantic_node_at(self.window_id()?, position, accept)
    }

    /// Drains what widgets told the screen reader, each with its node.
    pub fn take_semantics_events(&mut self) -> Vec<(Option<SemanticNodeId>, SemanticsEvent)> {
        std::mem::take(&mut *self.semantics.events.borrow_mut())
    }

    /// The language the page resolved to, when it changed since the last call.
    pub fn take_application_locale_update(&mut self) -> Option<incular_config::Locale> {
        self.application
            .take_window_application_locale_update(self.window_id()?)
    }
}
