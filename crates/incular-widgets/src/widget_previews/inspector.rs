use crate::{
    Widget,
    tree::{ElementAddress, ElementId, WidgetTree},
};

use super::PreviewSourceLocation;

/// Source provenance for one explicitly marked inspector element.
/// The scope's value is private and is never inherited by inspector selection.
pub(crate) struct InspectorSource(pub(crate) PreviewSourceLocation);

impl PreviewSourceLocation {
    /// Wraps a widget in a layout-transparent inspector entry with this source.
    /// Selecting any child still uses that child's own location, if present.
    #[must_use]
    pub fn mark_widget(self, child: impl Into<Widget>) -> Widget {
        Widget::environment_scope(InspectorSource(self), child.into())
    }
}

/// Selection for an embedded widget preview inspector.
///
/// The preview host owns editor navigation. Selecting a live, newly selected
/// element emits its explicit location once. It does not launch an editor,
/// communicate with an IDE, or walk parents to infer a location.
pub struct PreviewInspectorSelection<Navigate> {
    current: Option<ElementAddress>,
    navigate: Navigate,
}

impl<Navigate: FnMut(&PreviewSourceLocation)> PreviewInspectorSelection<Navigate> {
    #[must_use]
    pub fn new(navigate: Navigate) -> Self {
        Self {
            current: None,
            navigate,
        }
    }

    /// Clears selection when the inspector closes or detaches.
    pub fn clear(&mut self) {
        self.current = None;
    }

    /// Selects the specified live element rather than a geometry hit candidate.
    /// Returns false for a stale or unchanged selection.
    pub fn select(&mut self, tree: &WidgetTree, element: ElementId) -> bool {
        let Some(address) = tree.element_address(element) else {
            return false;
        };
        if self.current == Some(address) {
            return false;
        }
        self.current = Some(address);
        if let Some(source) = tree.preview_inspector_source(element) {
            (self.navigate)(source);
        }
        true
    }
}
