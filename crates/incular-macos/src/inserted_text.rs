//! Which text inserted by AppKit reaches the application through Winit.

/// A call of `insertText:replacementRange:` on a window's view.
pub(crate) struct Insertion {
    pub(crate) text: String,
    /// AppKit interprets a key press, whose own event carries the text.
    pub(crate) during_key_press: bool,
    /// The text ends a composition, which Winit reports as a commit.
    pub(crate) ends_composition: bool,
    /// The text takes the place of other text. The view shows AppKit none, so
    /// there is no telling which text that would be.
    pub(crate) replaces_text: bool,
}

impl Insertion {
    /// The text, if Winit would drop it: the emoji viewer and dictation insert
    /// text without a key press and without a composition.
    pub(crate) fn dropped_text(self) -> Option<String> {
        let reported = self.during_key_press || self.ends_composition;
        let command = self.text.chars().next().is_none_or(char::is_control);
        (!reported && !command && !self.replaces_text).then_some(self.text)
    }
}
