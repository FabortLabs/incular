use crate::text_offsets::utf16_offset;
use incular_accessibility::{
    CustomSemanticsAction, CustomSemanticsActionId, Role, SemanticActionKind,
    SemanticAnnotationFlag, SemanticNode, SemanticTextAttributes,
};

const NO_ATTRIBUTES: &SemanticTextAttributes = &SemanticTextAttributes {
    label: Vec::new(),
    value: Vec::new(),
    hint: Vec::new(),
    increased_value: Vec::new(),
    decreased_value: Vec::new(),
};

/// What Flutter's flags and actions say about a semantic node. A role stands
/// for the flag of the same name, since Incular's controls set roles.
pub trait SemanticTraits {
    /// Whether the flag is set and on.
    fn flag(&self, flag: SemanticAnnotationFlag) -> bool;
    /// Whether it supports the action.
    fn does(&self, action: SemanticActionKind) -> bool;
    fn is_text_field(&self) -> bool;
    fn is_button(&self) -> bool;
    fn is_image(&self) -> bool;
    fn is_slider(&self) -> bool;
    fn is_header(&self) -> bool;
    fn is_adjustable(&self) -> bool;
    fn has_input_focus(&self) -> bool;
    fn scrolls_sideways(&self) -> bool;
    fn text_attributes(&self) -> &SemanticTextAttributes;
    /// The selection in UTF-16 units of the value.
    fn text_selection(&self) -> Option<[i32; 2]>;
    /// The custom actions, and the hints that describe standard ones.
    fn custom_actions(
        &self,
    ) -> impl Iterator<Item = (CustomSemanticsActionId, CustomSemanticsAction)>;
}

impl SemanticTraits for SemanticNode {
    fn flag(&self, flag: SemanticAnnotationFlag) -> bool {
        self.state.annotation_flags.get(flag) == Some(true)
    }

    fn does(&self, action: SemanticActionKind) -> bool {
        self.actions.contains(&action)
    }

    fn is_text_field(&self) -> bool {
        matches!(
            self.role,
            Role::TextField | Role::TextArea | Role::SearchField
        ) || self.flag(SemanticAnnotationFlag::TextField)
    }

    /// A link reads as a button unless its address makes it a real link.
    fn is_button(&self) -> bool {
        let is_link = self.role == Role::Link || self.flag(SemanticAnnotationFlag::Link);
        self.role == Role::Button
            || self.flag(SemanticAnnotationFlag::Button)
            || (is_link && self.state.link_url.as_deref().is_none_or(str::is_empty))
    }

    fn is_image(&self) -> bool {
        self.role == Role::Image || self.flag(SemanticAnnotationFlag::Image)
    }

    fn is_slider(&self) -> bool {
        self.role == Role::Slider || self.flag(SemanticAnnotationFlag::Slider)
    }

    fn is_header(&self) -> bool {
        matches!(self.role, Role::Heading | Role::ColumnHeader)
            || self.flag(SemanticAnnotationFlag::Header)
    }

    fn is_adjustable(&self) -> bool {
        self.does(SemanticActionKind::Increment) || self.does(SemanticActionKind::Decrement)
    }

    fn has_input_focus(&self) -> bool {
        self.state.input_focus_state() == Some(true)
    }

    fn scrolls_sideways(&self) -> bool {
        self.does(SemanticActionKind::ScrollLeft) || self.does(SemanticActionKind::ScrollRight)
    }

    fn text_attributes(&self) -> &SemanticTextAttributes {
        self.state
            .text_attributes
            .as_deref()
            .unwrap_or(NO_ATTRIBUTES)
    }

    fn text_selection(&self) -> Option<[i32; 2]> {
        let selection = self.state.selection?;
        let value = self.value.as_deref().unwrap_or_default();
        Some(
            [selection.base, selection.extent]
                .map(|offset| i32::try_from(utf16_offset(value, offset)).unwrap_or(i32::MAX)),
        )
    }

    fn custom_actions(
        &self,
    ) -> impl Iterator<Item = (CustomSemanticsActionId, CustomSemanticsAction)> {
        self.state
            .custom_actions
            .iter()
            .filter_map(|&id| Some((id, CustomSemanticsAction::get_action(id)?)))
    }
}
