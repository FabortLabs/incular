//! Flutter-style selection state for one retained view's inspector.

use std::{any::Any, rc::Rc};

use incular_core::{ChangeNotifier, ChangeNotifierSubscription, DiagnosticsNode};
use incular_widgets::internal::{ElementId, RenderObjectId};
use incular_widgets::{
    FlutterInspectorObjectError, FlutterInspectorObjectId, FlutterInspectorObjects,
    FlutterInspectorProjectRoots,
};

use crate::Runtime;

/// Render and element arena IDs from another view cannot be interpreted
/// against this inspector's bound runtime.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("inspector selection belongs to another runtime")]
pub struct InspectorSelectionRuntimeMismatch;

#[derive(Clone, Copy, Debug)]
enum Target {
    Element(ElementId),
    Render(RenderObjectId),
}

/// A programmatic inspector target qualified by its owning runtime.
#[derive(Clone, Copy, Debug)]
pub struct FlutterInspectorTarget {
    runtime_id: u64,
    target: Target,
}

impl FlutterInspectorTarget {
    /// Captures an element that is currently attached to the given runtime.
    #[must_use]
    pub fn for_element(runtime: &Runtime, element: ElementId) -> Option<Self> {
        runtime.tree().find_render_object(element).ok()?;
        Some(Self {
            runtime_id: runtime.id(),
            target: Target::Element(element),
        })
    }

    /// Captures a render object that is currently attached to the given runtime.
    #[must_use]
    pub fn for_render(runtime: &Runtime, render: RenderObjectId) -> Option<Self> {
        let owner = runtime.tree().element_for_render(render)?;
        if runtime.tree().find_render_object(owner).ok()? != render {
            return None;
        }
        Some(Self {
            runtime_id: runtime.id(),
            target: Target::Render(render),
        })
    }

    /// Reads the object whose type should be used for source navigation.
    /// An element reference resolves to its configuring widget; ordinary
    /// objects and render references are returned unchanged. A retired
    /// element no longer has a descriptor, while a disposed token is an
    /// error. This never creates, builds, or mounts an element.
    pub fn to_object_for_source_location(
        runtime: &Runtime,
        objects: &FlutterInspectorObjects,
        id: Option<FlutterInspectorObjectId>,
    ) -> Result<Option<Rc<dyn Any>>, InspectorSelectionByIdError> {
        let Some(object) = objects.to_object(id)? else {
            return Ok(None);
        };
        let Some(target) = object.downcast_ref::<Self>() else {
            return Ok(Some(object));
        };
        let Target::Element(element) = target.target else {
            return Ok(Some(object));
        };
        if target.runtime_id != runtime.id() {
            return Err(InspectorSelectionRuntimeMismatch.into());
        }
        Ok(runtime
            .tree()
            .element_widget(element)
            .map(|widget| Rc::new(widget.clone()) as Rc<dyn Any>))
    }
}

/// A grouped inspector command could not resolve its selection target.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum InspectorSelectionByIdError {
    #[error(transparent)]
    Runtime(#[from] InspectorSelectionRuntimeMismatch),
    #[error(transparent)]
    Reference(#[from] FlutterInspectorObjectError),
}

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

    /// Classifies the selected element's own call site against current project
    /// roots. Window changes and root-list edits do not make cached results
    /// stick to an old element; untracked elements are not local.
    #[must_use]
    pub fn selected_element_is_local(
        &self,
        runtime: &Runtime,
        roots: &FlutterInspectorProjectRoots,
    ) -> Option<bool> {
        self.current_element(runtime)
            .map(|element| runtime.tree().is_element_local_creation(element, roots))
    }

    /// Captures structured diagnostics for the live selection. Source fields
    /// belong to this exact element and are recomputed with the supplied
    /// roots. A nonlocal element omits the project marker instead of
    /// reporting a synthetic owner or a false-valued field.
    #[must_use]
    pub fn selected_element_diagnostics(
        &self,
        runtime: &Runtime,
        roots: &FlutterInspectorProjectRoots,
    ) -> Option<DiagnosticsNode> {
        Self::element_diagnostics(runtime, roots, self.current_element(runtime)?)
    }

    /// Resolves a summary selection to the closest source-local ancestor,
    /// including the selection itself if it belongs to the project. This
    /// does not replace the user's full-tree selection. Builds without
    /// DevTools source tracking return the same element as the full tree.
    #[must_use]
    pub fn selected_summary_element(
        &self,
        runtime: &Runtime,
        roots: &FlutterInspectorProjectRoots,
    ) -> Option<ElementId> {
        let mut current = self.current_element(runtime)?;
        if !cfg!(feature = "devtools") {
            return Some(current);
        }
        let tree = runtime.tree();
        while !tree.is_element_local_creation(current, roots) {
            current = tree.parent(current)?;
        }
        Some(current)
    }

    /// Captures diagnostics for the live summary selection, without
    /// scheduling new work or emitting another selection notification.
    #[must_use]
    pub fn selected_summary_diagnostics(
        &self,
        runtime: &Runtime,
        roots: &FlutterInspectorProjectRoots,
    ) -> Option<DiagnosticsNode> {
        Self::element_diagnostics(
            runtime,
            roots,
            self.selected_summary_element(runtime, roots)?,
        )
    }

    fn element_diagnostics(
        runtime: &Runtime,
        roots: &FlutterInspectorProjectRoots,
        selected: ElementId,
    ) -> Option<DiagnosticsNode> {
        let tree = runtime.tree();
        let mut node = tree.element_diagnostics(selected)?;
        if let Some(site) = tree.element_creation_site(selected) {
            node = node.with_detail(
                "creationLocation",
                serde_json::json!({
                    "file": site.file(),
                    "line": site.line(),
                    "column": site.column(),
                }),
            );
        }
        if tree.is_element_local_creation(selected, roots) {
            node = node.with_detail("createdByLocalProject", true);
        }
        Some(node)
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

    /// Selects a mounted tool target and clears temporary on-device hits
    /// only when the selection changes. Missing, stale, foreign, and
    /// already selected targets do not notify.
    pub fn set_selection(
        &mut self,
        runtime: &Runtime,
        target: Option<FlutterInspectorTarget>,
    ) -> Result<bool, InspectorSelectionRuntimeMismatch> {
        self.check_runtime(runtime)?;
        let Some(target) = target.filter(|target| target.runtime_id == self.runtime_id) else {
            return Ok(false);
        };
        match target.target {
            Target::Element(element)
                if self.current_element(runtime) != Some(element)
                    && FlutterInspectorTarget::for_element(runtime, element).is_some() =>
            {
                self.clear_candidates();
                self.set_current_element(runtime, Some(element))
            }
            Target::Render(render)
                if self.current_render(runtime) != Some(render)
                    && FlutterInspectorTarget::for_render(runtime, render).is_some() =>
            {
                self.clear_candidates();
                self.set_current_render(runtime, Some(render))
            }
            _ => Ok(false),
        }
    }

    /// Resolves a live inspector object reference before selecting it. A
    /// disposed token reports the registry error rather than clearing the
    /// current selection. Inspection does not keep the target widget alive.
    pub fn set_selection_by_id(
        &mut self,
        runtime: &Runtime,
        objects: &FlutterInspectorObjects<FlutterInspectorTarget>,
        id: Option<FlutterInspectorObjectId>,
    ) -> Result<bool, InspectorSelectionByIdError> {
        self.check_runtime(runtime)?;
        Ok(self.set_selection(runtime, objects.to_object(id)?.as_deref().copied())?)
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
