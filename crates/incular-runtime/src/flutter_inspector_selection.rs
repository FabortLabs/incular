//! Flutter-style selection state for one retained view's inspector.

use incular_core::{ChangeNotifier, ChangeNotifierSubscription};
use incular_widgets::internal::{ElementId, RenderObjectId};

use crate::Runtime;

/// Render and element arena IDs from another view cannot be interpreted
/// against this inspector's bound runtime.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("inspector selection belongs to another runtime")]
pub struct InspectorSelectionRuntimeMismatch;

/// Inspector hit candidates and projected element selection for one runtime.
///
/// State and listener delivery are synchronous. Layout and widget builds are
/// never run to resolve a selection. Stale arena IDs are not exposed as live.
pub struct FlutterInspectorSelection {
    runtime_id: u64,
    candidates: Vec<RenderObjectId>,
    index: usize,
    render: Option<RenderObjectId>,
    element: Option<ElementId>,
    changes: ChangeNotifier,
}

impl FlutterInspectorSelection {
    #[must_use]
    pub fn new(runtime: &Runtime) -> Self {
        Self {
            runtime_id: runtime.id(),
            candidates: Vec::new(),
            index: 0,
            render: None,
            element: None,
            changes: ChangeNotifier::new(),
        }
    }

    pub fn add_listener(&self, callback: impl Fn() + 'static) -> ChangeNotifierSubscription {
        self.changes.add_listener(callback)
    }

    #[must_use]
    pub fn candidates(&self) -> &[RenderObjectId] {
        &self.candidates
    }

    #[must_use]
    pub const fn index(&self) -> usize {
        self.index
    }

    pub fn set_candidates(
        &mut self,
        runtime: &Runtime,
        candidates: Vec<RenderObjectId>,
    ) -> Result<(), InspectorSelectionRuntimeMismatch> {
        self.check_runtime(runtime)?;
        self.candidates = candidates;
        self.index = 0;
        self.update_candidate(runtime);
        Ok(())
    }

    /// An out-of-range index clears the projected selection, but not the list.
    pub fn set_index(
        &mut self,
        runtime: &Runtime,
        index: usize,
    ) -> Result<(), InspectorSelectionRuntimeMismatch> {
        self.check_runtime(runtime)?;
        self.index = index;
        self.update_candidate(runtime);
        Ok(())
    }

    /// Clears candidates and selection together, notifying once.
    pub fn clear(&mut self) {
        self.candidates.clear();
        self.index = 0;
        self.render = None;
        self.element = None;
        self.changes.notify_listeners();
    }

    /// Clears only the temporary hit-test candidates, without a notification.
    pub fn clear_candidates(&mut self) {
        if !self.candidates.is_empty() {
            self.candidates.clear();
            self.index = 0;
        }
    }

    #[must_use]
    pub fn current_render(&self, runtime: &Runtime) -> Option<RenderObjectId> {
        self.check_runtime(runtime).ok()?;
        let selected = self.render?;
        let owner = runtime.tree().element_for_render(selected)?;
        (runtime.tree().find_render_object(owner).ok() == Some(selected)).then_some(selected)
    }

    #[must_use]
    pub fn current_element(&self, runtime: &Runtime) -> Option<ElementId> {
        self.check_runtime(runtime).ok()?;
        self.element
            .filter(|&element| runtime.tree().element_exists(element))
    }

    /// Projects the selected render object to its actual owning element.
    pub fn set_current_render(
        &mut self,
        runtime: &Runtime,
        render: Option<RenderObjectId>,
    ) -> Result<bool, InspectorSelectionRuntimeMismatch> {
        self.check_runtime(runtime)?;
        if self.render == render {
            return Ok(false);
        }
        self.render = render;
        self.element = render.and_then(|id| runtime.tree().element_for_render(id));
        self.changes.notify_listeners();
        Ok(true)
    }

    /// Selects the logical element, even if a transparent builder shares its
    /// child's effective render object. These are distinct inspector targets.
    pub fn set_current_element(
        &mut self,
        runtime: &Runtime,
        element: Option<ElementId>,
    ) -> Result<bool, InspectorSelectionRuntimeMismatch> {
        self.check_runtime(runtime)?;
        if let Some(id) = element
            && !runtime.tree().element_exists(id)
        {
            self.element = None;
            self.render = None;
            self.changes.notify_listeners();
            return Ok(true);
        }
        if self.current_element(runtime) == element {
            return Ok(false);
        }
        self.element = element;
        self.render = element.and_then(|id| {
            runtime
                .tree()
                .with_element_context(id, |context| context.find_render_object())
                .flatten()
        });
        self.changes.notify_listeners();
        Ok(true)
    }

    pub fn dispose(&self) {
        self.changes.dispose();
    }

    fn check_runtime(&self, runtime: &Runtime) -> Result<(), InspectorSelectionRuntimeMismatch> {
        if self.runtime_id == runtime.id() {
            Ok(())
        } else {
            Err(InspectorSelectionRuntimeMismatch)
        }
    }

    fn update_candidate(&mut self, runtime: &Runtime) {
        self.render = self.candidates.get(self.index).copied();
        self.element = self
            .render
            .and_then(|id| runtime.tree().element_for_render(id));
        self.changes.notify_listeners();
    }
}
