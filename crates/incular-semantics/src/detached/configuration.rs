use std::{fmt, rc::Rc};

use crate::{
    AttributedString, CheckedState, CustomSemanticsActionId, SemanticAction, SemanticActionKind,
    SemanticAnnotationFlag, SemanticNode, SemanticState, SemanticsTag,
};

use super::metadata::DraftMetadata;

/// A semantic annotation before publication. Action closures stay in this
/// declaration; portable and platform nodes receive only the action kinds.
#[derive(Clone, Default)]
pub struct SemanticsConfiguration {
    label: AttributedString,
    value: AttributedString,
    hint: AttributedString,
    behavior: Option<Box<Behavior>>,
}

/// A host callback that receives the actual semantic action and its payload.
pub type SemanticsActionCallback = Rc<dyn Fn(&SemanticAction)>;

#[derive(Clone, Default)]
struct Behavior {
    state: SemanticState,
    merge_descendants: bool,
    block_previously_painted: bool,
    tags_for_children: Vec<SemanticsTag>,
    actions: Vec<(SemanticActionKind, SemanticsActionCallback)>,
    custom: Vec<(CustomSemanticsActionId, SemanticsActionCallback)>,
}

impl fmt::Debug for SemanticsConfiguration {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        output
            .debug_struct("SemanticsConfiguration")
            .field("label", &self.label)
            .field("value", &self.value)
            .field("hint", &self.hint)
            .field(
                "state",
                &self.behavior.as_deref().map(|behavior| &behavior.state),
            )
            .finish_non_exhaustive()
    }
}

macro_rules! semantic_string {
    ($field:ident, $read:ident, $write:ident, $attributed:ident, $write_attributed:ident) => {
        #[must_use]
        pub fn $read(&self) -> &str {
            self.$field.as_str()
        }

        pub fn $write(&mut self, value: impl Into<String>) {
            self.$field = AttributedString::new(value);
        }

        #[must_use]
        pub fn $attributed(&self) -> &AttributedString {
            &self.$field
        }

        pub fn $write_attributed(&mut self, value: AttributedString) {
            self.$field = value;
        }
    };
}

impl SemanticsConfiguration {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    semantic_string!(
        label,
        label,
        set_label,
        attributed_label,
        set_attributed_label
    );
    semantic_string!(
        value,
        value,
        set_value,
        attributed_value,
        set_attributed_value
    );
    semantic_string!(hint, hint, set_hint, attributed_hint, set_attributed_hint);

    fn behavior_mut(&mut self) -> &mut Behavior {
        self.behavior.get_or_insert_with(Box::default)
    }

    #[must_use]
    pub fn is_semantic_boundary(&self) -> bool {
        self.behavior
            .as_deref()
            .is_some_and(|behavior| behavior.state.container)
    }

    pub fn set_semantic_boundary(&mut self, value: bool) {
        self.behavior_mut().state.container = value;
    }

    #[must_use]
    pub fn is_merging_semantics_of_descendants(&self) -> bool {
        self.behavior
            .as_deref()
            .is_some_and(|behavior| behavior.merge_descendants)
    }

    pub fn set_merging_semantics_of_descendants(&mut self, value: bool) {
        self.behavior_mut().merge_descendants = value;
    }

    #[must_use]
    pub fn is_blocking_semantics_of_previously_painted_nodes(&self) -> bool {
        self.behavior
            .as_deref()
            .is_some_and(|behavior| behavior.block_previously_painted)
    }

    pub fn set_blocking_semantics_of_previously_painted_nodes(&mut self, value: bool) {
        self.behavior_mut().block_previously_painted = value;
    }

    /// Declares a framework-only tag to attach to child configurations.
    /// Clones of the same tag compare by identity, not by their display names.
    pub fn add_tag_for_children(&mut self, tag: SemanticsTag) {
        let tags = &mut self.behavior_mut().tags_for_children;
        if !tags.contains(&tag) {
            tags.push(tag);
        }
    }

