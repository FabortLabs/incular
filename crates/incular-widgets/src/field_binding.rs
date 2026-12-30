//! What a control needs from the form field it edits.

use std::{fmt, rc::Rc};

use incular_text::TextEditingController;

use crate::FocusNode;

/// Connects a control to a form field: where its focus goes, and the error to
/// show. Fields of a typed form convert into it.
#[derive(Clone)]
pub struct FieldBinding {
    focus_node: FocusNode,
    error: Rc<dyn Fn() -> Option<String>>,
}

impl FieldBinding {
    /// `error` runs while the control builds. What it reads there rebuilds the
    /// control, and nothing around it.
    #[must_use]
    pub fn new(focus_node: FocusNode, error: impl Fn() -> Option<String> + 'static) -> Self {
        Self {
            focus_node,
            error: Rc::new(error),
        }
    }

    /// The node that a form focuses when this field has an error.
    #[must_use]
    pub const fn focus_node(&self) -> &FocusNode {
        &self.focus_node
    }

    /// The error to show now.
    #[must_use]
    pub fn error_text(&self) -> Option<String> {
        (self.error)()
    }
}

impl fmt::Debug for FieldBinding {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Reading the error would subscribe the running build to it.
        formatter
            .debug_struct("FieldBinding")
            .finish_non_exhaustive()
    }
}

/// A [`FieldBinding`] for a control that edits text.
#[derive(Clone, Debug)]
pub struct TextFieldBinding {
    controller: TextEditingController,
    field: FieldBinding,
}

impl TextFieldBinding {
    #[must_use]
    pub const fn new(controller: TextEditingController, field: FieldBinding) -> Self {
        Self { controller, field }
    }

    /// The text being edited.
    #[must_use]
    pub const fn controller(&self) -> &TextEditingController {
        &self.controller
    }

    #[must_use]
    pub const fn field(&self) -> &FieldBinding {
        &self.field
    }
}
