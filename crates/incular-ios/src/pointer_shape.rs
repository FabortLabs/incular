//! What an iPad shows for a cursor of the app under a mouse or trackpad.

use incular_mobile::MouseCursor;

/// The pointers iPadOS can show. It has no arrows, hands or resize handles.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PointerShape {
    /// The system's own round pointer.
    #[default]
    System,
    Hidden,
    /// The upright beam over a line of text.
    TextBeam,
    /// The lying beam over text that runs down the page.
    VerticalTextBeam,
}

impl From<MouseCursor> for PointerShape {
    fn from(cursor: MouseCursor) -> Self {
        match cursor {
            MouseCursor::Hidden => Self::Hidden,
            MouseCursor::Text => Self::TextBeam,
            MouseCursor::VerticalText => Self::VerticalTextBeam,
            _ => Self::System,
        }
    }
}