    #[must_use]
    pub fn tags_children_with(&self, tag: &SemanticsTag) -> bool {
        self.tags_for_children().contains(tag)
    }

    #[must_use]
    pub fn tags_for_children(&self) -> &[SemanticsTag] {
        self.behavior
            .as_deref()
            .map_or(&[], |behavior| &behavior.tags_for_children)
    }

    fn role_flag(&self, flag: SemanticAnnotationFlag) -> bool {
        self.behavior
            .as_deref()
            .is_some_and(|behavior| behavior.state.annotation_flags.get(flag) == Some(true))
    }

    #[must_use]
    pub fn is_button(&self) -> bool {
        self.role_flag(SemanticAnnotationFlag::Button)
    }
    pub fn set_button(&mut self, value: bool) {
        self.behavior_mut()
            .state
            .annotation_flags
            .set(SemanticAnnotationFlag::Button, value);
    }

    #[must_use]
    pub fn is_link(&self) -> bool {
        self.role_flag(SemanticAnnotationFlag::Link)
    }
    pub fn set_link(&mut self, value: bool) {
        self.behavior_mut()
            .state
            .annotation_flags
            .set(SemanticAnnotationFlag::Link, value);
    }

    #[must_use]
    pub fn is_text_field(&self) -> bool {
        self.role_flag(SemanticAnnotationFlag::TextField)
    }
    pub fn set_text_field(&mut self, value: bool) {
        self.behavior_mut()
            .state
            .annotation_flags
            .set(SemanticAnnotationFlag::TextField, value);
    }

    #[must_use]
    pub fn is_enabled(&self) -> Option<bool> {
        self.behavior.as_deref()?.state.enabled_state()
    }

    pub fn set_enabled(&mut self, value: Option<bool>) {
        self.behavior_mut().state.set_enabled_state(value);
    }

    #[must_use]
    pub fn is_checked(&self) -> Option<CheckedState> {
        self.behavior.as_deref()?.state.checked
    }

    pub fn set_checked(&mut self, value: Option<CheckedState>) {
        self.behavior_mut().state.checked = value;
    }

    #[must_use]
    pub fn is_selected(&self) -> bool {
        self.behavior
            .as_deref()
            .is_some_and(|behavior| behavior.state.selected)
    }

    pub fn set_selected(&mut self, value: bool) {
        let state = &mut self.behavior_mut().state;
        state.selected = value;
        state.has_selected_state = true;
    }

    #[must_use]
    pub fn is_focused(&self) -> Option<bool> {
        self.behavior.as_deref()?.state.declared_focused
    }

    pub fn set_focused(&mut self, value: Option<bool>) {
        let state = &mut self.behavior_mut().state;
        state.declared_focused = value;
        state.focused = value.unwrap_or(false);
        state.focusable = value.is_some();
    }

    /// Returns the same callback object installed for this action.
    #[must_use]
    pub fn action_callback(&self, kind: SemanticActionKind) -> Option<&SemanticsActionCallback> {
        self.behavior
            .as_deref()?
            .actions
            .iter()
            .find_map(|(key, callback)| (*key == kind).then_some(callback))
    }

    /// Installs or removes the callback for one non-custom action.
    /// Custom actions are keyed by identity and use a separate registry.
    pub fn set_action_callback(
        &mut self,
        kind: SemanticActionKind,
        callback: Option<SemanticsActionCallback>,
    ) {
        assert_ne!(
            kind,
            SemanticActionKind::Custom,
            "use set_custom_action_callback"
        );
        set_callback(&mut self.behavior_mut().actions, kind, callback);
    }

    #[must_use]
    pub fn custom_action_callback(
        &self,
        id: CustomSemanticsActionId,
    ) -> Option<&SemanticsActionCallback> {
        self.behavior
            .as_deref()?
            .custom
            .iter()
            .find_map(|(key, callback)| (*key == id).then_some(callback))
    }

