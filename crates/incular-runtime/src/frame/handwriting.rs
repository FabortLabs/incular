//! Writing with a pencil in mounted editors.

use incular_core::{Offset, Rect};
use incular_platform::{
    FlutterMountedScribbleTargets, FlutterSelectionRect, HandwritingEvent, TextInputGeometry,
};
use incular_text::TextSelection;
use incular_widgets::internal::ElementId;
use std::rc::Rc;

use super::Runtime;

impl FlutterMountedScribbleTargets for Runtime {
    fn has_scribble_target(&self, id: &str) -> bool {
        !cfg!(target_arch = "wasm32") && self.tree.flutter_handwriting_target(id).is_some()
    }

    fn focus_scribble_target(&mut self, id: &str, position: Offset) {
        let Some(field) = self.tree.flutter_handwriting_target(id) else {
            return;
        };
        let Some((offset, affinity)) = self.tree.text_field_position_at(field, position) else {
            return;
        };
        self.set_focus_with_external_selection(Some(field), false);
        if self.focused != Some(field) {
            return;
        }
        let selection = TextSelection::collapsed(offset);
        if self
            .tree
            .text_field_select(field, selection, affinity, self.input_now())
        {
            self.text_input_show_requested = true;
            self.report_text_selection_changed(
                field,
                selection,
                incular_text::SelectionChangedCause::StylusHandwriting,
            );
            self.frame_requested = true;
        }
    }

    fn scribble_targets_in_rect(&self, rect: Rect) -> Vec<(String, Rect)> {
        if cfg!(target_arch = "wasm32") {
            return Vec::new();
        }
        self.tree.flutter_handwriting_targets(rect)
    }
}

impl Runtime {
    /// Handles what a pencil does, as an embedder reports it. Returns whether
    /// it still concerned a field.
    pub fn handle_handwriting(&mut self, event: HandwritingEvent) -> bool {
        self.adopt_external_focus_change();
        let is_active = |client| self.active_flutter_editable_client() == Some(client);
        match event {
            HandwritingEvent::Writing(writing) => {
                self.handwriting = writing;
                true
            }
            HandwritingEvent::Focus { target, position } => {
                let exists = self.has_scribble_target(&target);
                self.focus_scribble_target(&target, position);
                exists
            }
            HandwritingEvent::Selected(client) => {
                is_active(client) && self.show_flutter_editor_toolbar()
            }
            HandwritingEvent::Placeholder { client, shown } => {
                is_active(client) && self.show_handwriting_placeholder(shown)
            }
        }
    }

    pub(crate) fn show_handwriting_placeholder(&mut self, shown: bool) -> bool {
        let changed = self.supports_native_handwriting_placeholder()
            && self
                .focused
                .is_some_and(|field| self.tree.set_editable_handwriting_placeholder(field, shown));
        if changed {
            self.request_frame();
        }
        changed
    }

    /// Where the field with the keyboard and its characters are, for a system
    /// that asks for them. `None` until the field is laid out.
    #[must_use]
    pub fn text_input_geometry(&self) -> Option<TextInputGeometry> {
        let connection = self
            .text_input_client
            .filter(|connection| self.focused == Some(connection.target))?;
        let (size, transform) = self
            .tree
            .flutter_editable_size_and_paint_matrix(connection.target)?;
        let matrix = transform.columns();
        Some(TextInputGeometry {
            client: connection.client,
            origin: Offset::new(matrix[12] as f32, matrix[13] as f32),
            size,
            characters: self.handwriting_characters(connection.target),
        })
    }

    pub(super) fn handwriting_characters(
        &self,
        field: ElementId,
    ) -> Option<Rc<[FlutterSelectionRect]>> {
        if self.text_shortcut_platform() != crate::TextShortcutPlatform::Ios
            || cfg!(target_arch = "wasm32")
            || self.editable_user_scroll_active(field)
        {
            return None;
        }
        self.tree.flutter_handwriting_rects(field)
    }
}
