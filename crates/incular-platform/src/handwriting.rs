//! What an embedder with a pencil tells the runtime, and what the system asks
//! about the field it writes in.

use std::rc::Rc;

use incular_core::{Offset, Size};

use crate::{FlutterSelectionRect, TextInputClientId};

/// Where the field with the keyboard is, and its characters in it.
#[derive(Clone, Debug)]
pub struct TextInputGeometry {
    pub client: TextInputClientId,
    /// The field's top left corner in the window, in logical pixels.
    pub origin: Offset,
    pub size: Size,
    /// In the field's coordinates. `None` keeps the ones before: the field
    /// scrolls, or takes no handwriting.
    pub characters: Option<Rc<[FlutterSelectionRect]>>,
}

/// Handwriting in a text field, such as Scribble on an iPad.
#[derive(Clone, Debug, PartialEq)]
pub enum HandwritingEvent {
    /// The pencil began to write in a field, or stopped.
    Writing(bool),
    /// The pencil wants to write in a field that has no focus. `target` is
    /// one of the fields the runtime named.
    Focus { target: String, position: Offset },
    /// The pencil selected text, for which the field shows its toolbar.
    Selected(TextInputClientId),
    /// The system makes room for a line to write, or needs it no more.
    Placeholder {
        client: TextInputClientId,
        shown: bool,
    },
}
