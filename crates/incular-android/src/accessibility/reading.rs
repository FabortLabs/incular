//! What TalkBack reads of a semantic node, and where it stops.

use super::speech::SpokenText;
use incular_accessibility::{SemanticActionKind, SemanticAnnotationFlag, SemanticNode};
use incular_mobile::accessibility::SemanticTraits;

const SCROLLS: [SemanticActionKind; 6] = [
    SemanticActionKind::ScrollLeft,
    SemanticActionKind::ScrollRight,
    SemanticActionKind::ScrollUp,
    SemanticActionKind::ScrollDown,
    SemanticActionKind::ScrollForward,
    SemanticActionKind::ScrollBackward,
];

/// Texts take the app's locale, for the nodes without one.
pub(super) trait Reading {
    fn is_focusable(&self) -> bool;
    fn spoken_value(&self, locale: Option<&str>) -> SpokenText;
    fn spoken_label(&self, locale: Option<&str>) -> SpokenText;
    fn spoken_hint(&self, locale: Option<&str>) -> SpokenText;
    /// Everything it says: its value, label and hint.
    fn description(&self, locale: Option<&str>) -> Option<SpokenText>;
}

impl Reading for SemanticNode {
    fn is_focusable(&self) -> bool {
        let state = &self.state;
        if self.flag(SemanticAnnotationFlag::ScopesRoute) {
            return false;
        }
        if state.focusable && !state.accessibility_focus_block_type.blocks_focus() {
            return true;
        }
        if state.accessibility_focus_block_type.blocks_focus() {
            return false;
        }
        let says = |text: &Option<String>| text.as_deref().is_some_and(|text| !text.is_empty());
        self.actions.iter().any(|action| !SCROLLS.contains(action))
            || state.checked.is_some()
            || state.toggled.is_some()
            || state.selected
            || state.enabled_state().is_some()
            || self.is_text_field()
            || self.is_slider()
            || self.flag(SemanticAnnotationFlag::MutuallyExclusiveGroup)
            || says(&self.label)
            || says(&self.value)
            || says(&self.description)
    }

    fn spoken_value(&self, locale: Option<&str>) -> SpokenText {
        SpokenText::new(
            self.value.as_deref().unwrap_or_default(),
            &self.text_attributes().value,
            None,
            self.state.locale.as_deref().or(locale),
        )
    }

    fn spoken_label(&self, locale: Option<&str>) -> SpokenText {
        SpokenText::new(
            self.label.as_deref().unwrap_or_default(),
            &self.text_attributes().label,
            self.state.link_url.as_deref(),
            self.state.locale.as_deref().or(locale),
        )
    }

    fn spoken_hint(&self, locale: Option<&str>) -> SpokenText {
        SpokenText::new(
            self.description.as_deref().unwrap_or_default(),
            &self.text_attributes().hint,
            None,
            self.state.locale.as_deref().or(locale),
        )
    }

    fn description(&self, locale: Option<&str>) -> Option<SpokenText> {
        SpokenText::join([
            self.spoken_value(locale),
            self.spoken_label(locale),
            self.spoken_hint(locale),
        ])
    }
}