    pub fn set_custom_action_callback(
        &mut self,
        id: CustomSemanticsActionId,
        callback: Option<SemanticsActionCallback>,
    ) {
        set_callback(&mut self.behavior_mut().custom, id, callback);
    }

    /// Dispatches a configured callback with the original typed payload.
    /// Returns false when the annotation does not handle the action.
    pub fn dispatch_action(&self, action: &SemanticAction) -> bool {
        let callback = match action {
            SemanticAction::Custom(id) => self.custom_action_callback(*id),
            _ => self.action_callback(action.kind()),
        };
        if let Some(callback) = callback {
            callback(action);
            true
        } else {
            false
        }
    }

    pub(super) fn draft_metadata(&self) -> Option<DraftMetadata> {
        let behavior = self.behavior.as_deref()?;
        let mut state = behavior.state.clone();
        state.custom_actions = behavior.custom.iter().map(|(id, _)| *id).collect();
        let mut actions = behavior
            .actions
            .iter()
            .map(|(kind, _)| *kind)
            .collect::<Vec<_>>();
        if !behavior.custom.is_empty() {
            actions.push(SemanticActionKind::Custom);
        }
        Some(DraftMetadata {
            state,
            actions,
            merge_descendants: behavior.merge_descendants,
        })
    }

    /// Copies the behavior and declared action inventory to a portable node.
    /// The callbacks themselves stay here and can be invoked with
    /// [Self::dispatch_action]. Framework-only merge and paint blocking
    /// policies remain separate from the portable node.
    pub fn apply_behavior_to_node(&self, node: &mut SemanticNode) {
        if let Some(metadata) = self.draft_metadata() {
            let state = metadata.state;
            node.state.container = state.container;
            node.state.annotation_flags.overlay(state.annotation_flags);
            node.state.set_enabled_state(state.enabled_state());
            node.state.checked = state.checked;
            node.state.selected = state.selected;
            node.state.has_selected_state = state.has_selected_state;
            node.state.declared_focused = state.declared_focused;
            node.state.focused = state.focused;
            node.state.focusable = state.focusable;
            node.state.custom_actions = state.custom_actions;
            node.actions = metadata.actions;
        }
    }

    /// Copies these three strings to a portable node. Unrelated state,
    /// including increment/decrement value attributes, remains unchanged.
    pub fn apply_to_node(&self, node: &mut SemanticNode) {
        use std::sync::Arc;

        let text = |value: &str| (!value.is_empty()).then(|| value.to_owned());
        node.label = text(self.label());
        node.value = text(self.value());
        node.description = text(self.hint());
        let fields_have_spans = [&self.label, &self.value, &self.hint]
            .iter()
            .any(|field| !field.attributes().is_empty());
        if fields_have_spans || node.state.text_attributes.is_some() {
            let attributes = node.state.text_attributes.get_or_insert_with(Arc::default);
            let attributes = Arc::make_mut(attributes);
            attributes.label.clear();
            attributes.label.extend_from_slice(self.label.attributes());
            attributes.value.clear();
            attributes.value.extend_from_slice(self.value.attributes());
            attributes.hint.clear();
            attributes.hint.extend_from_slice(self.hint.attributes());
            if attributes.is_empty() {
                node.state.text_attributes = None;
            }
        }
    }
}

fn set_callback<K: PartialEq>(
    callbacks: &mut Vec<(K, SemanticsActionCallback)>,
    key: K,
    callback: Option<SemanticsActionCallback>,
) {
    let index = callbacks
        .iter()
        .position(|(candidate, _)| *candidate == key);
    match (index, callback) {
        (Some(index), Some(callback)) => callbacks[index].1 = callback,
        (Some(index), None) => {
            callbacks.remove(index);
        }
        (None, Some(callback)) => callbacks.push((key, callback)),
        (None, None) => {}
    }
}
